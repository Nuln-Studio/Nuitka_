//! 人民的意见：反馈正文组装、日志脱敏与邮件拉起。
//!
//! 程序没有服务端，反馈最终走邮件。这里管三件事：
//! 1. 汇总环境（系统 / Python / Nuitka / 编译器），只给版本，不带路径；
//! 2. 取最近一次打包的日志，按级别过滤，再把 Windows 用户名、程序与项目路径替换掉；
//! 3. 正文落一份到 `feedback` 目录，再拉起系统邮件客户端。
//!
//! 邮件正文有长度上限：`mailto:` 太长会被客户端截断，所以信里只放摘要，
//! 完整内容以落盘文件为准，用户可以作为附件补上。

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{log, paths, status};
use crate::util;

/// 收信地址只用于「手动发邮件」这个兜底入口。
pub(crate) const EMAIL: &str = "nuln_studio0707@163.com";

/// 反馈接口。程序目录的 `feedback.json`（`{"url":"..."}`）或环境变量
/// `NUITKA_FEEDBACK_URL` 可以覆盖，换接收端不用重新编译。
const DEFAULT_ENDPOINT: &str = "https://www.nulnstudio.com/api/feedback";

const LOG_CHAR_LIMIT: usize = 12_000;
const LOG_LINE_LIMIT: usize = 160;
/// ERROR / WARN 前后各留一段现场：Nuitka 的报错往往夹在普通输出里。
const LOG_CONTEXT_BEFORE: usize = 45;
const LOG_CONTEXT_AFTER: usize = 25;

/// 「预览日志」和页面上的环境摘要都靠这一份结构。
#[derive(serde::Serialize)]
pub(crate) struct Feedback {
    pub environment: String,
    pub log: String,
    /// 例如 `Win11 / Nuitka 4.1.3 / MSVC 14.50`，界面直接显示这一行。
    pub summary: String,
    pub log_total: usize,
    pub log_kept: usize,
    /// 中文路径雷区：只报结论，不回显具体路径。
    pub risks: Vec<String>,
    pub log_available: bool,
}

/// 预览带入的上下文。前端不知道页面背后叫什么，只把当前选择的路径交上来。
#[derive(serde::Deserialize, Default)]
pub(crate) struct Context {
    #[serde(default)]
    pub script: String,
    #[serde(default)]
    pub out_dir: String,
}

#[derive(serde::Deserialize)]
pub(crate) struct Request {
    pub content: String,
    pub email: String,
    #[serde(default)]
    pub include_env: bool,
    #[serde(default)]
    pub include_log: bool,
    #[serde(default)]
    pub script: String,
    #[serde(default)]
    pub out_dir: String,
}

/// 发送结果。网络失败不算白费：内容已经落盘，前端还能复制或手动发信。
#[derive(serde::Serialize)]
pub(crate) struct Sent {
    pub path: String,
    pub dir: String,
    pub text: String,
    /// 是否已经提交到反馈接口
    pub delivered: bool,
    /// 失败原因或接口返回的摘要，界面直接显示
    pub detail: String,
}

/// 预览：环境摘要 + 脱敏日志。读日志、扫环境都在这里做一遍，
/// 发送时再走一次，保证发出去的是当时的最新现场。
pub(crate) fn preview(context: &Context) -> Feedback {
    let status = status();
    let (os, arch) = os_summary();
    let (script, out_dir) = context_paths(context);
    let bundle = build_log(&script, &out_dir, &status.python_path);

    Feedback {
        environment: environment(&status, &os, &arch),
        summary: format!(
            "{} / {} / {}",
            short_os(&os),
            status.nuitka,
            short_compiler(&status.compiler)
        ),
        log: bundle.text,
        log_total: bundle.total,
        log_kept: bundle.kept,
        risks: bundle.risks,
        log_available: bundle.available,
    }
}

/// 日志可能来自上一次运行，当前页面不一定选着项目。
/// 界面没给路径时用上次保存的表单兜底，那些路径同样不该出现在反馈里。
fn context_paths(context: &Context) -> (String, String) {
    let mut script = context.script.trim().to_string();
    let mut out_dir = context.out_dir.trim().to_string();
    if (script.is_empty() || out_dir.is_empty())
        && let Some(form) = super::settings::load().form
    {
        if script.is_empty() {
            script = form.script.trim().to_string();
        }
        if out_dir.is_empty() {
            out_dir = form.out_dir.trim().to_string();
        }
    }
    (script, out_dir)
}

