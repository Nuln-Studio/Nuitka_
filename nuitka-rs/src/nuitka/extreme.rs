//! 极端模式（旧称「禁忌模式」）的协议、ack 与档位编排入口。
//!
//! 这一层只做「能不能启用」和档位决策；真正的文件操作分别放在
//! `graph` / `prune` / `gate` / `report`，方便单测和审计。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::build::{self, Request};
use super::gate;
use super::graph::{self, Closure};
use super::prune::{self, Plan, TargetDeclared};
use super::report::{self, DeletionManifest, ForbiddenReport, GateReport, SizeAndStartup};
use super::settings::Form;
use super::{atomic, paths};

pub(crate) const AGREEMENT_VERSION: u32 = 1;
pub(crate) const CONFIRM_TEXT: &str =
    "我已知悉极端模式的风险，自愿承担由此产生的全部后果，并同意上述全部条款。";

/// 协议正文必须与 `views/settings.html` 的 `#forbiddenDoc` 以及文档附录 A 一致。
/// 改正文就要同时把 `AGREEMENT_VERSION` +1。
pub(crate) const AGREEMENT_TEXT: &str = concat!(
    "一、极端模式为实验性功能，用于把编译产物的体积与启动速度推向极限，其行为超出常规打包范围。\n",
    "二、启用后，Nuitka++ 可能在构建流程中对您的编译产物执行下列一项或多项操作：删除产物内的标准库模块与编码表、删除未被使用的 Python 扩展与动态链接库、关闭解释器的部分内置能力（断言、文档字符串、站点初始化）、对产物执行激进压缩、以及在压缩前后改变产物的目录结构。\n",
    "三、Nuitka++ 及其开发者不保证经极端模式处理后的产物安全、完整、可用、无杀毒软件误报，亦不保证其在其他设备、其他系统版本、其他区域设置下具有与构建机相同的行为。\n",
    "四、除因 Nuitka++ 软件本身缺陷直接导致产物无法启动或产物文件损坏之外，Nuitka++ 及其开发者不对因使用极端模式产生的任何直接或间接损失承担责任，包括但不限于：程序在用户现场的运行失败、数据丢失、业务中断、合规审查不通过、以及因产物被安全软件拦截造成的交付延误。\n",
    "五、您应在启用前自行备份项目源码与可用的历史构建产物，并在与生产环境一致的测试环境中完整验证新产物；未经验证的产物不应直接交付。\n",
    "六、您理解极端模式会删除产物内的部分文件，该行为可能使产物不再满足第三方组件（含但不限于以动态链接方式使用的开源库）的许可证要求，相关合规责任由产物的分发者承担。\n",
    "七、您理解裁剪后的产物一旦出现异常，其现象通常缺少明确报错，问题定位与复现成本显著高于常规产物，Nuitka++ 的诊断快照与日志可能不足以还原真实原因。\n",
    "八、您理解每次打包都要单独选择本次目标（体积、启动或均衡），该选择只对这一次打包生效，不会自动沿用到下一次。\n",
    "九、您理解关闭极端模式不会回滚任何已生成的产物，需重新构建才能得到常规产物。\n",
    "十、您同意 Nuitka++ 在本地记录本次同意的协议版本、确认时间与协议内容摘要，用于版本变更后的重新确认；该记录不上传、不联网。"
);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Ack {
    pub enabled: bool,
    pub agreement_version: u32,
    pub agreement_sha256: String,
    pub accepted_at: String,
    pub app_version: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AckState {
    pub enabled: bool,
    pub agreement_version: u32,
    pub current_version: u32,
    pub agreement_sha256: String,
    pub accepted_at: String,
    pub app_version: String,
    pub reason: String,
    pub confirm_text: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Profile {
    Safe,
    Aggressive,
    Extreme,
    Bespoke,
}

impl Profile {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Aggressive => "aggressive",
            Self::Extreme => "extreme",
            Self::Bespoke => "bespoke",
        }
    }

    pub(crate) fn lower(self) -> Option<Self> {
        match self {
            Self::Safe => None,
            Self::Aggressive => Some(Self::Safe),
            Self::Extreme => Some(Self::Aggressive),
            Self::Bespoke => Some(Self::Extreme),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Goal {
    Size,
    Speed,
    Balanced,
}

impl Goal {
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "size" => Ok(Self::Size),
            "speed" => Ok(Self::Speed),
            "balanced" => Ok(Self::Balanced),
            other => Err(format!(
                "未知的极端模式目标：{other}（可选 size / speed / balanced）"
            )),
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Size => "size",
            Self::Speed => "speed",
            Self::Balanced => "balanced",
        }
    }
}

/// ack 放在程序私有目录，不写进项目、也不写进源码目录。
pub(crate) fn ack_path() -> Option<PathBuf> {
    paths::private_root().map(|root| root.join("forbidden.ack.json"))
}

fn read_ack_at(path: &Path) -> Result<Option<Ack>, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice::<Ack>(&bytes)
            .map(Some)
            .map_err(|error| format!("风险确认记录格式错误：{error}")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("读取风险确认记录失败：{error}")),
    }
}

