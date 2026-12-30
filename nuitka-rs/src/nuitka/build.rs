use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::python_discovery::PyVersion;
use super::{log, toolchain};

/// 同一时间只允许一个打包任务，取消时要用这里的 pid。
///
/// 槽里存的是「任务序号 + pid」，不是光存 pid：用户取消后可能立刻开下一个任务，
/// 旧任务收尾时如果直接把槽清空，会把新任务的 pid 抹掉，导致取消按钮失效、
/// 甚至能再开第三个任务并行跑。序号保证每个任务只动自己的槽。
static RUNNING: Mutex<Option<Task>> = Mutex::new(None);
static NEXT_TASK: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Task {
    id: u64,
    pid: u32,
}

/// 前置校验 / 进程启动阶段的失败分类。CLI 层按它映射成互不相同的退出码，
/// 让 CI 光看退出码就能分清「脚本找不到」「图标错」「编译失败」等各类问题。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BuildError {
    /// 入口脚本不存在（退出码 13）
    ScriptMissing(String),
    /// 指定的 Python 解释器路径不存在（30）
    PythonMissing(String),
    /// 图标文件不存在（31）
    IconMissing(String),
    /// 图标不是 .ico（32）
    IconNotIco(String),
    /// 输出目录创建失败（33）
    OutDirCreate(String),
    /// 已经有一个打包任务在跑（34）
    Busy(String),
    /// 环境不兼容：3.13 用 gcc、无法启动 Nuitka 进程等（35）
    Environment(String),
}

impl BuildError {
    pub(crate) fn message(&self) -> &str {
        match self {
            BuildError::ScriptMissing(m)
            | BuildError::PythonMissing(m)
            | BuildError::IconMissing(m)
            | BuildError::IconNotIco(m)
            | BuildError::OutDirCreate(m)
            | BuildError::Busy(m)
            | BuildError::Environment(m) => m,
        }
    }
}

/// 一次 `execute` 的结果。`cancelled` / `timed_out` 单独拿出来，
/// 因为被杀掉的进程和编译失败在退出码上长得一模一样。
struct RunResult {
    ok: bool,
    failure: String,
    cancelled: bool,
    /// 撞到 `--timeout` 被杀：和「用户取消」要分开，CI 靠退出码区分这两件事
    timed_out: bool,
    /// 输出里出现过 clcache 取不到对象文件的行。
    /// 单看 `failure` 认不出来：那里面只剩最后一句 FATAL，真正的证据早就滚过去了。
    clcache_miss: bool,
}

fn next_task_id() -> u64 {
    NEXT_TASK.fetch_add(1, Ordering::Relaxed)
}

fn register_task(id: u64, pid: u32) {
    if let Ok(mut slot) = RUNNING.lock() {
        *slot = Some(Task { id, pid });
    }
}

/// 只有槽里还是自己的序号时才清空，别的任务已经接管就什么都不做。
fn clear_task(id: u64) {
    if let Ok(mut slot) = RUNNING.lock()
        && (*slot).map(|task| task.id) == Some(id)
    {
        *slot = None;
    }
}

fn take_task() -> Option<Task> {
    RUNNING.lock().ok().and_then(|mut slot| slot.take())
}

fn running() -> bool {
    RUNNING.lock().map(|slot| slot.is_some()).unwrap_or(false)
}

/// 给控制台中断处理用：有任务在跑才拦 Ctrl+C，否则交回系统默认行为。
pub(crate) fn running_now() -> bool {
    running()
}

/// 这个任务号是否还挂在槽里。看门狗靠它判断「要不要继续等」，任务收尾后自然退出。
fn task_alive(id: u64) -> bool {
    RUNNING
        .lock()
        .map(|slot| slot.map(|task| task.id) == Some(id))
        .unwrap_or(false)
}

/// 撞到超时被杀掉的任务 id。和取消一样，光看子进程退出码分不出来。
static TIMED_OUT: Mutex<Option<u64>> = Mutex::new(None);

fn mark_timed_out(id: u64) {
    if let Ok(mut slot) = TIMED_OUT.lock() {
        *slot = Some(id);
    }
}

fn was_timed_out(id: u64) -> bool {
    TIMED_OUT
        .lock()
        .map(|slot| *slot == Some(id))
        .unwrap_or(false)
}

fn clear_timed_out(id: u64) {
    if let Ok(mut slot) = TIMED_OUT.lock()
        && *slot == Some(id)
    {
        *slot = None;
    }
}

/// 被用户取消的任务 id。子进程被 taskkill 杀掉后只能拿到「退出码非零」，
/// 光看退出码分不清「编译失败」和「用户不要了」，这里单独记一笔。
static CANCELLED: Mutex<Option<u64>> = Mutex::new(None);

fn mark_cancelled(id: u64) {
    if let Ok(mut slot) = CANCELLED.lock() {
        *slot = Some(id);
    }
}

fn was_cancelled(id: u64) -> bool {
    CANCELLED
        .lock()
        .map(|slot| *slot == Some(id))
        .unwrap_or(false)
}

fn clear_cancelled(id: u64) {
    if let Ok(mut slot) = CANCELLED.lock()
        && *slot == Some(id)
    {
        *slot = None;
    }
}


/// 缺省按「开着」处理：老配置文件里没这个键，不该因为多了个开关就把功能关了。
fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub(crate) struct Request {
    #[serde(default)]
    pub python: String,
    pub script: String,
    #[serde(default)]
    pub out_dir: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub onefile: bool,
    #[serde(default)]
    pub console: bool,
    #[serde(default)]
    pub show_progress: bool,
    #[serde(default)]
    pub download: bool,
    /// 打包完试运行一次产物，用来抓「编译成功但一启动就缺包」这类问题
    #[serde(default)]
    pub smoke: bool,
    /// 内存吃紧时是否自动降级：预置 `--onefile-no-compression`、按可用内存压并行数，
    /// 以及撞上压缩 OOM 后再摘掉压缩重跑一次。关掉它，参数就完全照请求来，不多塞一个。
    #[serde(default = "yes")]
    pub degrade: bool,
    /// 路径含中文导致失败时，在输出盘符下建纯英文工作区再试一次。
    /// 默认关闭：这会把工程复制到另一个目录，得让用户自己决定要不要。
    #[serde(default)]
    pub ascii_retry: bool,
    /// "msvc" 或 "gcc"；不指定的话 Nuitka 会自己挑，往往挑错
    #[serde(default)]
    pub compiler: String,
    #[serde(default)]
    pub extra: String,
    /// Nuitka 插件，例如 pyside6 / pyqt6 / tk-inter
    #[serde(default)]
    pub plugins: Vec<String>,
    #[serde(default)]
    pub include_packages: Vec<String>,
    #[serde(default)]
    pub include_modules: Vec<String>,
    /// "源目录=目标目录"，对应 --include-data-dir
    #[serde(default)]
    pub include_data_dirs: Vec<String>,
    /// "源文件=目标文件"，对应 --include-data-files
    #[serde(default)]
    pub include_data_files: Vec<String>,
    #[serde(default)]
    pub uac_admin: bool,
    #[serde(default)]
    pub uac_uiaccess: bool,
    #[serde(default)]
    pub company_name: String,
    #[serde(default)]
    pub product_name: String,
    #[serde(default)]
    pub file_version: String,
    #[serde(default)]
    pub product_version: String,
    #[serde(default)]
    pub copyright: String,
    /// 0 表示按内存自动决定并行数
    #[serde(default)]
    pub jobs: u32,
    /// 单文件模式下强制关闭压缩
    #[serde(default)]
    pub no_compression: bool,
    /// "" 自动 / "yes" / "no"
    #[serde(default)]
    pub lto: String,
    /// 极端模式本次目标：size / speed / balanced，空串表示不启用。
    #[serde(default)]
    pub goal: String,
    /// 预构建闭包交给 Nuitka 的 --nofollow-import-to；由 extreme 预检填写。
    #[serde(default)]
    pub nofollow_imports: Vec<String>,
    /// 本次档位决定的 --python-flag；由 extreme 预检填写。
    #[serde(default)]
    pub forbidden_python_flags: Vec<String>,
    /// 闭包确认未触达的可选链，对应 --noinclude-<name>-mode=nofollow。
    #[serde(default)]
    pub forbidden_noinclude: Vec<String>,
}

impl Request {
    /// 编译自检用的请求：只把脚本、输出目录和编译器定死，其余出厂默认。
    ///
    /// 关键点是它必须和真打包走同一个 `arguments()`——自检自己另写一套命令行的时候，
    /// 它带上了 `--assume-yes-for-downloads` 而真打包没带，于是「自检通过、真打包 FATAL」。
    pub(crate) fn selfcheck(python: &Path, script: &Path, out_dir: &Path, compiler: String) -> Self {
        Self {
            python: python.display().to_string(),
            script: script.display().to_string(),
            out_dir: out_dir.display().to_string(),
            name: "selfcheck".to_string(),
            icon: String::new(),
            // 单文件：和用户最常见的用法一致，也顺带验证 onefile 那条链路
            onefile: true,
            console: true,
            show_progress: false,
            // 允许自动补 dependency walker，否则新机器第一次自检必然失败
            download: true,
            smoke: false,
            degrade: true,
            ascii_retry: false,
            compiler,
            extra: String::new(),
            plugins: Vec::new(),
            include_packages: Vec::new(),
            include_modules: Vec::new(),
            include_data_dirs: Vec::new(),
            include_data_files: Vec::new(),
            uac_admin: false,
            uac_uiaccess: false,
            company_name: String::new(),
            product_name: String::new(),
            file_version: String::new(),
            product_version: String::new(),
            copyright: String::new(),
            jobs: 0,
            no_compression: false,
            lto: String::new(),
            goal: String::new(),
            nofollow_imports: Vec::new(),
            forbidden_python_flags: Vec::new(),
            forbidden_noinclude: Vec::new(),
        }
    }
}

/// 打包结果的细分类别。CLI 层据此选退出码；界面只看 `ok`，不读这个字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub(crate) enum OutcomeKind {
    /// 成功
    #[default]
    Success,
    /// 用户取消
    Cancelled,
    /// 超过 `--timeout`，被看门狗连进程树一起结束
    Timeout,
    /// Nuitka 编译本身失败（脚本错、语法错、链接错等）
    CompileFailed,
    /// 编译通过但启动缺包
    SmokeMissing,
    /// 编译通过但一启动就崩溃
    SmokeCrashed,
    /// 编译成功但没找到产物
    NoProduct,
}

#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct Outcome {
    pub ok: bool,
    pub target: String,
    pub seconds: u64,
    pub detail: String,
    /// 失败类别，CLI 用来选退出码；界面不消费
    #[serde(default)]
    pub kind: OutcomeKind,
    /// Nuitka 自己降级 / 关掉某项能力时，翻成用户看得懂的一句话，界面据此弹窗。
    pub notices: Vec<String>,
    /// 走了「纯英文工作区重试」时记下工作区路径，界面用它弹一句说明；没走就是空串
    #[serde(default)]
    pub escaped_to: String,
    /// 极端模式摘要（已启用时才有）；普通构建为空串。
    #[serde(default)]
    pub forbidden_summary: String,
}

/// 只在日志里躺着的已知警告，命中就翻译成面向用户的一句话。
/// 判据必须来自 Nuitka 的真实输出：它会在系统里另找一个带 zstandard 的 Python，
/// 我们自己预检反而会误报。
const NOTICES: &[(&str, &str)] = &[(
    "Onefile mode cannot compress without 'zstandard'",
    "单文件模式这次没有压缩：当前 Python 环境缺 zstandard，Nuitka 把整个 payload 原样塞进了 exe。\
功能不受影响，但体积会明显偏大，首次启动也会稍慢一点。",
)];

fn notice_for(line: &str) -> Option<&'static str> {
    NOTICES
        .iter()
        .find(|(needle, _)| line.contains(needle))
        .map(|(_, text)| *text)
}

/// 实际传给 Nuitka 的参数（不含 python 自身）。
pub(crate) fn arguments(request: &Request) -> Vec<String> {
    arguments_for(request, available_memory_mb())
}