/// 组装、存档，再 POST 到反馈接口。返回完整正文，方便界面「复制全文」。
pub(crate) fn send(request: Request) -> Result<Sent, String> {
    let content = request.content.trim().to_string();
    if content.is_empty() {
        return Err("还差一段反馈内容。".to_string());
    }
    if content.chars().count() > 20_000 {
        return Err("反馈内容太长了，请精简到 20000 字以内。".to_string());
    }
    let email = request.email.trim().to_string();
    if !valid_email(&email) {
        return Err("请留一个能收到回信的邮箱。".to_string());
    }

    let context = Context {
        script: request.script,
        out_dir: request.out_dir,
    };
    let feedback = preview(&context);
    let text = compose(
        &content,
        &email,
        &feedback,
        request.include_env,
        request.include_log,
    );

    let dir = feedback_dir();
    std::fs::create_dir_all(&dir).map_err(|error| format!("创建反馈目录失败：{error}"))?;
    let path = dir.join(format!("feedback-{}.txt", now_seconds()));
    std::fs::write(&path, &text).map_err(|error| format!("写入反馈文件失败：{error}"))?;
    log::info(&format!("反馈已存档：{}", path.display()));

    let payload = payload(
        &content,
        &email,
        &feedback,
        request.include_env,
        request.include_log,
    );
    let body =
        serde_json::to_string(&payload).map_err(|error| format!("序列化反馈失败：{error}"))?;
    let endpoint = endpoint();
    let (delivered, detail) = match &endpoint {
        Ok(url) => match post_json(url, &body) {
            Ok(response) => (true, response),
            Err(error) => {
                log::error(&format!("反馈提交失败（{url}）：{error}"));
                (false, error)
            }
        },
        // 接口没配好也把存档路径交回界面，别让人以为内容丢了
        Err(error) => (false, error.clone()),
    };

    Ok(Sent {
        path: path.display().to_string(),
        dir: dir.display().to_string(),
        text,
        delivered,
        detail,
    })
}

/// 页脚「或者直接发送邮件至 …」：只开一个空信，不塞正文。
pub(crate) fn open_plain_mail() -> Result<(), String> {
    let subject = format!("[反馈] Nuitka++ {}", env!("CARGO_PKG_VERSION"));
    open_mail(&subject)
}

fn feedback_dir() -> PathBuf {
    paths::base()
        .unwrap_or_else(std::env::temp_dir)
        .join("feedback")
}

/* ---------------- 环境摘要 ---------------- */

fn environment(status: &super::EnvStatus, os: &str, arch: &str) -> String {
    let level = if status.ready {
        status.level.clone()
    } else {
        format!("{}（未就绪）", status.level)
    };
    format!(
        "Nuitka++ {}\n系统     {}（{}）\nPython   {}\nNuitka   {}\n编译器   {}\n环境     {} · {}\n",
        env!("CARGO_PKG_VERSION"),
        os,
        arch,
        status.python,
        status.nuitka,
        status.compiler,
        level,
        status.hint
    )
}

fn short_os(os: &str) -> &str {
    if os.starts_with("Windows 11") {
        "Win11"
    } else if os.starts_with("Windows 10") {
        "Win10"
    } else {
        "Windows"
    }
}

/// 页面上只留 `14.50` 这种主次版本；完整工具集版本在环境信息里。
fn short_compiler(compiler: &str) -> String {
    let trimmed = compiler.trim();
    let Some(version) = trimmed.strip_prefix("MSVC ") else {
        return trimmed.to_string();
    };
    let mut parts = version.split('.');
    match (parts.next(), parts.next()) {
        (Some(major), Some(minor)) => format!("MSVC {major}.{minor}"),
        _ => trimmed.to_string(),
    }
}

/// 系统版本靠 `cmd /c ver`：注册表读取要额外开权限，版本 API 又会被 manifest 骗。
/// 这里只解析数字（`10.0.26100.2314`），不依赖系统语言。
fn os_summary() -> (String, String) {
    let arch = std::env::var("PROCESSOR_ARCHITECTURE")
        .unwrap_or_else(|_| std::env::consts::ARCH.to_ascii_uppercase());
    let raw = util::command("cmd.exe")
        .args(["/c", "ver"])
        .output()
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).to_string())
        .unwrap_or_default();
    let build = parse_build(&raw);

    let name = match build {
        Some(value) if value >= 22_000 => "Windows 11",
        Some(_) => "Windows 10",
        None => "Windows",
    };
    let release = match build {
        Some(26_200) => " 25H2",
        Some(26_100) => " 24H2",
        Some(22_631) => " 23H2",
        Some(22_621) => " 22H2",
        Some(22_000) => " 21H2",
        Some(19_045) => " 22H2",
        Some(19_044) => " 21H2",
        Some(19_043) => " 21H1",
        Some(19_042) => " 20H2",
        Some(19_041) => " 2004",
        _ => "",
    };
    let label = match build {
        Some(value) => format!("{name}{release}（Build {value}）"),
        None => format!("{name}（版本未知）"),
    };
    (label, arch)
}

fn parse_build(text: &str) -> Option<u32> {
    for token in text.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
        let parts: Vec<&str> = token.split('.').filter(|part| !part.is_empty()).collect();
        if parts.len() >= 3 && parts[0] == "10" && parts[1] == "0" {
            if let Ok(build) = parts[2].parse() {
                return Some(build);
            }
        }
    }
    None
}