pub(crate) fn read_ack() -> Result<Option<Ack>, String> {
    let Some(path) = ack_path() else {
        return Ok(None);
    };
    read_ack_at(&path)
}

fn verify_ack(ack: &Ack) -> Result<(), String> {
    if !ack.enabled {
        return Err("极端模式没有启用：`forbidden.ack.json` 的 enabled != true".to_string());
    }
    if ack.agreement_version != AGREEMENT_VERSION {
        return Err(format!(
            "风险协议版本已变化（确认的是 v{}，当前是 v{}），需要重新确认",
            ack.agreement_version, AGREEMENT_VERSION
        ));
    }
    let expected = agreement_sha256();
    if ack.agreement_sha256 != expected {
        return Err(format!(
            "风险协议正文摘要不匹配（记录 {}，当前 {}），需要重新确认",
            ack.agreement_sha256, expected
        ));
    }
    Ok(())
}

pub(crate) fn state() -> AckState {
    let fallback = |reason: String, ack: Option<&Ack>| AckState {
        enabled: false,
        agreement_version: ack.map(|item| item.agreement_version).unwrap_or(0),
        current_version: AGREEMENT_VERSION,
        agreement_sha256: ack
            .map(|item| item.agreement_sha256.clone())
            .unwrap_or_default(),
        accepted_at: ack.map(|item| item.accepted_at.clone()).unwrap_or_default(),
        app_version: ack.map(|item| item.app_version.clone()).unwrap_or_default(),
        reason,
        confirm_text: CONFIRM_TEXT.to_string(),
    };
    let ack = match read_ack() {
        Ok(value) => value,
        Err(error) => return fallback(error, None),
    };
    let Some(ack) = ack else {
        return fallback("还没有签署风险确认协议".to_string(), None);
    };
    match verify_ack(&ack) {
        Ok(()) => AckState {
            enabled: true,
            agreement_version: ack.agreement_version,
            current_version: AGREEMENT_VERSION,
            agreement_sha256: ack.agreement_sha256,
            accepted_at: ack.accepted_at,
            app_version: ack.app_version,
            reason: "已签署".to_string(),
            confirm_text: CONFIRM_TEXT.to_string(),
        },
        Err(reason) => fallback(reason, Some(&ack)),
    }
}

/// 接受风险协议。确认句和版本必须完全匹配，不信任前端传来的任何摘要。
pub(crate) fn accept(version: u32, confirmation: &str) -> Result<AckState, String> {
    if version != AGREEMENT_VERSION {
        return Err(format!(
            "风险协议版本不匹配：提交 v{version}，当前 v{AGREEMENT_VERSION}"
        ));
    }
    if confirmation != CONFIRM_TEXT {
        return Err("确认句与当前协议不一致，请重新阅读协议".to_string());
    }
    let path = ack_path().ok_or_else(|| "找不到 LOCALAPPDATA，无法保存风险确认记录".to_string())?;
    let ack = Ack {
        enabled: true,
        agreement_version: AGREEMENT_VERSION,
        agreement_sha256: agreement_sha256(),
        accepted_at: local_timestamp(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    };
    atomic::write_json(&path, &ack)?;
    Ok(state())
}

pub(crate) fn forget() -> Result<(), String> {
    let Some(path) = ack_path() else {
        return Ok(());
    };
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("清除风险确认记录失败：{error}")),
    }
}

pub(crate) fn agreement_sha256() -> String {
    sha256_hex(AGREEMENT_TEXT.as_bytes())[..16].to_string()
}