/// 内存作为参数传进来，测试才能固定住「内存多」「内存少」两种世界。
fn arguments_for(request: &Request, free_mb: Option<u64>) -> Vec<String> {
    let mut args: Vec<String> = vec!["-m".into(), "nuitka".into()];
    args.push(
        if request.onefile {
            "--onefile"
        } else {
            "--standalone"
        }
        .to_string(),
    );
    // 压缩阶段按 CPU 核数开线程，内存小的机器会直接把内存吃爆。
    // 用户关掉自动降级时这段整块跳过：压缩照开、并行照默认，崩了就把原始报错丢给他。
    let explicit_jobs = request.jobs > 0;
    let compression_off = request.no_compression
        || request.extra.contains("--onefile-no-compression");
    if request.onefile && request.no_compression && !request.extra.contains("--onefile-no-compression")
    {
        args.push("--onefile-no-compression".into());
    }
    if explicit_jobs {
        args.push(format!("--jobs={}", request.jobs));
    } else if request.onefile && request.degrade {
        if !compression_off && compression_unaffordable_for(free_mb) {
            // 与其跑到 96% 再摊一句 Allocation error，不如一开始就不压
            args.push("--onefile-no-compression".into());
        } else if let Some(jobs) = free_mb.and_then(|free| jobs_for(free, cores())) {
            args.push(format!("--jobs={jobs}"));
        }
    }
    args.push(format!(
        "--windows-console-mode={}",
        if request.console { "force" } else { "disable" }
    ));
    if request.show_progress {
        args.push("--show-progress".to_string());
    }
    if request.download {
        args.push("--assume-yes-for-downloads".to_string());
    }
    // 必须显式指定后端：Windows 上 Nuitka 默认走 MinGW，会无视已经验证过的 MSVC
    if let Some(rest) = request.compiler.strip_prefix("msvc") {
        // "msvc:14.50" 里带版本号；没带就退回 latest，再不行用环境变量钉死
        let version = rest.trim_start_matches(':').trim();
        let version = if version.is_empty() {
            std::env::var("NUITKA_RS_MSVC").unwrap_or_else(|_| "latest".to_string())
        } else {
            version.to_string()
        };
        args.push(format!("--msvc={version}"));
    } else if request.compiler == "gcc" {
        args.push("--mingw64".to_string());
    }
    // 输出目录不填时按入口脚本所在目录，和 run() 里的 target 计算保持一致。
    // 不显式传给 Nuitka 的话它会写到当前工作目录，产物就「找不到」了。
    let out_dir = clean(&request.out_dir).map(PathBuf::from).or_else(|| {
        Path::new(&request.script)
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
    });
    if let Some(dir) = out_dir {
        args.push(format!("--output-dir={}", dir.display()));
    }
    if let Some(name) = clean(&request.name) {
        args.push(format!("--output-filename={name}"));
        // 单目录模式下 --output-filename 只改 dist 里的 exe 名，dist 文件夹仍按入口脚本命名；
        // 前端产物提示认的是“程序名.dist”，所以这里也要把文件夹名一起钉住。
        if !request.onefile {
            args.push(format!("--output-folder-name={name}"));
        }
    }
    if let Some(icon) = clean(&request.icon) {
        args.push(format!("--windows-icon-from-ico={icon}"));
    }
    for plugin in &request.plugins {
        if let Some(name) = clean(plugin) {
            args.push(format!("--enable-plugin={name}"));
        }
    }
    for package in &request.include_packages {
        if let Some(name) = clean(package) {
            args.push(format!("--include-package={name}"));
        }
    }
    for module in &request.include_modules {
        if let Some(name) = clean(module) {
            args.push(format!("--include-module={name}"));
        }
    }
    // 数据路径按入口脚本所在目录解析：Nuitka 是按它自己的工作目录（Nuitka++ 的 exe 目录）
    // 解析的，用户写 `UI=UI` 会得到 "must specify existing source data directory"。
    let script_dir = Path::new(&request.script)
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .or_else(|| std::env::current_dir().ok());
    for pair in &request.include_data_dirs {
        if let Some(value) = clean(pair) {
            args.push(format!("--include-data-dir={}", resolve_data(value, script_dir.as_deref())));
        }
    }
    for pair in &request.include_data_files {
        if let Some(value) = clean(pair) {
            args.push(format!("--include-data-files={}", resolve_data(value, script_dir.as_deref())));
        }
    }
    if request.uac_admin {
        args.push("--windows-uac-admin".into());
    }
    if request.uac_uiaccess {
        args.push("--windows-uac-uiaccess".into());
    }
    if let Some(value) = clean(&request.company_name) {
        args.push(format!("--company-name={value}"));
    }
    if let Some(value) = clean(&request.product_name) {
        args.push(format!("--product-name={value}"));
    }
    if let Some(value) = clean(&request.file_version) {
        args.push(format!("--file-version={value}"));
    }
    if let Some(value) = clean(&request.product_version) {
        args.push(format!("--product-version={value}"));
    }
    if let Some(value) = clean(&request.copyright) {
        args.push(format!("--copyright={value}"));
    }
    match request.lto.as_str() {
        "yes" => args.push("--lto=yes".into()),
        "no" => args.push("--lto=no".into()),
        _ => {}
    }
    // 极端模式只「加」参数，不覆盖用户自己写在 --extra 里的开关；重复的同一个
    // python-flag / nofollow 声明不会再次追加。
    let extra = extra_tokens(&request.extra);
    for flag in &request.forbidden_python_flags {
        let flag = flag.trim();
        if flag.is_empty() {
            continue;
        }
        let already = extra.iter().any(|token| {
            token
                .strip_prefix("--python-flag=")
                .is_some_and(|value| value.split(',').any(|part| part.trim() == flag))
        });
        if !already {
            args.push(format!("--python-flag={flag}"));
        }
    }
    let explicit_nofollow = extra.iter().any(|token| {
        token == "--follow-imports" || token.starts_with("--nofollow-import-to")
    });
    if !explicit_nofollow {
        for package in &request.nofollow_imports {
            if !package.trim().is_empty() {
                args.push(format!("--nofollow-import-to={}", package.trim()));
            }
        }
    }
    for chain in &request.forbidden_noinclude {
        let chain = chain.trim().to_ascii_lowercase();
        if matches!(chain.as_str(), "pytest" | "setuptools" | "unittest" | "pydoc") {
            let prefix = format!("--noinclude-{chain}-mode");
            if !extra.iter().any(|token| token.starts_with(&prefix)) {
                args.push(format!("{prefix}=nofollow"));
            }
        }
    }
    args.extend(extra);
    args.push(request.script.clone());
    args
}

/// 按空白切附加参数，但 `"` 包起来的部分算一个整体。
///
/// 直接 `split_whitespace` 会把 `--include-data-dir=D:\我的 数据=data` 切成两段，
/// Nuitka 于是收到两个错参数。Windows 上带空格的路径太常见了。
/// Nuitka 子进程的工作目录 = 入口脚本所在目录。
///
/// 这样所有相对路径（`UI=UI`、附加参数里的相对路径、相对输出目录）都和
/// 「在工程目录里敲命令」一致，用户不必写绝对路径。
fn request_dir(request: &Request) -> Option<PathBuf> {
    let script = Path::new(request.script.trim());
    let parent = script.parent()?;
    if parent.as_os_str().is_empty() {
        return None;
    }
    Some(if parent.is_absolute() {
        parent.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(parent)
    })
}

/// `--include-data-dir=UI=UI` 里的相对源路径，按入口脚本所在目录补成绝对路径。
///
/// Nuitka 是按自己的工作目录解析的，而 Nuitka++ 的工作目录是它 exe 所在目录，
/// 用户按直觉写 `UI=UI` 必然报 "must specify existing source data directory"。
/// 目标路径（产物里的位置）保持原样，只补源路径。
fn resolve_data(value: &str, base: Option<&Path>) -> String {
    // 只写 `UI` 也认：等于 `UI=UI`。用户不用记「源=目标」，更接近平时敲命令的手感。
    let (source, target) = match value.split_once('=') {
        Some((source, target)) => (source.trim(), target.trim().to_string()),
        None => {
            let source = value.trim();
            let target = Path::new(source)
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| source.to_string());
            (source, target)
        }
    };
    if source.is_empty() {
        return value.to_string();
    }
    let Some(base) = base else {
        return if target.is_empty() {
            value.to_string()
        } else {
            format!("{source}={target}")
        };
    };
    let resolved = if Path::new(source).is_absolute() {
        PathBuf::from(source)
    } else {
        base.join(source)
    };
    format!("{}={target}", resolved.display())
}

pub(crate) fn extra_tokens(extra: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut started = false;

    for ch in extra.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                started = true;
            }
            ch if ch.is_whitespace() && !in_quotes => {
                if started {
                    tokens.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            ch => {
                current.push(ch);
                started = true;
            }
        }
    }
    if started {
        tokens.push(current);
    }
    tokens
}

/// 只有失败信息落在编译器身上，才值得换后端再编一遍。
///
/// 反例：脚本语法错、缺模块、路径写错——这些换 gcc 也一样失败，
/// 白白多等一整轮完整编译，用户最后看到的还是同一句报错。
fn is_compiler_failure(detail: &str) -> bool {
    const HINTS: &[&str] = &[
        "cl.exe",
        "link.exe",
        "msvc",
        "vcvars",
        "visual studio",
        "工具集",
    ];
    let lower = detail.to_lowercase();
    HINTS.iter().any(|hint| lower.contains(hint))
}

/// 一行输出算不算「值得给用户看的报错」。
///
/// 只认大写的 `FATAL` / `ERROR` 是不够的：Nuitka 最后崩在 Python 异常里时，
/// 真正的原因行长这样——`zstandard.backend_c.ZstdError: zstd compress error: ...`，
/// 里面没有任何大写关键字，于是被漏掉，界面只剩一句「退出码 1」。
fn is_problem_line(line: &str) -> bool {
    if line.contains("FATAL") || line.contains("ERROR") {
        return true;
    }
    let lower = line.to_lowercase();
    lower.contains("error:") || lower.contains("traceback (most recent call last)")
}

/// 单文件压缩阶段内存不够。这不是打包失败，只是压缩器要一次性申请一大块内存没排到。
fn is_compression_oom(detail: &str) -> bool {
    let lower = detail.to_lowercase();
    (lower.contains("zstd") || lower.contains("zstandard"))
        && (lower.contains("allocation")
            || lower.contains("not enough memory")
            || lower.contains("out of memory")
            || lower.contains("内存不足"))
}

/// Nuitka 在 Windows 上给 cl.exe 套了一层 clcache 编译缓存。
///
/// 它先把 object 算到 `Cache\clcache\objects\<hash>\object`，再把这个路径交给 scons 去取。
/// 新版 MSVC（14.50 / VS18 BuildTools）上这层只算哈希、不写文件，于是 scons 拿到一句
/// `No such file or directory` 就直接 FATAL——快得像编译器根本没被叫起来过。
/// 关掉这层缓存（`--disable-cache=ccache`）cl.exe 就正常出 .obj。
fn is_clcache_miss(line: &str) -> bool {
    line.contains("clcache") && line.contains("No such file or directory")
}

/// clcache 的对象目录里现在有多少个文件；目录不存在返回 None（Nuitka 还没建过缓存）。
pub(crate) fn cache_objects() -> Option<usize> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    let objects = PathBuf::from(local)
        .join("Nuitka")
        .join("Nuitka")
        .join("Cache")
        .join("clcache")
        .join("objects");
    if !objects.is_dir() {
        return None;
    }
    // 层级是 objects/<3位>/<32位>/object，两层层级足够数完
    Some(count_files(&objects, 2))
}

/// 缓存状态的粗分类，给「自检结论还作不作数」的指纹用。
pub(crate) fn cache_tag() -> &'static str {
    match cache_objects() {
        None => "absent",
        Some(0) => "empty",
        Some(_) => "present",
    }
}

/// 同上，给日志和界面用的中文说法。
pub(crate) fn cache_tag_text() -> &'static str {
    match cache_tag() {
        "absent" => "未建",
        "empty" => "空的",
        _ => "正常",
    }
}

/// clcache 的对象目录存在、里面却一个文件都没有：说明它从来没写成功过。
///
/// 既然一次都没命中过，关掉它不会损失任何加速，还能省掉「先白跑一遍再 FATAL」的那一轮。
/// 目录不存在时不动手：那是 Nuitka 还没建缓存，正常。
fn clcache_never_wrote() -> bool {
    cache_objects() == Some(0)
}

/// MSVC 后端 + 缓存从没写成功过时，往参数里补 `--disable-cache=ccache`。
///
/// 打包和编译自检都走这里，免得再次出现「一条链路关缓存、另一条没关」的分叉。
/// 返回 Some(原因) 表示这次加了参数。
pub(crate) fn skip_broken_cache(args: &mut Vec<String>) -> Option<&'static str> {
    let msvc = args.iter().any(|arg| arg.starts_with("--msvc"));
    if !msvc || args.iter().any(|arg| arg.starts_with("--disable-cache")) || !clcache_never_wrote() {
        return None;
    }
    args.push("--disable-cache=ccache".to_string());
    Some("Nuitka 的编译缓存（clcache）写不进对象文件，这台机器上开着它只会白跑一遍再报 FATAL")
}

fn count_files(dir: &Path, depth: u8) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_file() {
            total += 1;
        } else if kind.is_dir() && depth > 0 {
            total += count_files(&entry.path(), depth - 1);
        }
    }
    total
}

/// 产物试运行的观察窗口。单文件产物要先自解压，几秒钟都算正常。
const SMOKE_SECONDS: u64 = 8;

pub(crate) enum Smoke {
    /// 起来了（包括还在跑=GUI 程序启动成功）
    Started,
    /// 一启动就死在缺包上
    Missing(Vec<String>),
    /// 一启动就抛异常退出：不是缺包，但同样跑不起来
    Crashed { code: i32, detail: String },
}

/// 真跑一次产物。这是唯一能抓「动态导入缺包」的手段：
/// 编译时 Nuitka 只跟静态 import 图，`importlib.import_module("yaml")` 它看不见。
pub(crate) fn smoke_run(exe: &Path) -> Result<Smoke, BuildError> {
    let mut command = crate::util::command(exe);
    // 按用户双击的方式跑：当前目录设成产物所在目录。
    // 脚本里 `open("UI/Style1.qss")` 这种相对路径、同目录的 config.ini 都靠它才对得上；
    // 用 Nuitka++ 自己的目录当 CWD 会把「找得到」误判成「找不到」或反过来。
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| BuildError::Environment(format!("无法启动产物：{error}")))?;

    let sink = Arc::new(Mutex::new(String::new()));
    let mut readers = Vec::new();
    if let Some(stream) = child.stdout.take() {
        readers.push(collect_text(stream, sink.clone()));
    }
    if let Some(stream) = child.stderr.take() {
        readers.push(collect_text(stream, sink.clone()));
    }

    let deadline = Instant::now() + Duration::from_secs(SMOKE_SECONDS);
    let mut status = None;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(finished)) => {
                status = Some(finished);
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(150)),
            Err(error) => return Err(BuildError::Environment(format!("无法读取产物状态：{error}"))),
        }
    }
    // 到了时限还在跑，说明程序活着；不能把它留在后台挡着用户的文件
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    for reader in readers {
        let _ = reader.join();
    }

    let text = sink.lock().map(|text| text.clone()).unwrap_or_default();
    crate::nuitka::log::write(&format!(
        "产物试运行：{}",
        text.lines().take(20).collect::<Vec<_>>().join(" / ")
    ));

    match status {
        Some(finished) if !finished.success() => {
            let modules = missing_modules(&text);
            if !modules.is_empty() {
                Ok(Smoke::Missing(modules))
            } else if let Some(detail) = crash_detail(&text) {
                // 不是缺包，但带 traceback 退出：GUI 关了控制台，用户只会看到「双击没反应」，
                // 不能把这种当成启动成功
                Ok(Smoke::Crashed {
                    code: finished.code().unwrap_or(-1),
                    detail,
                })
            } else {
                // 退出了但看不出崩在哪：可能是需要命令行参数，也可能是缺非 Python 运行库。
                // 这种情况不判失败，免得误伤参数驱动的程序。
                Ok(Smoke::Started)
            }
        }
        _ => Ok(Smoke::Started),
    }
}