/* ---------------- 日志：取最新一段、过滤、脱敏 ---------------- */

struct LogBundle {
    text: String,
    total: usize,
    kept: usize,
    risks: Vec<String>,
    available: bool,
}

fn build_log(script: &str, out_dir: &str, python_path: &str) -> LogBundle {
    let Some(raw) = latest_log() else {
        return LogBundle {
            text: String::new(),
            total: 0,
            kept: 0,
            risks: Vec::new(),
            available: false,
        };
    };

    // 中文路径要在脱敏之前查：路径被替换掉之后就看不出来了
    let risks = path_risks(&raw, script, out_dir);
    let (text, total, kept) = filter_log(&raw);
    let text = redact_absolute_paths(&sanitize(&text, &tokens(script, out_dir, python_path)));

    LogBundle {
        text,
        total,
        kept,
        risks,
        available: true,
    }
}

/// 日志文件是追加写的，取最后一次「开始打包：」之后的内容。
fn latest_log() -> Option<String> {
    let text = std::fs::read_to_string(log::path()?).ok()?;
    let Some(index) = text.rfind("开始打包：") else {
        return Some(text);
    };
    let start = text[..index]
        .rfind('\n')
        .map(|line| line + 1)
        .unwrap_or(index);
    Some(text[start..].to_string())
}

/// 保留 INFO / WARN / ERROR 级别的行，再给 WARN / ERROR 配一段前后现场；
/// 纯进度（Nuitka-Progress 之类的几千行）和与命令行重复的输出一律丢掉。
fn filter_log(raw: &str) -> (String, usize, usize) {
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect();
    let total = lines.len();
    let bodies: Vec<&str> = lines.iter().map(|line| strip_stamp(line)).collect();

    let mut keep = vec![false; total];
    for (index, body) in bodies.iter().enumerate() {
        // 进度噪声先毙掉：像 "Optimizing module 'traceback'" 这种行里也带关键词，
        // 不先拦会让它冒充报错锚点
        if is_noise(body) {
            continue;
        }
        match level_tag(body) {
            Some(level) => {
                keep[index] = true;
                if level != "INFO" {
                    mark_context(&mut keep, index);
                }
            }
            // 没有级别但像报错（Traceback、Nuitka:ERROR、scons: warning…）的，也当锚点
            None if is_issue(body) => {
                keep[index] = true;
                mark_context(&mut keep, index);
            }
            None => {}
        }
    }

    let mut kept: Vec<String> = Vec::new();
    for (index, body) in bodies.iter().enumerate() {
        if !keep[index] || is_noise(body) {
            continue;
        }
        if kept.last().is_some_and(|last| last == body) {
            continue;
        }
        kept.push((*body).to_string());
    }

    let mut count = kept.len();
    if count > LOG_LINE_LIMIT {
        let omitted = count - LOG_LINE_LIMIT;
        let mut trimmed = vec![format!("……（前面还有 {omitted} 行，已省略）")];
        trimmed.extend(kept.split_off(kept.len() - LOG_LINE_LIMIT));
        kept = trimmed;
        count = LOG_LINE_LIMIT;
    }

    let mut text = kept.join("\n");
    let chars = text.chars().count();
    if chars > LOG_CHAR_LIMIT {
        let cut: String = text.chars().skip(chars - LOG_CHAR_LIMIT).collect();
        text = format!("……（更早的日志已省略）\n{cut}");
    }
    (text, total, count)
}

fn mark_context(keep: &mut [bool], index: usize) {
    let start = index.saturating_sub(LOG_CONTEXT_BEFORE);
    let end = (index + LOG_CONTEXT_AFTER + 1).min(keep.len());
    for item in &mut keep[start..end] {
        *item = true;
    }
}

/// 只认行首的级别标记，避免把正文里出现的 "error" 当成级别。
fn level_tag(body: &str) -> Option<&'static str> {
    let first = body.split_whitespace().next()?;
    match first {
        "INFO" => Some("INFO"),
        "WARN" | "WARNING" => Some("WARN"),
        "ERROR" => Some("ERROR"),
        "CRITICAL" | "FATAL" => Some("ERROR"),
        _ => None,
    }
}

/// 这些是 Nuitka 的过程输出或与命令行重复的内容，留着只会把信撑长。
fn is_noise(body: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "Nuitka-Progress:",
        "Nuitka-Memory:",
        "Nuitka-Options:",
        "[环境]",
        "[命令]",
    ];
    let trimmed = body.trim_start();
    PREFIXES.iter().any(|prefix| trimmed.starts_with(prefix))
}

/// 日志行前缀只有 Unix 秒时间戳，去掉之后读起来清爽；级别（ERROR）保留。
fn strip_stamp(line: &str) -> &str {
    let line = line.trim_start();
    let Some(rest) = line.strip_prefix('[') else {
        return line;
    };
    let Some(close) = rest.find(']') else {
        return line;
    };
    if rest[..close].chars().all(|c| c.is_ascii_digit()) {
        return rest[close + 1..].trim_start();
    }
    line
}