/// GUI 与后端共用的统一入口：先校验 ack 与本次目标，再做任何打包副作用。
pub(crate) fn ensure_enabled(form: &Form, ack: &Ack) -> Result<Profile, String> {
    verify_ack(ack)?;
    let goal = Goal::parse(&form.goal).map_err(|_| {
        "启用极端模式后，每次打包都必须选择本次目标（size / speed / balanced）".to_string()
    })?;
    Ok(default_profile(goal))
}

/// 直接按 GUI 目标弹窗的三张卡片选内部动作集：
/// 压体积 = 深裁 + 去重；加速度 = 只做零启动代价动作；均衡 = 低风险动作。
pub(crate) fn default_profile(goal: Goal) -> Profile {
    match goal {
        Goal::Size => Profile::Extreme,
        Goal::Speed => Profile::Aggressive,
        Goal::Balanced => Profile::Safe,
    }
}

pub(crate) fn target_declared_path(out_dir: &Path) -> PathBuf {
    out_dir.join("forbidden.target.json")
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or(0)
}

/// 生成带本地时区（中国标准时间 +08:00）的 RFC 3339 时间戳，不引入 chrono。
fn local_timestamp() -> String {
    let shifted = unix_seconds() + 8 * 3600;
    let days = (shifted / 86400) as i64;
    let seconds = shifted % 86400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}+08:00",
        seconds / 3600,
        (seconds % 3600) / 60,
        seconds % 60
    )
}

/// Howard Hinnant 的 days-from-civil 逆变换。
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