/// 从产物输出里找「Python 抛了没接住的异常」的证据，取最后一行当摘要。
///
/// 缺包已经由 `missing_modules` 单独处理；这里兜的是 `FileNotFoundError`、
/// `RuntimeError` 这类同样让人「双击没反应」的崩溃。
fn crash_detail(text: &str) -> Option<String> {
    let mut traceback = false;
    let mut last: Option<&str> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("Traceback (most recent call last)") {
            traceback = true;
            continue;
        }
        // 栈帧的两行（File "...", line N / 源码回显）不是摘要，跳过
        if trimmed.starts_with("File \"") || trimmed.starts_with("    ") {
            continue;
        }
        last = Some(trimmed);
    }
    if traceback {
        last.map(str::to_string)
    } else {
        None
    }
}

/// 从产物输出里抠出 `No module named 'xxx'` 的模块名，顶层去重。
fn missing_modules(text: &str) -> Vec<String> {
    const MARK: &str = "No module named ";
    let mut found: Vec<String> = Vec::new();
    for line in text.lines() {
        let Some(at) = line.find(MARK) else { continue };
        let rest = &line[at + MARK.len()..];
        // 报错文本里模块名一般带引号：No module named 'yaml'
        let rest = rest.trim_start_matches(['\'', '"']);
        let name: String = rest
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_' || *ch == '.')
            .collect();
        let top = name.split('.').next().unwrap_or("").to_string();
        if !top.is_empty() && !found.contains(&top) {
            found.push(top);
        }
    }
    found
}

/// 读子进程的每一行，攒进一个共享字符串。
fn collect_text<R: Read + Send + 'static>(stream: R, sink: Arc<Mutex<String>>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buffer: Vec<u8> = Vec::new();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) => break,
                Ok(_) => {
                    let line = decode_line(&buffer);
                    if let Ok(mut text) = sink.lock() {
                        text.push_str(&line);
                        text.push('\n');
                    }
                }
                Err(_) => break,
            }
        }
    })
}

fn clean(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// zstd level 22 每个压缩线程要几百 MB。Nuitka 默认按 CPU 核数开线程，
/// 内存不够的机器会在压缩阶段直接 `Allocation error : not enough memory`。
const COMPRESSION_WORKER_MB: u64 = 600;

/// 低于这个可用内存就干脆不压缩。实测 1 GB 可用内存在 zstd 高压缩级别下也会失败，
/// 所以门槛按「能跑起来」留足余量，不按「理论上够」。
const COMPRESSION_MIN_MB: u64 = 1500;

/// 当前机器的内存够不够跑一轮单文件压缩。
fn compression_unaffordable() -> bool {
    available_memory_mb()
        .map(|free| free < COMPRESSION_MIN_MB)
        .unwrap_or(false)
}

#[cfg(windows)]
fn available_memory_mb() -> Option<u64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut status).ok()? };
    Some(status.ullAvailPhys / (1024 * 1024))
}

#[cfg(not(windows))]
fn available_memory_mb() -> Option<u64> {
    None
}

fn cores() -> usize {
    std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
}

fn jobs_for(free_mb: u64, cores: usize) -> Option<usize> {
    let affordable = (free_mb / COMPRESSION_WORKER_MB).max(1) as usize;
    (affordable < cores).then_some(affordable)
}

/// 内存够不够跑一轮压缩。拿不到内存数据时按「够」处理：不能因为读不到就替用户决定不压。
fn compression_unaffordable_for(free_mb: Option<u64>) -> bool {
    free_mb.map(|free| free < COMPRESSION_MIN_MB).unwrap_or(false)
}