fn is_issue(line: &str) -> bool {
    const HINTS: &[&str] = &[
        "error",
        "warn",
        "错误",
        "警告",
        "失败",
        "traceback",
        "fatal",
        "cannot",
        "no module",
        "not found",
        "缺少",
        "denied",
    ];
    let lower = line.to_ascii_lowercase();
    HINTS.iter().any(|hint| lower.contains(hint))
}

/* ---------------- 脱敏 ---------------- */

struct Token {
    value: String,
    label: &'static str,
}

/// 会出现在日志里的私有路径，长的先换，避免被短的先截断。
fn tokens(script: &str, out_dir: &str, python_path: &str) -> Vec<Token> {
    let mut list: Vec<Token> = Vec::new();

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            add_path(&mut list, dir, "%APP%");
        }
        add_path(&mut list, &exe, "%APPEXE%");
    }
    if let Some(base) = paths::base() {
        add_path(&mut list, &base, "%APP%");
    }
    if let Some(home) = std::env::var_os("USERPROFILE") {
        add_path(&mut list, Path::new(&home), "%USERPROFILE%");
    }
    if let Some(user) = std::env::var_os("USERNAME") {
        add_value(&mut list, &user.to_string_lossy(), "%USER%");
    }
    if !python_path.trim().is_empty() {
        let python = Path::new(python_path.trim());
        if let Some(dir) = python.parent() {
            add_path(&mut list, dir, "%PYTHON%");
        }
        add_path(&mut list, python, "%PYTHON%");
    }
    if !script.trim().is_empty() {
        let file = Path::new(script.trim());
        add_path(&mut list, file, "%SCRIPT%");
        if let Some(dir) = file.parent() {
            add_path(&mut list, dir, "%PROJECT%");
        }
    }
    if !out_dir.trim().is_empty() {
        add_path(&mut list, Path::new(out_dir.trim()), "%OUTDIR%");
    }

    list.sort_by(|a, b| b.value.chars().count().cmp(&a.value.chars().count()));
    list
}

fn add_path(list: &mut Vec<Token>, path: &Path, label: &'static str) {
    add_value(list, &path.display().to_string(), label);
}

fn add_value(list: &mut Vec<Token>, value: &str, label: &'static str) {
    let value = value.trim();
    if value.chars().count() < 3 {
        return;
    }
    if list
        .iter()
        .any(|item| item.value.eq_ignore_ascii_case(value))
    {
        return;
    }
    list.push(Token {
        value: value.to_string(),
        label,
    });
}

fn sanitize(text: &str, tokens: &[Token]) -> String {
    let mut out = text.to_string();
    for token in tokens {
        out = if token.label == "%USER%" {
            // 用户名可能刚好是个英文单词，只在词边界上换
            replace_word(&out, &token.value, token.label)
        } else {
            replace_ci(&out, &token.value, token.label)
        };
    }
    out
}

fn replace_ci(text: &str, needle: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = find_ci(rest, needle) {
        out.push_str(&rest[..index]);
        out.push_str(replacement);
        rest = &rest[index + needle.len()..];
    }
    out.push_str(rest);
    out
}

fn replace_word(text: &str, needle: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = find_word(rest, needle) {
        out.push_str(&rest[..index]);
        out.push_str(replacement);
        rest = &rest[index + needle.len()..];
    }
    out.push_str(rest);
    out
}

/// Windows 路径大小写不固定，按 ASCII 不区分大小写找；不动 Unicode 大小写，
/// 免得小写化改变字节长度把下标算歪。
fn find_ci(text: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    for (index, _) in text.char_indices() {
        let rest = &text[index..];
        if rest.len() < needle.len() {
            break;
        }
        if rest.is_char_boundary(needle.len()) && rest[..needle.len()].eq_ignore_ascii_case(needle)
        {
            return Some(index);
        }
    }
    None
}