/// 自带的 SHA-256，避免为一个 16 位摘要引入新的依赖。
pub(crate) fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = data.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for offset in (0..padded.len()).step_by(64) {
        let chunk = &padded[offset..offset + 64];
        let mut w = [0u32; 64];
        for (index, word) in w.iter_mut().take(16).enumerate() {
            *word = u32::from_be_bytes([
                chunk[index * 4],
                chunk[index * 4 + 1],
                chunk[index * 4 + 2],
                chunk[index * 4 + 3],
            ]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
    let mut out = String::with_capacity(64);
    for word in state {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

/// 一次已通过协议校验的极端模式构建上下文。由 `prepare_build` 在 Nuitka
/// 启动前创建；文件操作要等编译产物出来再执行。
pub(crate) struct BuildExtreme {
    pub goal: Goal,
    pub profile_requested: Profile,
    pub closure: Option<Closure>,
    pub declared: Option<TargetDeclared>,
    pub python: PathBuf,
    pub out_dir: PathBuf,
    pub command: String,
    pub compile_flags: Vec<String>,
}

pub(crate) struct ExtremeFinish {
    pub summary: String,
    /// 极端模式已经启动过产物（或执行了回滚），标准 smoke 不必重复跑。
    pub gates_ran: bool,
}

pub(crate) fn validate_request(
    request: &Request,
    out_dir: &Path,
) -> Result<(Goal, Profile), String> {
    let goal = Goal::parse(&request.goal)
        .map_err(|_| "极端模式每次打包都要选目标：size / speed / balanced".to_string())?;
    let ack = read_ack()?.ok_or_else(|| {
        "极端模式尚未签署风险确认协议：请先在设置页完成确认，或写入 enabled=true 的 forbidden.ack.json"
            .to_string()
    })?;
    let form = Form {
        goal: request.goal.clone(),
        out_dir: out_dir.display().to_string(),
        ..Form::default()
    };
    let profile = ensure_enabled(&form, &ack)?;
    Ok((goal, profile))
}

/// 打包前：校验 ack、算闭包、填编译期参数。返回值是 None 表示本次没有启用极端模式。
fn user_pinned_imports(extra: &[String]) -> bool {
    extra.iter().any(|token| {
        token == "--follow-imports"
            || token == "--nofollow-import-to"
            || token.starts_with("--nofollow-import-to=")
    })
}

fn fallback_note(
    requested: Profile,
    rolled_back: &[String],
    applied: Option<Profile>,
) -> Option<String> {
    if rolled_back.is_empty() {
        return None;
    }
    Some(match applied {
        Some(profile) => format!(
            "请求的 {} 档未通过门禁，已降级到 {} 档（回滚过：{}）",
            requested.as_str(),
            profile.as_str(),
            rolled_back.join(" → ")
        ),
        None => format!(
            "请求的档位均未通过门禁，已逐级回滚到未裁剪产物：{}",
            rolled_back.join(" → ")
        ),
    })
}

pub(crate) fn prepare_build(
    request: &mut Request,
    python: &Path,
    out_dir: &Path,
    on_line: &mut dyn FnMut(&str),
) -> Result<Option<BuildExtreme>, String> {
    let requested = !request.goal.trim().is_empty();
    if !requested {
        return Ok(None);
    }
    let (goal, profile) = validate_request(request, out_dir)?;
    let declared = prune::read_target_declared(out_dir)?;
    if profile == Profile::Bespoke && declared.is_none() {
        return Err("bespoke 档需要产物旁存在 `forbidden.target.json` 环境声明".to_string());
    }

    let closure = match graph::build_closure(
        python,
        Path::new(request.script.trim()),
        &request.include_packages,
        &request.include_modules,
        &request.plugins,
    ) {
        Ok(value) => Some(value),
        Err(error) => {
            on_line(&format!(
                "[极端] AST 闭包扫描失败，本次不会按闭包删除：{error}"
            ));
            None
        }
    };
    if let Some(closure) = &closure
        && let Err(error) = graph::write_closure(out_dir, closure)
    {
        on_line(&format!(
            "[极端] 写 closure.json 失败（不阻止构建）：{error}"
        ));
    }

    let speed = goal == Goal::Speed;
    let mut flags: Vec<String> = Vec::new();
    if speed {
        // 启动优先只留对启动有直接意义的两个；其他 Python 能力开关不拿来换体积。
        flags.push("no_site".to_string());
        flags.push("static_hashes".to_string());
    } else {
        flags.push("no_asserts".to_string());
        flags.push("no_docstrings".to_string());
        flags.push("no_site".to_string());
        flags.push("static_hashes".to_string());
        // §9 的 safe 档明确列出 5 个 --python-flag；共享这组参数也让门禁失败降档时
        // 不会出现「文件回滚了、编译期关掉的能力却回不来」的半回滚状态。
        flags.push("no_annotations".to_string());
    }
    request.forbidden_python_flags = flags;

    let mut nofollow = Vec::new();
    if profile >= Profile::Extreme && !speed {
        if let Some(closure) = closure
            .as_ref()
            .filter(|value| value.can_prune_by_closure())
        {
            nofollow = closure.suggested_nofollow();
        }
        // 用户自己写了 --follow-imports / --nofollow-import-to 时绝不覆盖或冲突。
        if user_pinned_imports(&build::extra_tokens(&request.extra)) {
            nofollow.clear();
        }
    }
    if profile >= Profile::Aggressive && !speed {
        request.forbidden_noinclude = ["pytest", "setuptools", "unittest", "pydoc"]
            .iter()
            .filter(|chain| closure.as_ref().is_some_and(|value| !value.contains(chain)))
            .map(|name| (*name).to_string())
            .collect();
    }
    request.nofollow_imports = nofollow;
    // 加速度目标禁止压缩换启动时间；只在本次请求上生效，不改项目配置。
    if speed {
        request.no_compression = true;
    }

    let mut compile_flags: Vec<String> = request
        .forbidden_python_flags
        .iter()
        .map(|flag| format!("--python-flag={flag}"))
        .collect();
    for package in &request.nofollow_imports {
        compile_flags.push(format!("--nofollow-import-to={package}"));
    }
    for chain in &request.forbidden_noinclude {
        compile_flags.push(format!("--noinclude-{chain}-mode=nofollow"));
    }
    if speed && request.onefile {
        compile_flags.push("--onefile-no-compression".to_string());
    }
    let command = build::command_line(request);
    on_line(&format!(
        "[极端] 目标 {}，请求档位 {}；已通过协议 v{} 校验",
        goal.as_str(),
        profile.as_str(),
        AGREEMENT_VERSION
    ));
    if let Some(closure) = &closure {
        on_line(&format!(
            "[极端] 闭包：{} 个模块，{} 个动态导入盲区",
            closure.modules.len(),
            closure.dynamic_unresolved.len()
        ));
    }
    Ok(Some(BuildExtreme {
        goal,
        profile_requested: profile,
        closure,
        declared,
        python: python.to_path_buf(),
        out_dir: out_dir.to_path_buf(),
        command,
        compile_flags,
    }))
}

fn empty_plan(target: &Path, profile: Profile, goal: Goal, notes: Vec<String>) -> Plan {
    Plan {
        schema: "nuitka-rs.forbidden.prune-plan".to_string(),
        profile: profile.as_str().to_string(),
        goal: goal.as_str().to_string(),
        artifact: target.display().to_string(),
        entries: Vec::new(),
        deduplicated: Vec::new(),
        total_bytes: 0,
        notes,
    }
}

fn touched_licenses(entries: &[report::DeletionEntry]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    for entry in entries {
        if entry.license.is_some() {
            let component = entry
                .path
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or(&entry.path);
            let license = entry.license.as_deref().unwrap_or("未声明许可证");
            seen.insert(format!("{license} · {component}"));
        }
    }
    seen.into_iter().collect()
}

/// 构建后：体积归因 → 备份 → 逐档裁剪并过门禁 → 失败整档回滚 → 写审计报告。
/// 返回 Err 只代表「恢复备份也失败」这类无法继续的状态；普通门禁失败会回滚并作为
/// 正常解析结果返回，让用户仍得到一份未裁剪的可用产物。
pub(crate) fn finish_build(
    context: BuildExtreme,
    target: &Path,
    request: &Request,
    on_line: &mut dyn FnMut(&str),
) -> Result<ExtremeFinish, String> {
    let volume = prune::volume_attribution(target)?;
    report::write_report(&context.out_dir, "volume-attribution.json", &volume)?;
    let before_bytes = volume.total_bytes;
    let before_startup = gate::measure_startup_pair(target, request.console);
    let target_declared = context
        .declared
        .as_ref()
        .map(|value| serde_json::to_value(value).unwrap_or(serde_json::Value::Null))
        .unwrap_or(serde_json::Value::Null);
    let dynamic_unresolved = context
        .closure
        .as_ref()
        .map(|closure| closure.dynamic_unresolved.clone())
        .unwrap_or_default();
    let mut notes: Vec<String> = Vec::new();

    // 单文件是封闭的压缩二进制，构建后无法逐文件删除；只保留编译期收益。
    if target.is_file() {
        let after_startup = gate::measure_startup_pair(target, request.console);
        let report = ForbiddenReport {
            schema: "nuitka-rs.forbidden.report".to_string(),
            goal: context.goal.as_str().to_string(),
            profile_requested: context.profile_requested.as_str().to_string(),
            profile_applied: context.profile_requested.as_str().to_string(),
            agreement_version: AGREEMENT_VERSION,
            target_declared,
            before: SizeAndStartup {
                bytes: before_bytes,
                startup: before_startup,
            },
            after: SizeAndStartup {
                bytes: before_bytes,
                startup: after_startup,
            },
            deleted: Vec::new(),
            dynamic_unresolved,
            licenses_touched: Vec::new(),
            gate: GateReport::default(),
            rolled_back: Vec::new(),
            command: context.command.clone(),
            compile_flags: context.compile_flags.clone(),
            deduplicated: Vec::new(),
            postprocess: "onefile_compile_only".to_string(),
            notes: vec![
                "单文件产物不执行删文件/去重；体积收益来自编译参数与 Nuitka 自带压缩。".to_string(),
            ],
            summary: String::new(),
        };
        let mut report = report;
        report.summary = report.summary_text();
        report::write_report(
            &context.out_dir,
            "deletion-manifest.json",
            &DeletionManifest {
                schema: "nuitka-rs.forbidden.deletions".to_string(),
                artifact: target.display().to_string(),
                profile: report.profile_applied.clone(),
                entries: Vec::new(),
                total_bytes: 0,
                deduplicated: Vec::new(),
                notes: Vec::new(),
            },
        )?;
        let plan = empty_plan(
            target,
            context.profile_requested,
            context.goal,
            report.notes.clone(),
        );
        report::write_report(&context.out_dir, "prune-plan.json", &plan)?;
        report::write_report(&context.out_dir, "forbidden-report.json", &report)?;
        on_line(&format!("[极端] {}", report.summary));
        return Ok(ExtremeFinish {
            summary: report.summary.clone(),
            gates_ran: false,
        });
    }

    let backup = match prune::create_backup(target, &context.out_dir) {
        Ok(value) => Some(value),
        Err(error) => {
            notes.push(format!("备份失败，未对产物做任何修改：{error}"));
            let gate = GateReport {
                structure: format!("fail:backup({error})"),
                ..GateReport::default()
            };
            let report = ForbiddenReport {
                schema: "nuitka-rs.forbidden.report".to_string(),
                goal: context.goal.as_str().to_string(),
                profile_requested: context.profile_requested.as_str().to_string(),
                profile_applied: "off".to_string(),
                agreement_version: AGREEMENT_VERSION,
                target_declared,
                before: SizeAndStartup {
                    bytes: before_bytes,
                    startup: before_startup.clone(),
                },
                after: SizeAndStartup {
                    bytes: before_bytes,
                    startup: before_startup,
                },
                deleted: Vec::new(),
                dynamic_unresolved,
                licenses_touched: Vec::new(),
                gate,
                rolled_back: Vec::new(),
                command: context.command.clone(),
                compile_flags: context.compile_flags.clone(),
                deduplicated: Vec::new(),
                postprocess: "backup_failed_no_changes".to_string(),
                notes: notes.clone(),
                summary: String::new(),
            };
            let mut report = report;
            report.summary = report.summary_text();
            report::write_report(
                &context.out_dir,
                "deletion-manifest.json",
                &DeletionManifest {
                    schema: "nuitka-rs.forbidden.deletions".to_string(),
                    artifact: target.display().to_string(),
                    profile: "off".to_string(),
                    entries: Vec::new(),
                    total_bytes: 0,
                    deduplicated: Vec::new(),
                    notes: notes.clone(),
                },
            )?;
            report::write_report(
                &context.out_dir,
                "prune-plan.json",
                &empty_plan(
                    target,
                    context.profile_requested,
                    context.goal,
                    notes.clone(),
                ),
            )?;
            report::write_report(&context.out_dir, "forbidden-report.json", &report)?;
            return Ok(ExtremeFinish {
                summary: report.summary.clone(),
                gates_ran: false,
            });
        }
    };
    let backup = backup.expect("backup exists on success branch");

    let mut rolled_back: Vec<String> = Vec::new();
    let mut applied_profile: Option<Profile> = None;
    let mut final_plan: Option<Plan> = None;
    let mut final_applied: Option<prune::Applied> = None;
    let mut final_gate = GateReport::default();
    let mut current = Some(context.profile_requested);
    while let Some(profile) = current {
        let plan = match prune::build_plan(
            target,
            profile,
            context.goal,
            context.closure.as_ref(),
            context.declared.as_ref(),
        ) {
            Ok(plan) => plan,
            Err(error) => {
                notes.push(format!("{} 档生成裁剪计划失败：{error}", profile.as_str()));
                rolled_back.push(profile.as_str().to_string());
                current = profile.lower();
                continue;
            }
        };
        // 先恢复成原始产物，再应用这一档；这样失败时只需 restore 到备份。
        if let Err(error) = prune::restore_backup(&backup) {
            // 恢复失败时原始备份是唯一完好副本，必须保留给用户手动恢复。
            return Err(format!(
                "恢复原始产物失败：{error}；原始备份保留在 {}",
                backup.root.display()
            ));
        }
        let applied = match prune::apply_plan(target, &plan) {
            Ok(value) => value,
            Err(error) => {
                notes.push(format!("{} 档执行删除失败：{error}", profile.as_str()));
                rolled_back.push(profile.as_str().to_string());
                if let Err(restore_error) = prune::restore_backup(&backup) {
                    return Err(format!(
                        "执行删除失败（{error}），随后恢复备份也失败：{restore_error}"
                    ));
                }
                current = profile.lower();
                continue;
            }
        };
        let gates = gate::check_profile(
            &context.python,
            target,
            request.console,
            profile,
            &request.plugins,
            Some(&backup),
        );
        on_line(&format!(
            "[极端] {} 档门禁：结构 {} / 启动 {} / 能力 {} / 环境 {}",
            profile.as_str(),
            gates.structure,
            gates.startup,
            gates.capability,
            gates.environment
        ));
        if gates.all_hard_pass() {
            applied_profile = Some(profile);
            final_plan = Some(plan);
            final_applied = Some(applied);
            final_gate = gates;
            notes.extend(
                final_plan
                    .as_ref()
                    .map(|item| item.notes.clone())
                    .unwrap_or_default(),
            );
            break;
        }
        rolled_back.push(profile.as_str().to_string());
        final_gate = gates;
        if let Err(error) = prune::restore_backup(&backup) {
            return Err(format!("门禁失败后恢复备份失败：{error}"));
        }
        current = profile.lower();
    }
    // 所有档位都失败：当前磁盘已经由最后一次失败分支恢复；再兜底一次。
    if applied_profile.is_none()
        && let Err(error) = prune::restore_backup(&backup)
    {
        return Err(format!("全部档位失败后恢复备份失败：{error}"));
    }

    let (deleted, deduplicated) = final_applied
        .as_ref()
        .map(|value| (value.deleted.clone(), value.deduplicated.clone()))
        .unwrap_or_default();
    let after_bytes = prune::total_bytes(target)?;
    let after_startup = gate::measure_startup_pair(target, request.console);
    let licenses_touched = touched_licenses(&deleted);
    if let Some(note) = fallback_note(context.profile_requested, &rolled_back, applied_profile) {
        notes.push(note);
    }
    let mut report = ForbiddenReport {
        schema: "nuitka-rs.forbidden.report".to_string(),
        goal: context.goal.as_str().to_string(),
        profile_requested: context.profile_requested.as_str().to_string(),
        profile_applied: applied_profile
            .map(Profile::as_str)
            .unwrap_or("off")
            .to_string(),
        agreement_version: AGREEMENT_VERSION,
        target_declared,
        before: SizeAndStartup {
            bytes: before_bytes,
            startup: before_startup,
        },
        after: SizeAndStartup {
            bytes: after_bytes,
            startup: after_startup,
        },
        deleted: deleted.clone(),
        dynamic_unresolved,
        licenses_touched,
        gate: final_gate,
        rolled_back,
        command: context.command.clone(),
        compile_flags: context.compile_flags.clone(),
        deduplicated: deduplicated.clone(),
        postprocess: if applied_profile.is_some() {
            "applied".to_string()
        } else {
            "rolled_back_to_original".to_string()
        },
        notes: notes.clone(),
        summary: String::new(),
    };
    report.summary = report.summary_text();

    let plan = final_plan.unwrap_or_else(|| {
        empty_plan(
            target,
            context.profile_requested,
            context.goal,
            notes.clone(),
        )
    });
    let manifest = Plan {
        entries: deleted,
        deduplicated,
        total_bytes: report.deleted.iter().map(|entry| entry.bytes).sum(),
        profile: report.profile_applied.clone(),
        ..plan.clone()
    }
    .manifest();
    report::write_report(&context.out_dir, "prune-plan.json", &plan)?;
    report::write_report(&context.out_dir, "deletion-manifest.json", &manifest)?;
    report::write_report(&context.out_dir, "forbidden-report.json", &report)?;
    prune::remove_backup(&backup);
    on_line(&format!("[极端] {}", report.summary));
    Ok(ExtremeFinish {
        summary: report.summary.clone(),
        gates_ran: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(agreement_sha256().len(), 16);
    }

    #[test]
    fn ack_requires_the_exact_version_and_digest() {
        let good = Ack {
            enabled: true,
            agreement_version: AGREEMENT_VERSION,
            agreement_sha256: agreement_sha256(),
            accepted_at: String::new(),
            app_version: String::new(),
        };
        assert!(verify_ack(&good).is_ok());
        let mut wrong_version = good.clone();
        wrong_version.agreement_version += 1;
        assert!(verify_ack(&wrong_version).is_err());
        let mut wrong_digest = good.clone();
        wrong_digest.agreement_sha256 = "0000000000000000".to_string();
        assert!(verify_ack(&wrong_digest).is_err());
        let mut disabled = good;
        disabled.enabled = false;
        assert!(verify_ack(&disabled).is_err());
    }

    #[test]
    fn timestamp_has_expected_shape() {
        let stamp = local_timestamp();
        assert_eq!(stamp.len(), 25, "{stamp}");
        assert!(stamp.ends_with("+08:00"));
        assert_eq!(&stamp[4..5], "-");
        assert_eq!(&stamp[10..11], "T");
    }

    #[test]
    fn civil_round_trip_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
    }

    #[test]
    fn agreement_text_matches_document_and_ui() {
        // Windows CI 的 checkout 可能把文档转成 CRLF，比较前统一换行。
        let doc = include_str!("../../../docs/禁忌模式.md").replace("\r\n", "\n");
        let start = doc.find("```text\n").expect("文档附录 A") + "```text\n".len();
        let rest = &doc[start..];
        let end = rest.find("\n```").expect("附录 A 结束");
        assert_eq!(&rest[..end], AGREEMENT_TEXT);
        let html = include_str!("../ui/web/views/settings.html");
        for line in AGREEMENT_TEXT.lines() {
            assert!(html.contains(line), "settings.html 缺少协议条款：{line}");
        }
        assert!(html.contains("id=\"forbiddenDoc\""));
    }

    #[test]
    fn goal_cards_map_to_matching_action_sets() {
        assert_eq!(default_profile(Goal::Size), Profile::Extreme);
        assert_eq!(default_profile(Goal::Speed), Profile::Aggressive);
        assert_eq!(default_profile(Goal::Balanced), Profile::Safe);
    }

    #[test]
    fn user_pinned_import_flags_block_automatic_nofollow() {
        assert!(user_pinned_imports(&["--follow-imports".to_string()]));
        assert!(user_pinned_imports(&["--nofollow-import-to".to_string()]));
        assert!(user_pinned_imports(&[
            "--nofollow-import-to=foo.bar".to_string()
        ]));
        assert!(!user_pinned_imports(&[
            "--follow-import-to=foo".to_string(),
            "--nofollow-imports".to_string(),
        ]));
    }

    #[test]
    fn fallback_note_distinguishes_downgrade_from_full_rollback() {
        let failed = vec!["extreme".to_string()];
        let downgraded = fallback_note(Profile::Extreme, &failed, Some(Profile::Aggressive))
            .expect("降级说明");
        assert!(downgraded.contains("已降级到 aggressive 档"), "{downgraded}");
        assert!(!downgraded.contains("未裁剪产物"), "{downgraded}");
        let rolled_back = fallback_note(Profile::Extreme, &failed, None).expect("回滚说明");
        assert!(rolled_back.contains("未裁剪产物"), "{rolled_back}");
        assert!(fallback_note(Profile::Extreme, &[], Some(Profile::Extreme)).is_none());
    }

    /// 手动验收：先正常构建一个 standalone 产物，再设置
    /// `NUITKA_FORBIDDEN_E2E_ARTIFACT` 为 `.dist` 目录、`NUITKA_FORBIDDEN_E2E_SCRIPT` 为入口脚本。
    /// `cargo test --lib finish_real_artifact -- --ignored --nocapture`
    #[test]
    #[ignore = "需要预先构建的真实 Nuitka standalone 产物"]
    fn finish_real_artifact() {
        let target = std::path::PathBuf::from(
            std::env::var("NUITKA_FORBIDDEN_E2E_ARTIFACT").expect("NUITKA_FORBIDDEN_E2E_ARTIFACT"),
        );
        let script = std::path::PathBuf::from(
            std::env::var("NUITKA_FORBIDDEN_E2E_SCRIPT").expect("NUITKA_FORBIDDEN_E2E_SCRIPT"),
        );
        let python = std::path::PathBuf::from(
            std::env::var("NUITKA_FORBIDDEN_E2E_PYTHON").unwrap_or_else(|_| "python".to_string()),
        );
        let out_dir = target.parent().expect("artifact parent").to_path_buf();
        let closure = graph::build_closure(&python, &script, &[], &[], &[]).expect("closure");
        let context = BuildExtreme {
            goal: Goal::Balanced,
            profile_requested: Profile::Aggressive,
            closure: Some(closure),
            declared: None,
            python: python.clone(),
            out_dir: out_dir.clone(),
            command: "python -m nuitka --standalone main.py".to_string(),
            compile_flags: vec!["--python-flag=no_asserts".to_string()],
        };
        let request = Request::selfcheck(&python, &script, &out_dir, String::new());
        let mut lines = Vec::new();
        let finished = finish_build(context, &target, &request, &mut |line| {
            lines.push(line.to_string())
        })
        .expect("finish_build");
        println!("{}", finished.summary);
        for line in &lines {
            println!("{line}");
        }
        let report: serde_json::Value = serde_json::from_slice(
            &std::fs::read(out_dir.join("forbidden-report.json")).expect("report"),
        )
        .expect("report json");
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
        assert!(report.get("profile_applied").is_some());
    }
}