/// 单文件压缩要用到 Python 里的 zstandard；没有它 Nuitka 会静默降级成不压缩。
pub(crate) fn compression_ready(python: &Path) -> bool {
    crate::util::command(python)
        .args(["-c", "import zstandard"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn quote(value: &str) -> String {
    if value.contains(' ') {
        format!("\"{value}\"")
    } else {
        value.to_string()
    }
}

/// 给界面看的完整命令行，保证和真正执行的是同一份参数。
pub(crate) fn command_line(request: &Request) -> String {
    let python = clean(&request.python).unwrap_or("python");
    let mut parts = vec![quote(python)];
    for argument in arguments(request) {
        if let Some(rest) = argument
            .strip_prefix("--output-dir=")
            .or_else(|| argument.strip_prefix("--output-filename="))
            .or_else(|| argument.strip_prefix("--windows-icon-from-ico="))
        {
            let flag = argument.split('=').next().unwrap_or_default();
            parts.push(format!("{flag}={}", quote(rest)));
        } else {
            parts.push(quote(&argument));
        }
    }
    parts.join(" ")
}

fn plus_value(args: &mut Vec<String>, flag: &str, value: &str) {
    if !value.trim().is_empty() {
        args.push(flag.to_string());
        args.push(value.to_string());
    }
}

/// 把界面这份请求写成 Nuitka++ 自己的命令行语法（不含 exe 本身）。
///
/// 这里必须覆盖请求里的全部打包字段：尤其是 `progress` / `ascii_retry`，
/// 它们在 Nuitka++ 里也是行为开关，不能简单漏掉，否则“同一配置的另一种写法”
/// 复制出去后会悄悄变成另一种打包行为。
pub(crate) fn plus_arguments(request: &Request) -> Vec<String> {
    let mut args = vec!["--build".to_string(), request.script.clone()];
    plus_value(&mut args, "--out", &request.out_dir);
    plus_value(&mut args, "--name", &request.name);
    plus_value(&mut args, "--icon", &request.icon);
    args.push(if request.onefile { "--onefile" } else { "--standalone" }.to_string());
    args.push(if request.console { "--console" } else { "--windowed" }.to_string());
    plus_value(&mut args, "--python", &request.python);
    plus_value(&mut args, "--compiler", &request.compiler);
    args.push(if request.show_progress { "--progress" } else { "--no-progress" }.to_string());
    args.push(if request.download { "--download" } else { "--no-download" }.to_string());
    args.push(if request.smoke { "--smoke" } else { "--no-smoke" }.to_string());
    args.push(if request.degrade { "--degrade" } else { "--no-degrade" }.to_string());
    args.push(if request.ascii_retry {
        "--ascii-retry"
    } else {
        "--no-ascii-retry"
    }.to_string());
    for plugin in &request.plugins {
        if !plugin.trim().is_empty() {
            args.push("--plugin".to_string());
            args.push(plugin.clone());
        }
    }
    for package in &request.include_packages {
        if !package.trim().is_empty() {
            args.push("--include-package".to_string());
            args.push(package.clone());
        }
    }
    for module in &request.include_modules {
        if !module.trim().is_empty() {
            args.push("--include-module".to_string());
            args.push(module.clone());
        }
    }
    for pair in &request.include_data_dirs {
        if !pair.trim().is_empty() {
            args.push("--include-data-dir".to_string());
            args.push(pair.clone());
        }
    }
    for pair in &request.include_data_files {
        if !pair.trim().is_empty() {
            args.push("--include-data-file".to_string());
            args.push(pair.clone());
        }
    }
    if request.uac_admin {
        args.push("--uac-admin".to_string());
    }
    if request.uac_uiaccess {
        args.push("--uac-uiaccess".to_string());
    }
    plus_value(&mut args, "--company", &request.company_name);
    plus_value(&mut args, "--product", &request.product_name);
    plus_value(&mut args, "--file-version", &request.file_version);
    plus_value(&mut args, "--product-version", &request.product_version);
    plus_value(&mut args, "--copyright", &request.copyright);
    if request.jobs > 0 {
        args.push("--jobs".to_string());
        args.push(request.jobs.to_string());
    }
    if request.no_compression {
        args.push("--no-compression".to_string());
    }
    match request.lto.as_str() {
        "yes" => args.push("--lto".to_string()),
        "no" => args.push("--no-lto".to_string()),
        _ => {}
    }
    plus_value(&mut args, "--extra", &request.extra);
    args
}

/// Windows 参数转义（CommandLineToArgvW 规则）：引号前按反斜杠奇数规则转义，
/// 末尾反斜杠在收引号前加倍。这样带引号的 `--extra` 和含空格的路径都能原样交给 exe。
fn quote_plus_argument(value: &str) -> String {
    let needs_quote = value.is_empty()
        || value
            .chars()
            .any(|ch| ch.is_whitespace() || matches!(ch, '"' | '&' | '|' | '<' | '>' | '^' | '(' | ')'));
    if !needs_quote {
        return value.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for ch in value.chars() {
        if ch == '\\' {
            backslashes += 1;
            out.push(ch);
        } else if ch == '"' {
            out.push_str(&"\\".repeat(backslashes + 1));
            out.push('"');
            backslashes = 0;
        } else {
            backslashes = 0;
            out.push(ch);
        }
    }
    if backslashes > 0 {
        out.push_str(&"\\".repeat(backslashes));
    }
    out.push('"');
    out
}

/// 给界面看的 Nuitka++ 语法完整命令。和原生预览一样，和实际构建使用同一份请求。
pub(crate) fn plus_command_line(request: &Request, executable: &str) -> String {
    let executable = executable.trim();
    let executable = executable.strip_prefix(r"\\?\").unwrap_or(executable);
    let executable = if executable.is_empty() {
        "nuitka-rs.exe"
    } else {
        executable
    };
    let mut parts = vec![quote_plus_argument(executable)];
    parts.extend(
        plus_arguments(request)
            .iter()
            .map(|argument| quote_plus_argument(argument)),
    );
    parts.join(" ")
}

fn target_of(request: &Request, out_dir: &Path) -> Option<PathBuf> {
    let name = clean(&request.name)
        .map(|item| item.to_string())
        .or_else(|| {
            Path::new(&request.script)
                .file_stem()
                .map(|item| item.to_string_lossy().to_string())
        })?;
    if request.onefile {
        Some(out_dir.join(format!("{name}.exe")))
    } else {
        Some(out_dir.join(format!("{name}.dist")))
    }
}

/// 试运行要的是可执行文件：单文件模式 `target` 本身就是 exe；
/// 单目录模式 `target` 是 `xxx.dist` 目录，里面才是 `xxx.exe`。
fn product_exe(request: &Request, target: &Path) -> Option<PathBuf> {
    if target.is_file() {
        return Some(target.to_path_buf());
    }
    let name = clean(&request.name)
        .map(|item| item.to_string())
        .or_else(|| {
            Path::new(&request.script)
                .file_stem()
                .map(|item| item.to_string_lossy().to_string())
        })?;
    let exe = target.join(format!("{name}.exe"));
    exe.is_file().then_some(exe)
}

fn python_version(python: &Path) -> Option<PyVersion> {
    let output = crate::util::command(python)
        .args(["-c", "import sys;print('%d.%d.%d' % sys.version_info[:3])"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    PyVersion::parse(&text)
}

/// 界面用的粗粒度进度：从 Nuitka 的输出里认阶段。
#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct Progress {
    pub percent: u8,
    pub stage: String,
}

#[derive(Debug, Default)]
pub(crate) struct Tracker {
    total_modules: usize,
    last_percent: u8,
}

impl Tracker {
    /// 喂一行输出，只有进度真的往前走才返回。
    /// Nuitka 会跑好几遍（PASS 1 / PASS 2），模块计数会重来，所以这里必须单调。
    pub(crate) fn feed(&mut self, line: &str) -> Option<Progress> {
        let measured = self.measure(line)?;
        if measured.percent <= self.last_percent {
            return None;
        }
        self.last_percent = measured.percent;
        Some(measured)
    }

    fn measure(&mut self, line: &str) -> Option<Progress> {
        // 警告/错误行里也会出现 "Onefile"、"linking" 这类词，不能拿来算进度
        if line.contains("WARNING") || line.contains("ERROR") {
            return None;
        }

        if let Some(rest) = line.strip_prefix("Nuitka-Progress: Optimizing module ") {
            let remaining = rest
                .split(", ")
                .find_map(|part| part.strip_suffix(" more modules to go after that."))
                .and_then(|value| value.parse::<usize>().ok())?;
            // 每一遍开头会有 "0 more modules"（比如 __main__），那是个假总数
            if remaining < 2 {
                return None;
            }
            self.total_modules = self.total_modules.max(remaining + 1);
            let done = self.total_modules.saturating_sub(remaining);
            let ratio = done as f32 / self.total_modules as f32;
            return Some(Progress {
                percent: (8.0 + ratio * 50.0).round() as u8,
                stage: "分析依赖模块".to_string(),
            });
        }

        let milestones: &[(&str, u8, &str)] = &[
            ("Starting Python compilation", 4, "读取脚本"),
            ("Completed Python level compilation", 62, "完成 Python 层编译"),
            ("Generating source code", 68, "生成 C 代码"),
            ("Running data composer", 72, "整理常量数据"),
            ("Running C compilation via Scons", 76, "编译 C 代码"),
            ("Backend C compiler", 80, "调用编译器"),
            ("Backend C linking", 88, "链接"),
            ("Onefile C compiler", 92, "打包引导程序"),
            ("Onefile C linking", 95, "生成单文件"),
        ];

        for (needle, percent, stage) in milestones {
            if line.contains(needle) {
                return Some(Progress {
                    percent: *percent,
                    stage: stage.to_string(),
                });
            }
        }
        None
    }
}

/// 取消 / 超时属于「被打断」，不是编译失败：四条重试路径都从这里收尾，
/// 免得每个分支各拼一份 Outcome，也保证退出码 21 / 22 不会互相盖掉。
fn stopped(
    result: &RunResult,
    started: Instant,
    notices: &[String],
    escaped_to: &str,
    timeout: Option<Duration>,
) -> Option<Outcome> {
    if !result.cancelled && !result.timed_out {
        return None;
    }
    let seconds = started.elapsed().as_secs();
    let (kind, detail) = if result.timed_out {
        log::info(&format!("打包超时（{seconds} 秒）"));
        let detail = match timeout {
            Some(limit) if limit.as_secs() > 0 => format!(
                "超过 {} 秒还没打完，已终止（Nuitka 和它拉起的编译器进程一起结束）",
                limit.as_secs()
            ),
            _ => "打包超时，已终止".to_string(),
        };
        (OutcomeKind::Timeout, detail)
    } else {
        log::info(&format!("打包已取消（{seconds} 秒）"));
        (OutcomeKind::Cancelled, "已取消".to_string())
    };
    Some(Outcome {
        ok: false,
        target: String::new(),
        seconds,
        detail,
        kind,
        notices: notices.to_vec(),
        escaped_to: escaped_to.to_string(),
        forbidden_summary: String::new(),
    })
}

/// 跑一次打包，逐行把输出交给回调。
pub(crate) fn run<F: FnMut(&str)>(request: &Request, on_line: F) -> Result<Outcome, BuildError> {
    run_with_timeout(request, None, on_line)
}

/// 带超时上限的打包。`timeout` 是整次打包（含各种重试）的总预算；
/// 到点由看门狗把 Nuitka 的进程树一起结束，结果标成 `OutcomeKind::Timeout`。
pub(crate) fn run_with_timeout<F: FnMut(&str)>(
    request: &Request,
    timeout: Option<Duration>,
    mut on_line: F,
) -> Result<Outcome, BuildError> {
    let deadline = timeout.map(|limit| Instant::now() + limit);
    // 极端模式预检会往本次请求上补编译期开关；只改副本，绝不能污染调用方的配置。
    let mut owned_request = request.clone();
    let request = &mut owned_request;
    // 计时从进函数就开始：环境探测（python / 编译器）也要算进总时长，
    // 否则「超时 6 秒」却报 seconds: 3，读日志的人会以为哪里算错了。
    let started = Instant::now();
    let script_path = Path::new(request.script.trim()).to_path_buf();
    let script = script_path.as_path();
    if !script.is_file() {
        return Err(BuildError::ScriptMissing(format!(
            "入口脚本不存在：{}",
            script.display()
        )));
    }

    let python = clean(&request.python)
        .map(PathBuf::from)
        .ok_or_else(|| BuildError::Environment("还没找到可用的 Python，请先准备环境".to_string()))?;
    if !python.is_file() {
        return Err(BuildError::PythonMissing(format!(
            "Python 不存在：{}",
            python.display()
        )));
    }

    let out_dir = match clean(&request.out_dir) {
        Some(dir) => PathBuf::from(dir),
        None => script
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| {
                std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
            }),
    };
    std::fs::create_dir_all(&out_dir)
        .map_err(|error| BuildError::OutDirCreate(format!("创建输出目录失败：{error}")))?;

    // 图标路径错的话 Nuitka 会编译到一半才报错，提前拦住
    if let Some(icon) = clean(&request.icon) {
        let path = Path::new(icon);
        if !path.is_file() {
            return Err(BuildError::IconMissing(format!(
                "图标文件不存在：{}",
                path.display()
            )));
        }
        let is_ico = path
            .extension()
            .map(|ext| ext.to_string_lossy().eq_ignore_ascii_case("ico"))
            .unwrap_or(false);
        if !is_ico {
            return Err(BuildError::IconNotIco(format!(
                "图标必须是 .ico 文件：{}",
                path.display()
            )));
        }
    }

    if running() {
        return Err(BuildError::Busy("已经有一个打包任务在跑".to_string()));
    }

    let version = python_version(&python);
    // 3.13 起 --mingw64 会被 Nuitka 直接拒绝，别等编译到一半才炸
    if request.compiler == "gcc" && !version.map(toolchain::mingw_ok).unwrap_or(true) {
        return Err(BuildError::Environment(
            "Python 3.13 起不能用 winlibs gcc（Nuitka 不支持 --mingw64），请改用 MSVC".to_string(),
        ));
    }
    let tool = version.and_then(toolchain::resolve);
    let extreme = super::extreme::prepare_build(request, &python, &out_dir, &mut on_line)
        .map_err(BuildError::Environment)?;
    if let Some(tool) = &tool {
        on_line(&format!("[环境] 使用编译器：{}", tool.describe()));
    }
    on_line(&format!("[命令] {}", command_line(request)));
    log::info(&format!(
        "开始打包：{} / 编译器 {}",
        command_line(request),
        tool.as_ref()
            .map(|item| item.describe())
            .unwrap_or_else(|| "未检测到".to_string())
    ));

    let mut args = arguments(request);
    let mut notices: Vec<String> = Vec::new();
    // MSVC 后端才会走 clcache。它一次都没写成功过的话，第一遍必然在半路 FATAL，
    // 索性开工前就关掉，别让用户白等一整轮 Python 层编译。
    if let Some(reason) = skip_broken_cache(&mut args) {
        on_line(&format!("[缓存] 这次直接不用编译缓存：{reason}"));
        log::info(&format!("预先加 --disable-cache=ccache：{reason}"));
    }
    // 在入口脚本所在目录里跑 Nuitka：用户写 `UI=UI`、`--include-data-dir=UI=UI`
    // 都按工程目录解析，和在 cmd 里 cd 过去敲命令一个效果，不用写绝对路径。
    let work_dir = request_dir(request);

    // 内存不够时 arguments() 已经自己加了 --onefile-no-compression，
    // 这里把原因说给用户听，否则他只会觉得「怎么这次没压缩」
    if request.onefile
        && compression_unaffordable()
        && !request.extra.contains("--onefile-no-compression")
    {
        let free = available_memory_mb().unwrap_or(0);
        let notice = format!(
            "这次单文件没有压缩：打包时可用内存只有 {free} MB，压缩器起不来（会直接 Allocation error）。\
功能不受影响，但体积会明显偏大。关掉一些程序再打包就能恢复压缩。"
        );
        on_line(&format!("[内存] {}", notice));
        notices.push(notice);
    }

    let mut result = execute(
        &python,
        &args,
        tool.as_ref(),
        &mut notices,
        &mut on_line,
        None,
        work_dir.as_deref(),
        deadline,
    )?;

    if let Some(outcome) = stopped(&result, started, &notices, "", timeout) {
        return Ok(outcome);
    }

    // clcache 报对象文件缺失：问题在缓存层，不在编译器。换 gcc 是白跑，
    // 关掉缓存用同一个 MSVC 重编一次就能过。
    if !result.ok
        && result.clcache_miss
        && !args.iter().any(|arg| arg.starts_with("--disable-cache"))
    {
        on_line("[重试] Nuitka 的编译缓存（clcache）取不到对象文件，关掉缓存重新编译");
        log::info("clcache 报对象文件缺失，加 --disable-cache=ccache 重试");
        args.push("--disable-cache=ccache".to_string());
        let notice = "这次关掉了 Nuitka 的编译缓存（clcache）：它算得出哈希却写不进对象文件，\
不关就必然在 C 编译阶段报 FATAL。产物不受影响，只是这次没法复用上次编过的 .obj。"
            .to_string();
        on_line(&format!("[缓存] {notice}"));
        if !notices.contains(&notice) {
            notices.push(notice);
        }
        result = execute(
            &python,
            &args,
            tool.as_ref(),
            &mut notices,
            &mut on_line,
            None,
            work_dir.as_deref(),
            deadline,
        )?;
        if let Some(outcome) = stopped(&result, started, &notices, "", timeout) {
            return Ok(outcome);
        }
    }

    // MSVC 认不出来时（新版本 VS 很常见），退到 Nuitka 自带的 winlibs 再试一次。
    // 前提是失败真出在编译器上：脚本自己写错了，换后端也是白跑。
    if !result.ok
        && request.compiler.starts_with("msvc")
        && is_compiler_failure(&result.failure)
        && version.map(toolchain::mingw_ok).unwrap_or(true)
        && let Some(gcc) = toolchain::fallback_gcc()
    {
        on_line("[重试] MSVC 编译失败，改用 winlibs gcc 重新编译");
        log::info(&format!("MSVC 失败，改用 {} 重试", gcc.describe()));
        let mut retry = request.clone();
        retry.compiler = "gcc".to_string();
        args = arguments(&retry);
        on_line(&format!("[命令] {}", command_line(&retry)));
        result = execute(
            &python,
            &args,
            Some(&gcc),
            &mut notices,
            &mut on_line,
            None,
            work_dir.as_deref(),
            deadline,
        )?;
        if let Some(outcome) = stopped(&result, started, &notices, "", timeout) {
            return Ok(outcome);
        }
    }

    // 压缩阶段内存不够导致失败：这不是打包失败，去掉压缩重跑一次就能出 exe。
    // 内存占用量是动态的，预判可能有偏差，所以运行期这次兜底必须留着——用户关掉降级时才不兜。
    if !result.ok
        && request.onefile
        && request.degrade
        && is_compression_oom(&result.failure)
        && !args.iter().any(|arg| arg == "--onefile-no-compression")
    {
        on_line("[重试] 压缩器内存不足，改成不压缩重新打包");
        log::info("压缩阶段内存不足，去掉 --onefile 压缩后重试");
        args.push("--onefile-no-compression".to_string());
        let notice = "这次单文件没有压缩：压缩器申请内存失败（打包时内存不够）。功能不受影响，\
但体积会明显偏大。关掉一些程序再打包就能恢复压缩。"
            .to_string();
        on_line(&format!("[内存] {notice}"));
        if !notices.contains(&notice) {
            notices.push(notice);
        }
        result = execute(
            &python,
            &args,
            tool.as_ref(),
            &mut notices,
            &mut on_line,
            None,
            work_dir.as_deref(),
            deadline,
        )?;
        if let Some(outcome) = stopped(&result, started, &notices, "", timeout) {
            return Ok(outcome);
        }
    }

    // 路径里有中文时，MSVC / Nuitka 常在中途的 .obj、.pdb 上翻车。
    // 开关打开就换到输出盘符下的纯英文工作区重跑一次，产物再放回原来的输出目录。
    let mut escaped_to = String::new();
    if !result.ok
        && request.ascii_retry
        && needs_ascii_escape(script, &out_dir, &std::env::temp_dir())
        && let Some((retried, workspace)) = retry_in_ascii_workspace(
            &python,
            request,
            &out_dir,
            tool.as_ref(),
            &mut notices,
            &mut on_line,
            deadline,
        )?
    {
        result = retried;
        escaped_to = workspace;
        if let Some(outcome) = stopped(&result, started, &notices, &escaped_to, timeout) {
            return Ok(outcome);
        }
    }

    for notice in &notices {
        log::info(&format!("提示：{notice}"));
    }

    let seconds = started.elapsed().as_secs();
    let target = target_of(request, &out_dir)
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let produced = !target.is_empty() && Path::new(&target).exists();
    let mut extreme_gates_ran = false;
    let mut forbidden_summary = String::new();
    if result.ok && produced && let Some(context) = extreme {
        let finished = super::extreme::finish_build(context, Path::new(&target), request, &mut on_line)
            .map_err(BuildError::Environment)?;
        extreme_gates_ran = finished.gates_ran;
        forbidden_summary = finished.summary;
    }

    // 编译通过不等于产物能用：动态导入的库在编译阶段是隐形的，
    // 只有真跑一次才知道。窗口用户可以在设置里关掉，因为 GUI 程序会闪一下。
    if result.ok && produced && request.smoke && !extreme_gates_ran {
        match product_exe(request, Path::new(&target)) {
            Some(exe) => {
                on_line(&format!(
                    "[自检] 试运行 {}，最多 {SMOKE_SECONDS} 秒",
                    exe.display()
                ));
                match smoke_run(&exe)? {
                    Smoke::Started => on_line("[自检] 产物启动正常"),
                    Smoke::Missing(modules) => {
                        let packages: Vec<String> =
                            modules.iter().map(|name| crate::nuitka::deps::pip_name(name)).collect();
                        let python = clean(&request.python).unwrap_or("python");
                        let detail = format!(
                            "打包完成，但产物一启动就失败：缺少 {}。\n\
这类依赖是动态导入的，打包前的静态检查看不到。\n装法：\"{python}\" -m pip install {}",
                            modules.join("、"),
                            packages.join(" ")
                        );
                        log::error(&format!("产物试运行失败：{}", modules.join("、")));
                        return Ok(Outcome {
                            ok: false,
                            target,
                            seconds,
                            detail,
                            kind: OutcomeKind::SmokeMissing,
                            notices,
                            escaped_to,
                            forbidden_summary,
                        });
                    }
                    Smoke::Crashed { code, detail } => {
                        // 编译通过、但一启动就抛异常：最多见的不是代码错，而是数据文件没带上
                        // （脚本里用相对路径读 UI/qss/配置），GUI 关了控制台，用户只看到「双击没反应」。
                        let mut message = format!(
                            "打包完成，但产物一启动就退出了（退出码 {code}）：{detail}\n\
常见原因是数据文件没带上：脚本里用相对路径读的 qss、配置、资源目录，\
要写进「附加数据」的「数据目录 / 数据文件」（例如 UI=UI、config.ini=config.ini），\
打包后才会跟产物放在一起（按双击的方式运行时，当前目录就是产物所在目录）。\n\
完整输出见程序目录的 nuitka-rs.log。"
                        );
                        // 单文件模式最容易踩这个坑：数据确实打进去了，但运行时解压在临时目录，
                        // 脚本按当前目录读还是找不到。得把矛头指向「改用 __file__」或「改打单目录」。
                        if request.onefile && detail.contains("No such file or directory") {
                            message.push_str(
                                "\n注意：这次是单文件模式。数据被打进 exe 后是在临时目录里解压的，\
脚本用相对路径（当前目录）读不到。两个办法：把「输出形式」改成单目录；\
或者把读文件的地方改成用 __file__ 所在目录拼路径，再打单文件。",
                            );
                        }
                        log::error(&format!("产物试运行崩溃：{detail}（退出码 {code}）"));
                        return Ok(Outcome {
                            ok: false,
                            target,
                            seconds,
                            detail: message,
                            kind: OutcomeKind::SmokeCrashed,
                            notices,
                            escaped_to,
                            forbidden_summary,
                        });
                    }
                }
            }
            None => on_line("[自检] 产物里找不到 .exe，跳过试运行"),
        }
    }

    if result.ok && produced {
        log::info(&format!("打包完成：{target}（{seconds} 秒）"));
        Ok(Outcome {
            ok: true,
            target,
            seconds,
            detail: format!("完成，用时 {seconds} 秒"),
            kind: OutcomeKind::Success,
            notices,
            escaped_to,
            forbidden_summary,
        })
    } else {
        // result.ok 但没产物 = 编译成功却找不到 exe；否则就是 Nuitka 编译本身失败
        let kind = if result.ok {
            OutcomeKind::NoProduct
        } else {
            OutcomeKind::CompileFailed
        };
        let detail = if result.ok {
            format!("编译结束但没有找到产物：{target}")
        } else {
            result.failure
        };
        log::error(&format!("打包失败：{detail}"));
        Ok(Outcome {
            ok: false,
            target,
            seconds,
            detail,
            kind,
            notices,
            escaped_to,
            forbidden_summary,
        })
    }
}

/* ---------------- 中文路径：换纯英文工作区重试 ---------------- */

/// 工作区放在输出盘符下的这个文件夹里，名字固定，方便用户找和删。
const ASCII_WORKSPACE_DIR: &str = "NuitkaBuild";
/// 复制工程时的上限：太大就只复制入口脚本，别把几个 G 的素材搬来搬去。
const COPY_MAX_FILES: usize = 20_000;
const COPY_MAX_BYTES: u64 = 1_500_000_000;
const COPY_MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// 这些目录是工程里的垃圾/依赖副本，复制过去只会又慢又占地方。
const COPY_SKIP_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".idea",
    ".vscode",
    "__pycache__",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    ".venv",
    "venv",
    "env",
    "node_modules",
    "site-packages",
    "target",
    "dist",
    "build",
    // 我们自己建的工作区，别在「脚本就在盘符根目录」这种场景下把它自己拷进去
    ASCII_WORKSPACE_DIR,
];

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

fn has_cjk(text: &str) -> bool {
    text.chars().any(is_cjk)
}

/// 三处都看：入口脚本、输出目录、系统临时目录。
/// 临时目录这条最容易被忽略——中文用户名的机器上，Nuitka 的中间产物全落在那里。
fn needs_ascii_escape(script: &Path, out_dir: &Path, temp: &Path) -> bool {
    has_cjk(&script.to_string_lossy())
        || has_cjk(&out_dir.to_string_lossy())
        || has_cjk(&temp.to_string_lossy())
}

fn drive_root(path: &Path) -> Option<String> {
    match path.components().next()? {
        std::path::Component::Prefix(prefix) => {
            Some(format!("{}\\", prefix.as_os_str().to_string_lossy()))
        }
        std::path::Component::RootDir => Some("\\".to_string()),
        _ => None,
    }
}

/// 工作区名只用 ASCII：盘符根目录 + NuitkaBuild + 脚本名（非 ASCII 换成 _）+ 时间戳。
fn ascii_workspace(out_dir: &Path, script: &Path) -> Option<PathBuf> {
    let root = drive_root(out_dir).or_else(|| drive_root(script))?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let stem = script
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_default();
    Some(
        PathBuf::from(root)
            .join(ASCII_WORKSPACE_DIR)
            .join(format!("{}-{stamp}", ascii_slug(&stem))),
    )
}

fn ascii_slug(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if out.len() >= 24 {
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "app".to_string()
    } else {
        trimmed.to_string()
    }
}

#[derive(Default)]
struct CopyBudget {
    files: usize,
    bytes: u64,
}

/// 把入口脚本所在的工程放进工作区。
/// 只复制一个 .py 的话，`import helper` 这种同目录模块进来就找不到；
/// 整目录复制又可能几个 G，所以按文件数/体积封顶，超了就停止继续拷。
fn stage_project(script: &Path, workspace: &Path) -> Result<PathBuf, String> {
    let root = workspace.join("src");
    std::fs::create_dir_all(&root).map_err(|error| format!("建工作区失败：{error}"))?;
    let name = script
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .ok_or_else(|| "入口脚本没有文件名".to_string())?;
    let copied = root.join(&name);
    std::fs::copy(script, &copied).map_err(|error| format!("复制脚本失败：{error}"))?;

    // 脚本就在盘符根目录时，往上一级是整块硬盘：只复制入口脚本，别把 D:\ 搬进工作区
    if let Some(parent) = script.parent().filter(|parent| parent.parent().is_some()) {
        let mut budget = CopyBudget::default();
        if let Err(error) = copy_tree(parent, &root, &mut budget) {
            return Err(format!("复制工程失败：{error}"));
        }
    }
    Ok(copied)
}

fn copy_tree(from: &Path, to: &Path, budget: &mut CopyBudget) -> std::io::Result<()> {
    for entry in std::fs::read_dir(from)? {
        if budget.files >= COPY_MAX_FILES || budget.bytes >= COPY_MAX_BYTES {
            return Ok(());
        }
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if COPY_SKIP_DIRS.iter().any(|skip| skip.eq_ignore_ascii_case(&name)) {
                continue;
            }
            let next = to.join(&name);
            std::fs::create_dir_all(&next)?;
            copy_tree(&path, &next, budget)?;
        } else if path.is_file() {
            let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            if size > COPY_MAX_FILE_BYTES {
                continue;
            }
            budget.files += 1;
            budget.bytes = budget.bytes.saturating_add(size);
            std::fs::copy(&path, to.join(&name))?;
        }
    }
    Ok(())
}

fn move_entry(from: &Path, to: &Path) -> Result<(), String> {
    if !from.exists() {
        return Err(format!("产物不存在：{}", from.display()));
    }
    if to.exists() {
        if to.is_dir() {
            std::fs::remove_dir_all(to).map_err(|error| format!("清掉旧产物失败：{error}"))?;
        } else {
            std::fs::remove_file(to).map_err(|error| format!("清掉旧产物失败：{error}"))?;
        }
    }
    std::fs::rename(from, to).map_err(|error| format!("移动产物失败：{error}"))
}

/// 在工作区里把工程重跑一遍。成功时把产物挪回用户原来的输出目录。
fn retry_in_ascii_workspace(
    python: &Path,
    request: &Request,
    out_dir: &Path,
    tool: Option<&toolchain::Toolchain>,
    notices: &mut Vec<String>,
    on_line: &mut dyn FnMut(&str),
    deadline: Option<Instant>,
) -> Result<Option<(RunResult, String)>, BuildError> {
    let script = Path::new(request.script.trim());
    let Some(workspace) = ascii_workspace(out_dir, script) else {
        on_line("[重试] 找不到输出目录所在的盘符，建不了纯英文工作区");
        return Ok(None);
    };
    let out = workspace.join("out");
    let tmp = workspace.join("tmp");
    if let Err(error) = std::fs::create_dir_all(&out).and_then(|_| std::fs::create_dir_all(&tmp)) {
        on_line(&format!("[重试] 工作区建不起来：{error}"));
        return Ok(None);
    }
    let copied = match stage_project(script, &workspace) {
        Ok(path) => path,
        Err(error) => {
            on_line(&format!("[重试] {error}"));
            return Ok(None);
        }
    };

    let mut retry = request.clone();
    retry.script = copied.display().to_string();
    retry.out_dir = out.display().to_string();
    if clean(&request.name).is_none() {
        retry.name = script
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_default();
    }
    on_line(&format!(
        "[重试] 路径里有中文，换到纯英文工作区重新打包：{}",
        workspace.display()
    ));
    on_line(&format!("[命令] {}", command_line(&retry)));
    log::info(&format!("路径含中文，改用工作区 {} 重试", workspace.display()));

    let retry_args = arguments(&retry);
    let work_dir = request_dir(&retry);
    let mut result = execute(
        python,
        &retry_args,
        tool,
        notices,
        on_line,
        Some(&tmp),
        work_dir.as_deref(),
        deadline,
    )?;
    if result.ok
        && let (Some(produced), Some(final_path)) =
            (target_of(&retry, &out), target_of(&retry, out_dir))
    {
        match move_entry(&produced, &final_path) {
            Ok(()) => on_line(&format!("[重试] 产物已放回 {}", final_path.display())),
            Err(error) => {
                let detail = format!("{error}。产物在工作区里：{}", produced.display());
                on_line(&format!("[重试] {detail}"));
                result.ok = false;
                result.failure = detail;
            }
        }
    }

    // 产物已经挪走，剩下的只是编译中间件：收工就把工作区删掉，别让它在盘里越攒越多。
    // 删不掉通常是有文件被占用（刚被取消的任务、杀软还在扫），这时把路径还给用户。
    let cleaned = match cleanup_workspace(&workspace) {
        Ok(()) => {
            on_line(&format!("[清理] 已删除纯英文工作区 {}", workspace.display()));
            true
        }
        Err(error) => {
            on_line(&format!("[清理] 工作区没删干净：{error}"));
            false
        }
    };

    let note = match (result.ok, cleaned) {
        (true, true) => "这次的文件路径含中文，已经在纯英文工作区里编译；产物已放回原输出目录，工作区已自动清理。".to_string(),
        (true, false) => format!(
            "这次的文件路径含中文，已经在纯英文工作区里编译；产物已放回原输出目录，\
但工作区没删干净：{}（有文件被占用，可以稍后手动删除）。",
            workspace.display()
        ),
        (false, true) => "这次的文件路径含中文，已经在纯英文工作区里编译，重试仍然失败；\
工作区已自动清理，完整日志在程序目录的 nuitka-rs.log。"
            .to_string(),
        (false, false) => format!(
            "这次的文件路径含中文，已经在纯英文工作区里编译，重试仍然失败；\
工作区留在 {}，确认没有进程占用后可手动删除。",
            workspace.display()
        ),
    };
    if !notices.iter().any(|item| item == &note) {
        notices.push(note);
    }
    Ok(Some((result, workspace.display().to_string())))
}

/// 删掉工作区；`NuitkaBuild` 父目录空着也一起收掉。
fn cleanup_workspace(workspace: &Path) -> Result<(), String> {
    if !workspace.exists() {
        return Ok(());
    }
    std::fs::remove_dir_all(workspace).map_err(|error| error.to_string())?;
    if let Some(parent) = workspace.parent() {
        // 非空说明还有别的任务在工作，删不掉就留着
        let _ = std::fs::remove_dir(parent);
    }
    Ok(())
}

/// 起一个 Nuitka 进程，把输出逐行吐出去。
#[allow(clippy::too_many_arguments)]
fn execute(
    python: &Path,
    args: &[String],
    tool: Option<&toolchain::Toolchain>,
    notices: &mut Vec<String>,
    on_line: &mut dyn FnMut(&str),
    temp_dir: Option<&Path>,
    working_dir: Option<&Path>,
    deadline: Option<Instant>,
) -> Result<RunResult, BuildError> {
    // 上一次重试已经用光预算：别再起进程，直接把「超时」还回去。
    if let Some(deadline) = deadline
        && Instant::now() >= deadline
    {
        return Ok(RunResult {
            ok: false,
            failure: String::new(),
            cancelled: false,
            timed_out: true,
            clcache_miss: false,
        });
    }

    let mut command = crate::util::command(python);
    if let Some(dir) = working_dir {
        command.current_dir(dir);
    }
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // 输出统一成 UTF-8：否则中文路径会以 GBK 吐出来，界面变乱码
        .env("PYTHONIOENCODING", "utf-8");
    if let Some(temp) = temp_dir {
        // 中文用户名下 %TEMP% 本身就带中文，Nuitka 的中间产物全落在那儿。
        // 走纯英文工作区时，临时目录也跟着搬进去，否则只换源码目录还是白搭。
        command.env("TMP", temp).env("TEMP", temp);
    }
    if let Some(tool) = tool {
        tool.apply(&mut command);
    }

    let task_id = next_task_id();
    let mut child = command
        .spawn()
        .map_err(|error| BuildError::Environment(format!("无法启动 Nuitka：{error}")))?;
    register_task(task_id, child.id());
    // 本进程被硬杀（agent 取消、任务管理器）时靠 Job 兜底，别把编译留在后台空转
    let _job = crate::util::adopt_tree(&child);
    spawn_watchdog(task_id, child.id(), deadline);

    let (sender, receiver) = channel::<String>();
    let mut readers = Vec::new();
    if let Some(stream) = child.stdout.take() {
        readers.push(pump(stream, sender.clone()));
    }
    if let Some(stream) = child.stderr.take() {
        readers.push(pump(stream, sender.clone()));
    }
    drop(sender);

    let mut last_problem: Option<String> = None;
    // 兜底用：万一整段输出里没有一行像样的错误，至少把最后一句有用的话带进弹窗，
    // 总比只给用户一个「退出码 1」强
    let mut last_line: Option<String> = None;
    let mut clcache_miss = false;
    // 这句 scons 警告每次都会刷，只翻一次，别把日志刷满
    let mut msvc_warned = false;
    for line in receiver {
        if let Some(notice) = notice_for(&line)
            && !notices.iter().any(|item| item == notice)
        {
            notices.push(notice.to_string());
        }
        if is_clcache_miss(&line) {
            clcache_miss = true;
        }
        if is_problem_line(&line) {
            last_problem = Some(line.clone());
        }
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with("Nuitka-Reports") {
            last_line = Some(trimmed.to_string());
        }
        on_line(&line);
        // scons 的版本表只认到 14.4x，看到 14.50 就说"找不到 MSVC"，可实际编译用的
        // 还是系统里的 cl.exe（vcvars 已经注入了）。这句放着不管会让人以为环境坏了。
        if !msvc_warned && line.contains("No versions of the MSVC compiler were found") {
            msvc_warned = true;
            on_line(
                "[提示] 上面这句可以忽略：Nuitka 的 scons 版本表不认识这套 MSVC 的版本号，\
但它仍然调用系统里的 cl.exe，编译照常进行",
            );
        }
    }
    for reader in readers {
        let _ = reader.join();
    }

    let status = child
        .wait()
        .map_err(|error| BuildError::Environment(error.to_string()))?;
    let cancelled = was_cancelled(task_id);
    // 看门狗可能刚好在我们收尾时开枪：进程要是正常退出，就当没超时，
    // 否则一次成功但末尾超时的打包会被误报成 22。
    let timed_out = was_timed_out(task_id) && !status.success();
    clear_cancelled(task_id);
    clear_timed_out(task_id);
    clear_task(task_id);

    if status.success() {
        Ok(RunResult {
            ok: true,
            failure: String::new(),
            cancelled,
            timed_out,
            clcache_miss,
        })
    } else {
        let code = status
            .code()
            .map(|code| code.to_string())
            .unwrap_or_else(|| "未知".to_string());
        let detail = match last_problem.or(last_line) {
            Some(line) => format!("Nuitka 退出码 {code}：{}", line.trim()),
            None => format!("Nuitka 退出码 {code}"),
        };
        Ok(RunResult {
            ok: false,
            failure: detail,
            cancelled,
            timed_out,
            clcache_miss,
        })
    }
}

/// 超时看门狗：到点把整棵进程树杀掉并记账。
///
/// 轮询而不是一次睡到 deadline：任务先结束（或者被取消）时线程要马上退出，
/// 否则每打一次包就漏一个白白睡着的线程。
fn spawn_watchdog(task_id: u64, pid: u32, deadline: Option<Instant>) {
    let Some(deadline) = deadline else {
        return;
    };
    std::thread::spawn(move || {
        while task_alive(task_id) {
            let now = Instant::now();
            if now >= deadline {
                mark_timed_out(task_id);
                log::info(&format!("打包超过时限，结束进程树 pid {pid}"));
                crate::util::kill_tree(pid);
                return;
            }
            std::thread::sleep((deadline - now).min(Duration::from_millis(250)));
        }
    });
}

/// 按字节读行再宽松解码：遇到非 UTF-8 的行不能让整条管道断掉。
fn pump<R: Read + Send + 'static>(stream: R, sender: Sender<String>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buffer: Vec<u8> = Vec::new();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) => break,
                Ok(_) => {
                    let line = decode_line(&buffer);
                    if sender.send(line).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    })
}

fn decode_line(bytes: &[u8]) -> String {
    let mut slice = bytes;
    while let Some(last) = slice.last() {
        if *last == b'\n' || *last == b'\r' {
            slice = &slice[..slice.len() - 1];
        } else {
            break;
        }
    }
    String::from_utf8_lossy(slice).to_string()
}

/// 取消正在跑的打包（连子进程一起杀）。
pub(crate) fn cancel() -> Result<(), String> {
    let task = take_task().ok_or_else(|| "当前没有正在进行的打包".to_string())?;
    mark_cancelled(task.id);
    // 只杀直接子进程会把 scons、cl.exe 留在后台继续编译，必须整棵树
    crate::util::kill_tree(task.pid);
    log::info(&format!("取消打包，任务 {}，pid {}", task.id, task.pid));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Request {
        Request {
            python: r"C:\py\python.exe".to_string(),
            script: r"D:\work\main.py".to_string(),
            out_dir: r"D:\out dir".to_string(),
            name: "demo".to_string(),
            icon: String::new(),
            onefile: true,
            console: false,
            show_progress: true,
            download: true,
            smoke: false,
            degrade: true,
            ascii_retry: false,
            compiler: "msvc:14.50".to_string(),
            extra: "--follow-imports".to_string(),
            plugins: Vec::new(),
            include_packages: Vec::new(),
            include_modules: Vec::new(),
            include_data_dirs: Vec::new(),
            include_data_files: Vec::new(),
            uac_admin: false,
            uac_uiaccess: false,
            company_name: String::new(),
            product_name: String::new(),
            file_version: String::new(),
            product_version: String::new(),
            copyright: String::new(),
            jobs: 0,
            no_compression: false,
            lto: String::new(),
            goal: String::new(),
            nofollow_imports: Vec::new(),
            forbidden_python_flags: Vec::new(),
            forbidden_noinclude: Vec::new(),
        }
    }

    /// 取消和超时都算「被打断」，但退出码必须分开：CI 要能区分「人不要了」和「太慢」。
    #[test]
    fn cancel_and_timeout_map_to_distinct_outcomes() {
        let started = Instant::now();
        let cancelled = RunResult {
            ok: false,
            failure: String::new(),
            cancelled: true,
            timed_out: false,
            clcache_miss: false,
        };
        let outcome =
            stopped(&cancelled, started, &[], "", Some(Duration::from_secs(30))).expect("取消");
        assert_eq!(outcome.kind, OutcomeKind::Cancelled);
        assert_eq!(outcome.detail, "已取消");

        let timed_out = RunResult {
            ok: false,
            failure: String::new(),
            cancelled: false,
            timed_out: true,
            clcache_miss: false,
        };
        let outcome =
            stopped(&timed_out, started, &[], "", Some(Duration::from_secs(30))).expect("超时");
        assert_eq!(outcome.kind, OutcomeKind::Timeout);
        assert!(outcome.detail.contains("30"), "{}", outcome.detail);

        let fine = RunResult {
            ok: true,
            failure: String::new(),
            cancelled: false,
            timed_out: false,
            clcache_miss: false,
        };
        assert!(stopped(&fine, started, &[], "", None).is_none());
    }

    /// P0-1 回归：取消后立刻开新任务，旧任务收尾不能抹掉新任务的 pid。
    #[test]
    fn stale_task_cannot_clear_the_new_one() {
        let first = next_task_id();
        register_task(first, 111);
        assert_eq!(take_task(), Some(Task { id: first, pid: 111 })); // cancel 取走旧任务

        let second = next_task_id();
        register_task(second, 222);

        clear_task(first); // 旧任务这时才收尾
        assert_eq!(
            take_task(),
            Some(Task {
                id: second,
                pid: 222
            }),
            "旧任务把新任务的槽清掉了，取消按钮会失效"
        );

        // 正常收尾：自己清自己的
        register_task(second, 222);
        clear_task(second);
        assert!(!running());
    }

    /// P0-2 回归：换后端重试必须由「编译器相关」的失败触发。
    #[test]
    fn only_compiler_failures_trigger_the_gcc_retry() {
        // 真的出在 cl.exe 上：值得换 gcc 再编一遍
        assert!(is_compiler_failure(
            "Nuitka 退出码 2：FATAL: Visual C++ compiler 'cl.exe' was not found on this system"
        ));
        assert!(is_compiler_failure("Nuitka 退出码 1：vcvarsall.bat 返回 1"));
        assert!(is_compiler_failure("MSVC 工具集 14.50 未安装"));

        // 用户自己的脚本写错了：换 gcc 也一样失败，不该重试
        assert!(!is_compiler_failure(
            "Nuitka 退出码 1：FATAL: Error, syntax error in module 'main'"
        ));
        assert!(!is_compiler_failure(
            "Nuitka 退出码 1：FATAL: Error, cannot find 'requests' module"
        ));
        assert!(!is_compiler_failure("Nuitka 退出码 1：文件不存在：D:\\work\\main.py"));
        assert!(!is_compiler_failure(""));
    }

    /// P1-1 回归：带空格的路径不能被空格切断。
    #[test]
    fn extra_args_keep_quoted_paths_whole() {
        let mut request = sample();
        request.extra = "--include-data-dir=\"D:\\我的 数据=data\" --follow-imports".to_string();
        let args = arguments(&request);
        assert!(
            args.contains(&"--include-data-dir=D:\\我的 数据=data".to_string()),
            "引号内的空格被切开了：{args:?}"
        );
        assert!(args.contains(&"--follow-imports".to_string()));
        assert_eq!(
            args.iter().filter(|arg| arg.contains("数据")).count(),
            1,
            "带空格的那条路径被拆成两段"
        );
    }

    #[test]
    fn extra_args_split_on_plain_whitespace() {
        assert_eq!(
            extra_tokens("  --a   --b=c \t"),
            vec!["--a".to_string(), "--b=c".to_string()]
        );
        assert!(extra_tokens("   ").is_empty());
        assert!(extra_tokens("").is_empty());
    }

    /// 报错行不能只看大写关键字：zstd 崩在 Python 异常里时没有 FATAL/ERROR。
    #[test]
    fn problem_lines_include_python_exceptions() {
        assert!(is_problem_line(
            "zstandard.backend_c.ZstdError: zstd compress error: Allocation error : not enough memory"
        ));
        assert!(is_problem_line("FATAL: Error, no 'cl.exe' found"));
        assert!(is_problem_line("Traceback (most recent call last):"));
        assert!(!is_problem_line("scons: warning: MSVC version '14.50' was not found."));
        assert!(!is_problem_line("Nuitka-Scons: Compiled 15 C files using clcache"));
    }

    #[test]
    fn zstd_allocation_failure_is_recognised() {
        assert!(is_compression_oom(
            "Nuitka 退出码 1：zstandard.backend_c.ZstdError: zstd compress error: Allocation error : not enough memory"
        ));
        assert!(is_compression_oom("ZstdError: out of memory"));
        assert!(!is_compression_oom("Nuitka 退出码 1：FATAL: Error, syntax error in module 'main'"));
        assert!(!is_compression_oom("Nuitka 退出码 1：zstd 版本过旧"));
    }

    /// 回归：clcache 取不到对象文件必须认得出来，别的「文件找不到」不许误判。
    #[test]
    fn clcache_object_miss_is_recognised() {
        assert!(is_clcache_miss(
            r"scons: *** [__loader.obj] C:\Users\x\AppData\Local\Nuitka\Nuitka\Cache\clcache\objects\609\6094b2bb2f7c3610b738bf5b882f0e3f\object: No such file or directory"
        ));
        // 缺头文件、缺脚本这类真·路径错误不能触发「关缓存重试」
        assert!(!is_clcache_miss(
            "scons: *** [main.obj] missing.h: No such file or directory"
        ));
        // 只说缓存、没说缺文件的，也别动
        assert!(!is_clcache_miss("Nuitka-Scons: Backend C compiler: cl (cl 14.50)."));
    }

    /// 回归：编译自检必须用打包那套参数装配，缺了 `--assume-yes-for-downloads`
    /// 就会重演「自检通过、真打包 FATAL」。
    #[test]
    fn selfcheck_request_uses_the_same_arguments_as_a_real_build() {
        let request = Request::selfcheck(
            Path::new(r"D:\Python3.12\python.exe"),
            Path::new(r"C:\work\hello.py"),
            Path::new(r"C:\work"),
            "msvc:14.50".to_string(),
        );
        let args = arguments_for(&request, Some(8000));
        assert!(args.contains(&"--onefile".to_string()));
        assert!(args.contains(&"--assume-yes-for-downloads".to_string()));
        assert!(args.contains(&"--msvc=14.50".to_string()));
        assert!(args.contains(&"--output-filename=selfcheck".to_string()));
        // 入口脚本必须留在最后一个参数位，否则 Nuitka 会把后面的开关当脚本
        assert_eq!(args.last().map(String::as_str), Some(r"C:\work\hello.py"));
    }

    /// 内存紧张时应该一开始就不压缩，内存宽裕时才按核数压线程。
    #[test]
    fn low_memory_disables_onefile_compression() {
        let tight = arguments_for(&sample(), Some(900));
        assert!(tight.contains(&"--onefile-no-compression".to_string()));
        assert!(!tight.iter().any(|arg| arg.starts_with("--jobs=")));

        let plenty = arguments_for(&sample(), Some(8000));
        assert!(!plenty.contains(&"--onefile-no-compression".to_string()));

        // 读不到内存数据时不能擅自替用户决定不压
        let unknown = arguments_for(&sample(), None);
        assert!(!unknown.contains(&"--onefile-no-compression".to_string()));
    }

    /// 关掉自动降级：内存再紧也不许背着他改参数，让 Nuitka 按原样跑。
    #[test]
    fn degrade_off_leaves_arguments_alone() {
        let mut request = sample();
        request.degrade = false;
        let tight = arguments_for(&request, Some(400));
        assert!(!tight.contains(&"--onefile-no-compression".to_string()));
        assert!(!tight.iter().any(|arg| arg.starts_with("--jobs=")));
        // 该有的参数一个不少，只是不加料
        assert!(tight.contains(&"--onefile".to_string()));
        assert!(tight.contains(&"--msvc=14.50".to_string()));
    }

    /// 试运行产物时要从输出里认出缺的是哪个模块。
    #[test]
    fn missing_modules_are_extracted_from_product_output() {
        let text = "Traceback (most recent call last):\n\
  File \"main.py\", line 3, in <module>\n\
ModuleNotFoundError: No module named 'yaml'\n\
ModuleNotFoundError: No module named 'yaml.safe_load'\n";
        assert_eq!(missing_modules(text), vec!["yaml".to_string()]);
        assert!(missing_modules("启动主程序失败：No module named 'requests'").contains(&"requests".to_string()));
        assert!(missing_modules("一切正常，服务已启动").is_empty());
    }

    /// 不是缺包、但一启动就抛异常，也要能说清原因；不然 GUI 关了控制台只剩「双击没反应」。
    #[test]
    fn crash_output_is_turned_into_a_readable_reason() {
        let text = "Traceback (most recent call last):\n\
  File \"StartInGUI.py\", line 49, in <module>\n\
    with open(\"UI/Style1.qss\", \"r\", encoding=\"utf-8\") as f:\n\
FileNotFoundError: [Errno 2] No such file or directory: 'UI/Style1.qss'\n";
        assert_eq!(
            crash_detail(text).as_deref(),
            Some("FileNotFoundError: [Errno 2] No such file or directory: 'UI/Style1.qss'")
        );
        // 没有 traceback 的普通输出不算崩溃
        assert_eq!(crash_detail("服务已启动，等待连接"), None);
        // 缺包已经由 missing_modules 认领，这里不再重复判定也没关系，但不能误判成正常
        assert!(missing_modules(text).is_empty());
    }

    #[test]
    fn msvc_is_requested_with_exact_version() {
        let args = arguments(&sample());
        assert!(args.contains(&"--msvc=14.50".to_string()));
        assert!(!args.contains(&"--mingw64".to_string()));
    }

    #[test]
    fn bare_msvc_falls_back_to_latest() {
        let mut request = sample();
        request.compiler = "msvc".to_string();
        let args = arguments(&request);
        assert!(args.contains(&"--msvc=latest".to_string()));
    }

    #[test]
    fn gcc_backend_is_requested_explicitly() {
        let mut request = sample();
        request.compiler = "gcc".to_string();
        let args = arguments(&request);
        assert!(args.contains(&"--mingw64".to_string()));
        assert!(!args.iter().any(|item| item.starts_with("--msvc=")));
    }

    #[test]
    fn unknown_compiler_adds_no_flag() {
        let mut request = sample();
        request.compiler = String::new();
        let args = arguments(&request);
        assert!(!args.iter().any(|item| item.starts_with("--msvc=")));
        assert!(!args.contains(&"--mingw64".to_string()));
    }

    #[test]
    fn builds_expected_arguments() {
        let args = arguments(&sample());
        assert_eq!(args[0], "-m");
        assert_eq!(args[1], "nuitka");
        assert!(args.contains(&"--onefile".to_string()));
        assert!(args.contains(&"--windows-console-mode=disable".to_string()));
        assert!(args.contains(&"--show-progress".to_string()));
        assert!(args.contains(&"--assume-yes-for-downloads".to_string()));
        assert!(args.contains(&"--output-dir=D:\\out dir".to_string()));
        assert!(args.contains(&"--output-filename=demo".to_string()));
        assert!(args.contains(&"--follow-imports".to_string()));
        assert_eq!(args.last().unwrap(), r"D:\work\main.py");
    }

    #[test]
    fn writes_the_same_request_in_nuitka_plus_syntax() {
        let args = plus_arguments(&sample());
        assert_eq!(
            args,
            vec![
                "--build",
                r"D:\work\main.py",
                "--out",
                r"D:\out dir",
                "--name",
                "demo",
                "--onefile",
                "--windowed",
                "--python",
                r"C:\py\python.exe",
                "--compiler",
                "msvc:14.50",
                "--progress",
                "--download",
                "--no-smoke",
                "--degrade",
                "--no-ascii-retry",
                "--extra",
                "--follow-imports",
            ]
        );

        let line = plus_command_line(&sample(), r"D:\Nuitka++\nuitka-rs.exe");
        assert!(line.starts_with(r"D:\Nuitka++\nuitka-rs.exe --build D:\work\main.py"));
        assert!(line.contains(r#"--out "D:\out dir" --name demo --onefile --windowed"#));
        assert!(line.contains("--extra --follow-imports"));
    }

    #[test]
    fn plus_syntax_carries_all_build_fields_and_behavior_switches() {
        let mut request = sample();
        request.onefile = false;
        request.console = true;
        request.show_progress = false;
        request.download = false;
        request.smoke = true;
        request.degrade = false;
        request.ascii_retry = true;
        request.icon = r"D:\icons\my app.ico".to_string();
        request.plugins = vec!["pyside6".into(), "tk-inter".into()];
        request.include_packages = vec!["mypkg".into()];
        request.include_modules = vec!["mypkg.extra".into()];
        request.include_data_dirs = vec!["assets=assets".into()];
        request.include_data_files = vec!["a.txt=docs/a.txt".into()];
        request.uac_admin = true;
        request.uac_uiaccess = true;
        request.company_name = "示例公司".into();
        request.product_name = "示例产品".into();
        request.file_version = "1.2.3.4".into();
        request.product_version = "1.2.3.4".into();
        request.copyright = "© 2026".into();
        request.jobs = 8;
        request.no_compression = true;
        request.lto = "no".into();
        let args = plus_arguments(&request);
        for expected in [
            "--standalone",
            "--console",
            "--no-progress",
            "--no-download",
            "--smoke",
            "--no-degrade",
            "--ascii-retry",
            "--icon",
            "--plugin",
            "--include-package",
            "--include-module",
            "--include-data-dir",
            "--include-data-file",
            "--uac-admin",
            "--uac-uiaccess",
            "--company",
            "--product",
            "--file-version",
            "--product-version",
            "--copyright",
            "--jobs",
            "--no-compression",
            "--no-lto",
        ] {
            assert!(args.iter().any(|item| item == expected), "缺少 {expected}: {args:?}");
        }
        assert!(args.windows(2).any(|pair| pair == ["--include-data-file", "a.txt=docs/a.txt"]));
        assert!(args.windows(2).any(|pair| pair == ["--jobs", "8"]));
        assert!(!args.iter().any(|item| item == "--standalone=false"));
    }

    #[test]
    fn plus_syntax_quotes_spaces_embedded_quotes_and_trailing_backslashes() {
        let mut request = sample();
        request.extra = r#"--include-data-dir="D:\my assets=assets""#.to_string();
        let line = plus_command_line(&request, r"C:\Program Files\Nuitka++\nuitka-rs.exe");
        assert!(line.starts_with(r#""C:\Program Files\Nuitka++\nuitka-rs.exe" --build"#));
        assert!(line.contains(r#"--extra "--include-data-dir=\"D:\my assets=assets\"""#), "{line}");

        assert_eq!(
            quote_plus_argument(r#"C:\dir with space\"#),
            r#""C:\dir with space\\""#
        );
        // 不带空格或 cmd 特殊字符的参数保持干净，不额外包一层引号。
        assert_eq!(quote_plus_argument("--onefile"), "--onefile");
    }

    #[test]
    fn standalone_name_also_names_the_dist_folder() {
        let mut request = sample();
        request.onefile = false;
        let args = arguments(&request);
        assert!(args.contains(&"--standalone".to_string()));
        assert!(args.contains(&"--output-filename=demo".to_string()));
        assert!(args.contains(&"--output-folder-name=demo".to_string()));
    }

    #[test]
    fn empty_out_dir_falls_back_to_script_parent() {
        let mut request = sample();
        request.out_dir = String::new();
        let args = arguments(&request);
        assert!(
            args.contains(&"--output-dir=D:\\work".to_string()),
            "{args:?}"
        );
    }

    #[test]
    fn bare_script_without_out_dir_adds_no_flag() {
        let mut request = sample();
        request.script = "app.py".to_string();
        request.out_dir = String::new();
        let args = arguments(&request);
        assert!(!args.iter().any(|item| item.starts_with("--output-dir")));
    }

    #[test]
    fn advanced_options_map_to_nuitka_flags() {
        let mut request = sample();
        request.plugins = vec!["pyside6".into(), "tk-inter".into()];
        request.include_packages = vec!["mypkg".into()];
        request.include_modules = vec!["mypkg.extra".into()];
        request.include_data_dirs = vec!["assets=assets".into()];
        request.include_data_files = vec!["README.md=docs/README.md".into()];
        request.uac_admin = true;
        request.uac_uiaccess = true;
        request.company_name = "示例公司".into();
        request.product_name = "示例产品".into();
        request.file_version = "1.2.3.4".into();
        request.product_version = "1.2.3.4".into();
        request.copyright = "© 2026".into();
        request.jobs = 8;
        request.no_compression = true;
        request.lto = "yes".into();
        let args = arguments(&request);
        for expected in [
            "--enable-plugin=pyside6",
            "--enable-plugin=tk-inter",
            "--include-package=mypkg",
            "--include-module=mypkg.extra",
            "--include-data-dir=D:\\work\\assets=assets",
            "--include-data-files=D:\\work\\README.md=docs/README.md",
            "--windows-uac-admin",
            "--windows-uac-uiaccess",
            "--company-name=示例公司",
            "--product-name=示例产品",
            "--file-version=1.2.3.4",
            "--product-version=1.2.3.4",
            "--copyright=© 2026",
            "--jobs=8",
            "--onefile-no-compression",
            "--lto=yes",
        ] {
            assert!(
                args.contains(&expected.to_string()),
                "缺少 {expected}：{args:?}"
            );
        }
        // 显式 jobs 之后不该再追加自动并行数
        assert!(!args.contains(&"--jobs=4".to_string()));
    }

    #[test]
    fn blank_advanced_options_add_nothing() {
        let mut request = sample();
        request.plugins = vec!["  ".into()];
        request.company_name = " ".into();
        request.lto = "auto".into();
        request.jobs = 0;
        let args = arguments(&request);
        assert!(!args.iter().any(|item| item.starts_with("--enable-plugin=")));
        assert!(!args.iter().any(|item| item.starts_with("--company-name=")));
        assert!(!args.contains(&"--lto=yes".to_string()));
    }

    /// 数据路径按脚本目录解析：用户写 `UI=UI` 时不能把相对路径原样丢给 Nuitka。
    #[test]
    fn data_paths_resolve_against_the_script_folder() {
        let base = Path::new(r"D:\proj\GraphVein");
        assert_eq!(
            resolve_data("UI=UI", Some(base)),
            r"D:\proj\GraphVein\UI=UI"
        );
        assert_eq!(
            resolve_data("config.ini=config.ini", Some(base)),
            r"D:\proj\GraphVein\config.ini=config.ini"
        );
        // 已经是绝对路径就别动
        assert_eq!(resolve_data(r"E:\assets\UI=UI", Some(base)), r"E:\assets\UI=UI");
        // 只写名字等于同名映射，用户不用记「源=目标」
        assert_eq!(resolve_data("UI", Some(base)), r"D:\proj\GraphVein\UI=UI");
        assert_eq!(resolve_data("assets/img", Some(base)), r"D:\proj\GraphVein\assets/img=img");
        assert_eq!(resolve_data("UI=UI", None), "UI=UI");
    }

    #[test]
    fn data_arguments_are_absolute_against_the_script() {
        let mut request = sample();
        request.script = r"D:\proj\GraphVein\StartInGUI.py".to_string();
        request.include_data_dirs = vec!["UI=UI".into()];
        request.include_data_files = vec!["config.ini=config.ini".into()];
        let args = arguments(&request);
        assert!(
            args.contains(&r"--include-data-dir=D:\proj\GraphVein\UI=UI".to_string()),
            "{args:?}"
        );
        assert!(
            args.contains(&r"--include-data-files=D:\proj\GraphVein\config.ini=config.ini".to_string()),
            "{args:?}"
        );
    }

    #[test]
    fn nuitka_runs_in_the_script_folder() {
        let mut request = sample();
        request.script = r"D:\proj\GraphVein\StartInGUI.py".to_string();
        assert_eq!(
            request_dir(&request),
            Some(PathBuf::from(r"D:\proj\GraphVein"))
        );
        // 相对脚本路径按当前目录补全
        request.script = "sub/main.py".to_string();
        let dir = request_dir(&request).expect("应该能算出目录");
        assert!(dir.is_absolute(), "{dir:?}");
        assert!(dir.ends_with("sub"), "{dir:?}");
        // 脚本就在当前目录：没有可切换的目录
        request.script = "main.py".to_string();
        assert_eq!(request_dir(&request), None);
    }

    #[test]
    fn standalone_uses_standalone_flag() {
        let mut request = sample();
        request.onefile = false;
        let args = arguments(&request);
        assert!(args.contains(&"--standalone".to_string()));
        assert!(!args.contains(&"--onefile".to_string()));
    }

    #[test]
    fn console_flag_follows_request() {
        let mut request = sample();
        request.console = true;
        assert!(arguments(&request).contains(&"--windows-console-mode=force".to_string()));
    }

    #[test]
    fn command_line_quotes_paths_with_spaces() {
        let line = command_line(&sample());
        assert!(line.contains("\"D:\\out dir\"") || line.contains("--output-dir=\"D:\\out dir\""));
        assert!(line.contains("--windows-console-mode=disable"));
    }

    #[test]
    fn target_follows_output_mode() {
        let out = Path::new(r"D:\out");
        assert_eq!(
            target_of(&sample(), out).unwrap(),
            PathBuf::from(r"D:\out\demo.exe")
        );
        let mut request = sample();
        request.onefile = false;
        assert_eq!(
            target_of(&request, out).unwrap(),
            PathBuf::from(r"D:\out\demo.dist")
        );
    }

    #[test]
    fn target_falls_back_to_script_stem() {
        let mut request = sample();
        request.name = String::new();
        assert_eq!(
            target_of(&request, Path::new(r"D:\out")).unwrap(),
            PathBuf::from(r"D:\out\main.exe")
        );
    }

    #[test]
    fn missing_script_is_rejected() {
        let mut request = sample();
        request.script = r"D:\definitely\missing.py".to_string();
        let result = run(&request, |_| {});
        assert!(result.is_err());
    }

    #[test]
    fn decode_line_keeps_going_on_non_utf8() {
        // GBK 编码的「玩」
        let bytes: Vec<u8> = vec![0xCD, 0xE6, b'.', b'p', b'y', b'\n'];
        let line = decode_line(&bytes);
        assert!(line.ends_with(".py"));
        assert!(!line.contains('\n'));
    }

    #[test]
    fn decode_line_trims_crlf() {
        assert_eq!(decode_line(b"hello\r\n"), "hello");
        assert_eq!(decode_line(b"hello"), "hello");
    }

    #[test]
    fn decode_line_handles_utf8() {
        assert_eq!(decode_line("玩.py".as_bytes()), "玩.py");
    }

    #[test]
    fn tracker_maps_modules_to_percent() {
        let mut tracker = Tracker::default();
        // 100 个模块：剩 99 个 → 完成 1 个
        let first = tracker
            .feed("Nuitka-Progress: Optimizing module '__main__', 99 more modules to go after that.")
            .expect("progress");
        assert_eq!(first.percent, 9);
        let last = tracker
            .feed("Nuitka-Progress: Optimizing module 'x', 2 more modules to go after that.")
            .expect("progress");
        assert_eq!(last.percent, 57);
    }

    #[test]
    fn tracker_recognizes_milestones() {
        let mut tracker = Tracker::default();
        assert_eq!(
            tracker.feed("Nuitka: Starting Python compilation with:").unwrap().percent,
            4
        );
        assert_eq!(
            tracker
                .feed("Nuitka: Completed Python level compilation and optimization.")
                .unwrap()
                .percent,
            62
        );
        assert_eq!(
            tracker.feed("Nuitka: Running C compilation via Scons.").unwrap().percent,
            76
        );
        assert!(tracker.feed("something unrelated").is_none());
    }

    #[test]
    fn tracker_progress_never_regresses_below_milestones() {
        let mut tracker = Tracker::default();
        let a = tracker
            .feed("Nuitka-Progress: Optimizing module 'a', 10 more modules to go after that.")
            .unwrap();
        let b = tracker.feed("Nuitka: Generating source code for C backend compiler.").unwrap();
        assert!(b.percent > a.percent);
    }

    #[test]
    fn second_pass_does_not_move_progress_backwards() {
        let mut tracker = Tracker::default();
        // 第一遍快结束：剩 2 个模块
        let first = tracker
            .feed("Nuitka-Progress: Optimizing module 'a', 2 more modules to go after that.")
            .unwrap();
        assert!(first.percent > 8);
        // 第二遍重新从一大堆模块开始：必须被丢掉
        assert!(
            tracker
                .feed("Nuitka-Progress: Optimizing module 'b', 300 more modules to go after that.")
                .is_none()
        );
    }

    #[test]
    fn warning_lines_do_not_move_progress() {
        let mut tracker = Tracker::default();
        assert!(
            tracker
                .feed("Nuitka-Onefile:WARNING: Onefile mode cannot compress without 'zstandard'")
                .is_none()
        );
        assert!(tracker.feed("Nuitka:ERROR: something broke").is_none());
    }

    #[test]
    fn onefile_milestone_needs_the_real_stage_line() {
        let mut tracker = Tracker::default();
        tracker.feed("Nuitka: Running C compilation via Scons.");
        let done = tracker.feed("Nuitka-Scons: Onefile C compiler: cl (cl 14.50).").unwrap();
        assert_eq!(done.percent, 92);
    }

    #[test]
    fn single_module_passes_are_ignored() {
        let mut tracker = Tracker::default();
        assert!(
            tracker
                .feed("Nuitka-Progress: Optimizing module '__main__', 0 more modules to go after that.")
                .is_none()
        );
    }

    #[test]
    fn repeated_stage_reports_are_deduplicated() {
        let mut tracker = Tracker::default();
        assert!(tracker.feed("Nuitka: Running C compilation via Scons.").is_some());
        assert!(tracker.feed("Nuitka-Scons: Running C compilation via Scons.").is_none());
    }

    #[test]
    fn notice_is_recognized_from_the_real_log_line() {
        // 原样取自 nuitka-rs.log，Nuitka 的换行是硬折行，这里拼成一行
        let line = "Nuitka-Onefile:WARNING: Onefile mode cannot compress without 'zstandard' \
package installed You probably should depend on 'Nuitka[onefile]' rather than 'Nuitka' \
which among other things depends on it.";
        let notice = notice_for(line).expect("必须认出这条警告");
        assert!(notice.contains("没有压缩"));
    }

    #[test]
    fn unrelated_warnings_stay_out_of_notices() {
        assert!(notice_for("scons: warning: MSVC version '14.50' was not found.").is_none());
        assert!(notice_for("Nuitka:ERROR: something broke").is_none());
    }

    #[test]
    fn outcome_exposes_notices_to_the_ui() {
        let outcome = Outcome {
            ok: true,
            target: "demo.exe".to_string(),
            seconds: 1,
            detail: String::new(),
            kind: OutcomeKind::Success,
            notices: vec![
                notice_for("Onefile mode cannot compress without 'zstandard'")
                    .unwrap()
                    .to_string(),
            ],
            escaped_to: String::new(),
            forbidden_summary: String::new(),
        };
        let text = serde_json::to_string(&outcome).expect("序列化");
        assert!(text.contains("\"notices\""));
        assert!(text.contains("没有压缩"));
    }

    #[test]
    fn memory_shortfall_caps_compression_jobs() {
        // 2.5 GB 可用、16 核：只敢开 4 个压缩线程
        assert_eq!(jobs_for(2500, 16), Some(4));
        // 内存充足就别干预 Nuitka 的默认
        assert_eq!(jobs_for(16000, 16), None);
        // 再紧也得留一个线程，不能算成 0
        assert_eq!(jobs_for(100, 16), Some(1));
    }

    /// 真打一次包，只有本机装好环境才跑得起来：
    /// `cargo test real_build -- --ignored --nocapture`
    #[test]
    #[ignore = "会真的编译一个 exe，需要本机环境"]
    fn real_build_produces_exe() {
        use super::super::paths;

        let base = paths::base().expect("安装目录");
        let python = base.join("python").join("3.12").join("python.exe");
        assert!(python.is_file(), "缺少 {}", python.display());

        let workspace = base.join("build-test");
        std::fs::create_dir_all(&workspace).expect("workspace");
        let script = workspace.join("main.py");
        std::fs::write(&script, "print('hello from nuitka++')\n").expect("script");
        let out = workspace.join("out");

        let request = Request {
            python: python.display().to_string(),
            script: script.display().to_string(),
            out_dir: out.display().to_string(),
            name: "demo".to_string(),
            icon: String::new(),
            onefile: true,
            console: true,
            show_progress: true,
            download: true,
            smoke: false,
            degrade: true,
            compiler: "msvc:14.50".to_string(),
            extra: String::new(),
            ..sample()
        };

        let mut seen = 0usize;
        let mut tracker = Tracker::default();
        let mut steps: Vec<u8> = Vec::new();
        let outcome = run(&request, |line| {
            seen += 1;
            if seen <= 40 && line.contains("Nuitka") {
                println!("RAW {:?}", line);
            }
            if let Some(progress) = tracker.feed(line) {
                println!("进度 {}%（{}）", progress.percent, progress.stage);
                steps.push(progress.percent);
            }
        })
        .expect("run");

        println!("结果：{outcome:?}，输出 {seen} 行，进度点 {steps:?}");
        assert!(steps.windows(2).all(|pair| pair[0] < pair[1]), "进度不能倒退");
        assert!(outcome.ok, "{}", outcome.detail);
        assert!(Path::new(&outcome.target).is_file(), "产物不存在");
    }

    /// 中文脚本名 + 图标，复现用户那条命令：
    /// `cargo test real_build_chinese -- --ignored --nocapture`
    #[test]
    #[ignore = "会真的编译一个 exe，需要本机环境"]
    fn real_build_with_chinese_name() {
        use super::super::paths;

        let base = paths::base().expect("安装目录");
        let python = base.join("python").join("3.12").join("python.exe");
        assert!(python.is_file(), "缺少 {}", python.display());

        let workspace = base.join("build-test");
        std::fs::create_dir_all(&workspace).expect("workspace");
        let script = workspace.join("玩.py");
        std::fs::write(&script, "print('中文名脚本跑起来了')\n").expect("script");

        let icon = PathBuf::from(r"D:\Hex\project\Nuitka++\Nuitka++.ico");
        assert!(icon.is_file(), "缺少图标 {}", icon.display());

        let request = Request {
            python: python.display().to_string(),
            script: script.display().to_string(),
            out_dir: workspace.join("out-cn").display().to_string(),
            name: "玩".to_string(),
            icon: icon.display().to_string(),
            onefile: true,
            console: true,
            show_progress: true,
            download: true,
            smoke: false,
            degrade: true,
            compiler: "msvc:14.50".to_string(),
            extra: String::new(),
            ..sample()
        };

        let outcome = run(&request, |line| println!("{line}")).expect("run");
        println!("结果：{outcome:?}");
        assert!(outcome.ok, "{}", outcome.detail);
        assert!(Path::new(&outcome.target).is_file(), "产物不存在");
    }

    #[test]
    fn ascii_slug_keeps_only_ascii() {
        assert_eq!(ascii_slug("main"), "main");
        assert_eq!(ascii_slug("我的脚本"), "app");
        assert_eq!(ascii_slug("我的 script"), "script");
        assert_eq!(ascii_slug("a/b:c*d"), "a_b_c_d");
        assert_eq!(ascii_slug(""), "app");
    }

    #[test]
    fn chinese_paths_anywhere_trigger_the_escape() {
        // 脚本路径中文
        assert!(needs_ascii_escape(
            Path::new(r"D:\项目\main.py"),
            Path::new(r"D:\out"),
            Path::new(r"C:\Temp"),
        ));
        // 输出目录中文
        assert!(needs_ascii_escape(
            Path::new(r"D:\work\main.py"),
            Path::new(r"D:\输出"),
            Path::new(r"C:\Temp"),
        ));
        // 中文用户名：临时目录本身带中文，也算
        assert!(needs_ascii_escape(
            Path::new(r"D:\work\main.py"),
            Path::new(r"D:\out"),
            Path::new(r"C:\Users\张三\AppData\Local\Temp"),
        ));
        assert!(!needs_ascii_escape(
            Path::new(r"D:\work\main.py"),
            Path::new(r"D:\out"),
            Path::new(r"C:\Temp"),
        ));
    }

    #[cfg(windows)]
    #[test]
    fn workspace_lands_on_the_output_drive_with_ascii_name() {
        let workspace = ascii_workspace(Path::new(r"D:\out"), Path::new(r"D:\项目\main.py"))
            .expect("应该能算出工作区");
        let text = workspace.to_string_lossy();
        assert!(text.starts_with(r"D:\NuitkaBuild\"), "{text}");
        assert!(!has_cjk(&text), "{text}");
        assert_eq!(drive_root(Path::new(r"E:\a\b")), Some(r"E:\".to_string()));
    }

    #[test]
    fn staging_copies_sibling_sources_and_skips_junk() {
        let root = std::env::temp_dir().join(format!("nuitka-stage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = root.join("proj");
        std::fs::create_dir_all(project.join("sub")).expect("建目录");
        std::fs::create_dir_all(project.join("__pycache__")).expect("建缓存目录");
        std::fs::write(project.join("main.py"), "import helper").expect("写 main");
        std::fs::write(project.join("helper.py"), "x = 1").expect("写 helper");
        std::fs::write(project.join("sub/data.json"), "{}").expect("写数据");
        std::fs::write(project.join("__pycache__/main.pyc"), "x").expect("写缓存");

        let workspace = root.join("ws");
        let copied = stage_project(&project.join("main.py"), &workspace).expect("复制工程");
        assert!(copied.is_file());
        assert!(workspace.join("src/helper.py").is_file());
        assert!(workspace.join("src/sub/data.json").is_file());
        assert!(!workspace.join("src/__pycache__").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_removes_workspace_and_empty_parent() {
        let root = std::env::temp_dir().join(format!("nuitka-cleanup-{}", std::process::id()));
        let workspace = root.join(ASCII_WORKSPACE_DIR).join("demo-1");
        std::fs::create_dir_all(workspace.join("src")).expect("建工作区");
        std::fs::write(workspace.join("src/main.py"), "print(1)").expect("写文件");

        cleanup_workspace(&workspace).expect("清理");
        assert!(!workspace.exists());
        assert!(!root.join(ASCII_WORKSPACE_DIR).exists(), "空的父目录也该收掉");

        // 已经不在了再调一次也不该报错
        cleanup_workspace(&workspace).expect("重复清理");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn smoke_target_is_the_exe_inside_a_standalone_folder() {
        let root = std::env::temp_dir().join(format!("nuitka-prodexe-{}", std::process::id()));
        let dist = root.join("demo.dist");
        std::fs::create_dir_all(&dist).expect("建 dist");
        std::fs::write(dist.join("demo.exe"), b"MZ").expect("写 exe");
        let request = sample();
        // 单目录模式：target 是 .dist 目录，试运行的是里面的 exe
        assert_eq!(product_exe(&request, &dist), Some(dist.join("demo.exe")));
        // 单文件模式：target 本身就是 exe
        let onefile = root.join("demo.exe");
        std::fs::write(&onefile, b"MZ").expect("写单文件");
        assert_eq!(product_exe(&request, &onefile), Some(onefile));
        let _ = std::fs::remove_dir_all(&root);
    }
}