fn find_word(text: &str, needle: &str) -> Option<usize> {
    let mut start = 0;
    while let Some(offset) = find_ci(&text[start..], needle) {
        let index = start + offset;
        let before = text[..index].chars().next_back();
        let after = text[index + needle.len()..].chars().next();
        let clean_before = before.is_none_or(|c| !is_word_char(c));
        let clean_after = after.is_none_or(|c| !is_word_char(c));
        if clean_before && clean_after {
            return Some(index);
        }
        start = index + needle.len();
    }
    None
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// 日志里可能带着上一次打包的其它项目路径：把本机绝对路径统一收成 `%PATH%`，
/// 系统与编译器目录留着，那些是排查问题要用的公共信息。
fn redact_absolute_paths(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut search = 0;
    while search < text.len() {
        let Some(start) = find_path_start(text, search) else {
            break;
        };
        if let Some(root) = public_root_len(&text[start..]) {
            search = start + root;
            continue;
        }
        let end = path_end(text, start);
        out.push_str(&text[last..start]);
        out.push_str(&mask_path(&text[start..end]));
        last = end;
        search = end;
    }
    out.push_str(&text[last..]);
    out
}

fn find_path_start(text: &str, from: usize) -> Option<usize> {
    for (offset, ch) in text[from..].char_indices() {
        let index = from + offset;
        if !ch.is_ascii_alphabetic() || !text[index + 1..].starts_with(":\\") {
            continue;
        }
        let before = text[..index].chars().next_back();
        if !before.is_some_and(is_word_char) {
            return Some(index);
        }
    }
    None
}

fn path_end(text: &str, start: usize) -> usize {
    for (offset, ch) in text[start..].char_indices() {
        let stop = ch.is_whitespace()
            || matches!(
                ch,
                '"' | '\''
                    | '，'
                    | '。'
                    | '：'
                    | '；'
                    | '（'
                    | '）'
                    | '('
                    | ')'
                    | ','
                    | '='
                    | ']'
                    | '|'
                    | '<'
                    | '>'
            );
        if stop {
            return start + offset;
        }
    }
    text.len()
}

/// 系统目录和 VS 安装目录不是隐私，留着还能读懂日志。返回匹配到的前缀长度。
fn public_root_len(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' || bytes[2] != b'\\' {
        return None;
    }
    const ROOTS: &[&str] = &[
        "\\windows",
        "\\program files (x86)",
        "\\program files",
        "\\programdata",
    ];
    let tail = &rest[2..];
    for root in ROOTS {
        if tail.len() >= root.len()
            && tail.is_char_boundary(root.len())
            && tail[..root.len()].eq_ignore_ascii_case(root)
        {
            let next = tail.as_bytes().get(root.len()).copied();
            if next.is_none() || matches!(next, Some(b'\\' | b' ' | b'"' | b'/')) {
                return Some(2 + root.len());
            }
        }
    }
    None
}

/// 文件名留着（`app.py` 这种），目录一律换成 `%PATH%`：项目名也不该出现在信里。
fn mask_path(path: &str) -> String {
    let Some(index) = path.rfind('\\') else {
        return "%PATH%".to_string();
    };
    let leaf = &path[index + 1..];
    if leaf.contains('.') && !leaf.starts_with('.') {
        format!("%PATH%\\{leaf}")
    } else {
        "%PATH%".to_string()
    }
}

/* ---------------- 中文路径雷区 ---------------- */

fn path_risks(raw: &str, script: &str, out_dir: &str) -> Vec<String> {
    let mut risks: Vec<String> = Vec::new();
    if has_cjk(script) {
        risks.push(
            "项目路径包含中文，Nuitka 对中文路径容易出问题（反馈里已隐藏具体路径）。".to_string(),
        );
    }
    if has_cjk(out_dir) {
        risks.push(
            "输出目录包含中文，建议换成纯英文路径再打包（反馈里已隐藏具体路径）。".to_string(),
        );
    }
    if let Some(base) = paths::base() {
        if has_cjk(&base.to_string_lossy()) {
            risks.push(
                "程序所在目录包含中文，建议换到纯英文目录（反馈里已隐藏具体路径）。".to_string(),
            );
        }
    }

    let hits = chinese_paths(raw);
    if !hits.is_empty() {
        risks.push(format!(
            "日志里有 {} 处路径包含中文，可能触发 Nuitka 的中文路径问题（已脱敏）。",
            hits.len()
        ));
    }
    risks
}

/// 只认「像路径」的片段：日志正文本身是中文，不能见中文就报雷。
fn chinese_paths(text: &str) -> Vec<String> {
    let mut hits: Vec<String> = Vec::new();
    for line in text.lines() {
        for token in line.split([
            ' ', '\t', '"', '\'', '，', '。', '：', '；', '(', ')', '（', '）', '=', ',',
        ]) {
            let looks_like_path = token.contains('\\') || token.contains(":/");
            if looks_like_path && has_cjk(token) {
                hits.push(token.to_string());
            }
        }
    }
    hits
}

fn has_cjk(text: &str) -> bool {
    text.chars().any(is_cjk)
}

fn is_cjk(c: char) -> bool {
    matches!(c,
        '\u{3400}'..='\u{4DBF}'
        | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}'
    )
}

/* ---------------- 邮件 ---------------- */

fn compose(content: &str, email: &str, feedback: &Feedback, env: bool, log: bool) -> String {
    let mut out = String::new();
    out.push_str("Nuitka++ 用户反馈\n");
    out.push_str(&format!("版本：{}\n", env!("CARGO_PKG_VERSION")));
    out.push_str(&format!("时间：{}\n", utc_stamp()));
    out.push_str(&format!("回信邮箱：{email}\n"));
    out.push_str("\n【反馈内容】\n");
    out.push_str(content);
    out.push('\n');

    if env {
        out.push_str("\n【环境信息】\n");
        out.push_str(&feedback.environment);
    }
    if log {
        out.push_str("\n【打包日志（已脱敏）】\n");
        if feedback.log_available {
            out.push_str(&feedback.log);
            out.push('\n');
        } else {
            out.push_str("（这次还没有打包日志）\n");
        }
        if !feedback.risks.is_empty() {
            out.push_str("\n【路径提醒】\n");
            for risk in &feedback.risks {
                out.push_str("- ");
                out.push_str(risk);
                out.push('\n');
            }
        }
    }
    out
}

/* ---------------- 提交到反馈接口 ---------------- */

#[derive(serde::Serialize)]
struct Payload<'a> {
    app: &'a str,
    version: &'a str,
    submitted_unix: u64,
    email: &'a str,
    content: &'a str,
    environment: &'a str,
    log: &'a str,
    log_total: usize,
    log_kept: usize,
    risks: &'a [String],
}

fn payload<'a>(
    content: &'a str,
    email: &'a str,
    feedback: &'a Feedback,
    include_env: bool,
    include_log: bool,
) -> Payload<'a> {
    Payload {
        app: "Nuitka++",
        version: env!("CARGO_PKG_VERSION"),
        submitted_unix: now_seconds(),
        email,
        content,
        environment: if include_env {
            &feedback.environment
        } else {
            ""
        },
        log: if include_log { &feedback.log } else { "" },
        log_total: feedback.log_total,
        log_kept: feedback.log_kept,
        risks: if include_log {
            feedback.risks.as_slice()
        } else {
            &[]
        },
    }
}

fn endpoint() -> Result<String, String> {
    let configured = std::env::var("NUITKA_FEEDBACK_URL")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(read_endpoint_file);
    let value = configured.unwrap_or_else(|| DEFAULT_ENDPOINT.to_string());
    if !valid_endpoint(&value) {
        return Err(format!(
            "反馈接口地址不合法：{value}（需要 https://，本机调试可用 http://127.0.0.1）"
        ));
    }
    Ok(value)
}

/// 程序目录的 feedback.json，方便部署后改接收地址而不用重新打包。
fn read_endpoint_file() -> Option<String> {
    let dir = super::settings::program_dir()?;
    let text = std::fs::read_to_string(dir.join("feedback.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value
        .get("url")
        .and_then(|item| item.as_str())
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(str::to_string)
}

fn valid_endpoint(url: &str) -> bool {
    let url = url.trim();
    !url.is_empty()
        && !url.chars().any(char::is_whitespace)
        && (url.starts_with("https://")
            || url.starts_with("http://127.0.0.1")
            || url.starts_with("http://localhost"))
}

/// 用系统自带 curl 发 JSON，项目本来就用它下载，不额外引 HTTP 库。
fn post_json(endpoint: &str, payload: &str) -> Result<String, String> {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = util::command("curl.exe")
        .args([
            "-sS",
            "--fail-with-body",
            "--max-time",
            "25",
            "-X",
            "POST",
            "-H",
            "Content-Type: application/json; charset=utf-8",
            "-H",
            "Accept: application/json",
            "--data-binary",
            "@-",
            endpoint,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("启动网络请求失败：{error}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(payload.as_bytes())
            .map_err(|error| format!("写入请求失败：{error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("等待网络请求失败：{error}"))?;

    let body = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if output.status.success() {
        return Ok(shorten(&body, 200));
    }

    // curl 的英文报错太长，界面上显示一句能看懂的原因，原始输出附在后面备查
    let hint = match output.status.code() {
        Some(6) => "反馈接口域名解析失败".to_string(),
        Some(7) => "连不上反馈接口（网络不通或接口未部署）".to_string(),
        Some(22) if stderr.contains("404") => "反馈接口还没部署（HTTP 404）".to_string(),
        Some(22) if stderr.contains("405") => "反馈接口不接受提交（HTTP 405）".to_string(),
        Some(22) if stderr.contains("403") => "反馈接口拒绝了请求（HTTP 403）".to_string(),
        Some(22) if stderr.contains("429") => "反馈接口限流了，请稍后再试（HTTP 429）".to_string(),
        Some(22) if stderr.contains("500") => "反馈接口内部错误（HTTP 500）".to_string(),
        Some(22) => "反馈接口返回错误".to_string(),
        Some(28) => "反馈接口超时".to_string(),
        Some(35 | 60) => "反馈接口的 HTTPS 证书校验失败".to_string(),
        Some(code) => format!("网络请求失败（curl 退出码 {code}）"),
        None => "网络请求被中断".to_string(),
    };
    let raw = if !body.is_empty() {
        body
    } else if !stderr.is_empty() {
        stderr
    } else {
        String::new()
    };
    // 连接类错误带上 curl 原文只会添乱；接口返回的 JSON 错误才值得原样带出来
    let json_error = raw.trim_start().starts_with(['{', '[']);
    if output.status.code() == Some(22) && json_error {
        Err(format!("{hint}：{}", shorten(&raw, 160)))
    } else {
        Err(hint)
    }
}

fn shorten(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= limit {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(limit).collect();
    out.push('…');
    out
}

/* ---------------- 手动发邮件（兜底入口） ---------------- */

/// 页脚「或者直接发送邮件至 …」：只开一个空信，不塞正文。
fn open_mail(subject: &str) -> Result<(), String> {
    let url = mailto_url(subject);

    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::HSTRING;

        let operation = HSTRING::from("open");
        let file = HSTRING::from(url.as_str());
        // SAFETY: 字符串在调用期间都活着，ShellExecuteW 只读取它们
        let result = unsafe { ShellExecuteW(None, &operation, &file, None, None, SW_SHOWNORMAL) };
        let code = result.0 as isize;
        if code > 32 {
            Ok(())
        } else {
            Err(format!(
                "系统没有可用的邮件客户端（ShellExecute 返回 {code}）"
            ))
        }
    }

    #[cfg(not(windows))]
    {
        let _ = url;
        Err("当前系统不支持直接拉起邮件客户端".to_string())
    }
}

fn mailto_url(subject: &str) -> String {
    format!("mailto:{EMAIL}?subject={}", percent_encode(subject))
}

fn percent_encode(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() * 3);
    for &byte in input.as_bytes() {
        if is_unreserved(byte) {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~')
}

fn valid_email(value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 254 || value.chars().any(char::is_whitespace) {
        return false;
    }
    let mut parts = value.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or(0)
}

/// 生成时间按 UTC 标注，不引日期库；反正是给人看个先后。
fn utc_stamp() -> String {
    let seconds = now_seconds();
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rest / 3600,
        (rest % 3600) / 60
    )
}

/// Howard Hinnant 的 days-from-civil 反算，0000-03-01 起算。
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if month <= 2 { year + 1 } else { year },
        month as u32,
        day as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encoding_keeps_unreserved_only() {
        assert_eq!(percent_encode("a b"), "a%20b");
        assert_eq!(percent_encode("~_-."), "~_-.");
        assert_eq!(percent_encode("中文"), "%E4%B8%AD%E6%96%87");
        assert_eq!(percent_encode("a&b"), "a%26b");
    }

    #[test]
    fn endpoint_requires_https_or_localhost() {
        assert!(valid_endpoint("https://www.nulnstudio.com/api/feedback"));
        assert!(valid_endpoint("http://127.0.0.1:8765/feedback"));
        assert!(valid_endpoint("http://localhost:8765/feedback"));
        assert!(!valid_endpoint("http://example.com/feedback"));
        assert!(!valid_endpoint("https://www.nulnstudio.com/a b"));
        assert!(!valid_endpoint(""));
    }

    #[test]
    fn payload_carries_the_selected_attachments() {
        let feedback = Feedback {
            environment: "系统  Windows 11\n".to_string(),
            log: "ERROR boom\n".to_string(),
            summary: "Win11 / Nuitka 4.1.3 / MSVC 14.50".to_string(),
            log_total: 3,
            log_kept: 2,
            risks: vec!["项目路径包含中文".to_string()],
            log_available: true,
        };

        let full = payload("需求", "a@b.com", &feedback, true, true);
        let value = serde_json::to_value(&full).unwrap();
        assert_eq!(value["app"], "Nuitka++");
        assert_eq!(value["email"], "a@b.com");
        assert_eq!(value["content"], "需求");
        assert!(
            value["environment"]
                .as_str()
                .unwrap()
                .contains("Windows 11")
        );
        assert_eq!(value["log"], "ERROR boom\n");
        assert_eq!(value["risks"][0], "项目路径包含中文");

        let light = payload("需求", "a@b.com", &feedback, false, false);
        let value = serde_json::to_value(&light).unwrap();
        assert_eq!(value["environment"], "");
        assert_eq!(value["log"], "");
        assert!(value["risks"].as_array().unwrap().is_empty());
    }

    #[test]
    fn parses_the_build_number_from_ver_output() {
        let text = "Microsoft Windows [Version 10.0.26100.2314]\r\n";
        assert_eq!(parse_build(text), Some(26_100));
        assert_eq!(parse_build("没有版本"), None);
    }

    #[test]
    fn filter_keeps_levels_and_drops_progress_noise() {
        let mut raw = String::from("[1] INFO  开始打包：demo\n");
        for index in 0..50 {
            raw.push_str(&format!(
                "[2] Nuitka-Progress: Optimizing module {index}, 200 more to go\n"
            ));
        }
        raw.push_str("[3] Nuitka-Memory: Total memory usage: 38 MB\n");
        raw.push_str("[3] Nuitka-Progress: Optimizing module 'traceback', 10 more to go\n");
        raw.push_str(
            "[3] Nuitka-Progress: Doing module dependency considerations for 'warnings':\n",
        );
        raw.push_str("[4] WARN  scons: warning: MSVC version not found\n");
        raw.push_str("[5] ERROR 打包失败：Nuitka 退出码 120\n");

        let (text, total, kept) = filter_log(&raw);
        assert_eq!(total, 56);
        assert!(text.contains("INFO  开始打包"), "text = {text}");
        assert!(text.contains("WARN  scons"), "text = {text}");
        assert!(text.contains("ERROR 打包失败"), "text = {text}");
        assert!(!text.contains("Nuitka-Progress"), "text = {text}");
        assert!(!text.contains("Nuitka-Memory"), "text = {text}");
        assert!(kept < total);
    }

    #[test]
    fn filter_keeps_the_traceback_around_an_error() {
        let raw = concat!(
            "[1] INFO  开始打包：demo\n",
            "[2] Nuitka-Progress: Optimizing module 'a'\n",
            "[3] Traceback (most recent call last):\n",
            "[4]   File \"%PATH%\\main.py\", line 3, in <module>\n",
            "[5] ModuleNotFoundError: No module named 'requests'\n",
            "[6] ERROR 打包失败：Nuitka 退出码 1\n",
        );
        let (text, _, _) = filter_log(raw);
        assert!(text.contains("Traceback"), "text = {text}");
        assert!(text.contains("main.py"), "text = {text}");
        assert!(text.contains("ModuleNotFoundError"), "text = {text}");
        assert!(!text.contains("Nuitka-Progress"), "text = {text}");
    }

    #[test]
    fn timestamps_are_stripped_before_display() {
        assert_eq!(strip_stamp("[1699999999] INFO  开始"), "INFO  开始");
        assert_eq!(strip_stamp("[环境] 使用编译器"), "[环境] 使用编译器");
    }

    #[test]
    fn sanitize_removes_paths_and_user_names() {
        let tokens = vec![
            Token {
                value: r"C:\Users\Alice\proj".to_string(),
                label: "%PROJECT%",
            },
            Token {
                value: "Alice".to_string(),
                label: "%USER%",
            },
        ];
        let out = sanitize(
            r"copy C:\USERS\alice\PROJ\main.py, Alice wrote it; Malice is fine",
            &tokens,
        );
        assert!(out.contains("%PROJECT%\\main.py"));
        assert!(!out.contains("Alice wrote"));
        assert!(out.contains("Malice is fine"));
    }

    #[test]
    fn absolute_paths_are_masked_but_system_paths_stay() {
        let text = concat!(
            r"cmd D:\work\demo\app.py C:\Program Files\VS\cl.exe ",
            r"C:\Windows\System32\cmd.exe --out=D:\work\demo\dist",
        );
        let out = redact_absolute_paths(text);
        assert!(out.contains("%PATH%\\app.py"), "out = {out}");
        assert!(out.contains(r"C:\Program Files\VS\cl.exe"), "out = {out}");
        assert!(out.contains(r"C:\Windows\System32\cmd.exe"), "out = {out}");
        assert!(out.contains("--out=%PATH%"), "out = {out}");
        assert!(!out.contains(r"D:\work"), "out = {out}");
    }

    #[test]
    fn chinese_paths_are_detected_without_flagging_plain_text() {
        let text = "编译器路径 C:\\Users\\张三\\VS\\cl.exe 正常\n这是一句普通中文说明\n";
        let hits = chinese_paths(text);
        assert_eq!(hits.len(), 1);
        assert!(has_cjk("D:\\项目\\main.py"));
        assert!(!has_cjk("D:\\demo\\main.py"));
    }

    #[test]
    fn email_validation_is_deliberately_minimal() {
        assert!(valid_email("a@b.com"));
        assert!(valid_email("nuln_studio0707@163.com"));
        assert!(!valid_email(""));
        assert!(!valid_email("a@b"));
        assert!(!valid_email("a b@c.com"));
        assert!(!valid_email("a@@b.com"));
    }

    #[test]
    fn compose_respects_the_attachment_switches() {
        let feedback = Feedback {
            environment: "系统  Windows 11\n".to_string(),
            log: "ERROR boom\n".to_string(),
            summary: "Win11 / Nuitka 4.1.3 / MSVC 14.50".to_string(),
            log_total: 2,
            log_kept: 1,
            risks: vec!["输出目录包含中文".to_string()],
            log_available: true,
        };

        let full = compose("需求：加个开关", "a@b.com", &feedback, true, true);
        assert!(full.contains("【环境信息】"));
        assert!(full.contains("【打包日志（已脱敏）】"));
        assert!(full.contains("【路径提醒】"));

        let light = compose("需求：加个开关", "a@b.com", &feedback, false, false);
        assert!(!light.contains("【环境信息】"));
        assert!(!light.contains("【打包日志（已脱敏）】"));
        assert!(light.contains("回信邮箱：a@b.com"));
    }

    #[test]
    fn civil_date_matches_known_days() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
    }
}
