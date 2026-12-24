//! 命令行模式：和图形界面是同一个 `nuitka-rs.exe`。
//!
//! 带 `-` 开头的参数就进入这里，不带参数打开界面。这一层刻意不引用图形界面模块：
//! CLI 分支不初始化 Tauri、不抢单实例锁、不弹任何对话框。
//!
//! 面向批量打包：把一次打包需要的东西收进一个 JSON（`--saveConfig` / `--useConfig`），
//! 之后每条命令只剩配置文件和一个脚本路径。

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::nuitka;
use crate::nuitka::build;
use crate::nuitka::python_discovery::{self, Policy};
use crate::nuitka::settings::{self as config, Bundle, Form};
use crate::nuitka::{EnvStatus, Report, scangcc, scanmsvc, scannuitka};

mod spec;

pub const EXIT_OK: i32 = 0;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_CONFIG: i32 = 3;
pub const EXIT_NO_PYTHON: i32 = 10;
pub const EXIT_NO_NUITKA: i32 = 11;
pub const EXIT_NO_COMPILER: i32 = 12;
pub const EXIT_SCRIPT_MISSING: i32 = 13;
pub const EXIT_UNVERIFIED: i32 = 14;
pub const EXIT_BUILD_FAILED: i32 = 20;
pub const EXIT_CANCELLED: i32 = 21;
/// 超过 `--timeout` 被终止：和「用户取消」分开，CI 才能区分「太慢」和「人不要了」
pub const EXIT_TIMEOUT: i32 = 22;
pub const EXIT_PYTHON_MISSING: i32 = 30;
pub const EXIT_ICON_MISSING: i32 = 31;
pub const EXIT_ICON_NOT_ICO: i32 = 32;
pub const EXIT_OUT_DIR_CREATE: i32 = 33;
pub const EXIT_BUSY: i32 = 34;
pub const EXIT_ENVIRONMENT: i32 = 35;
pub const EXIT_SMOKE_FAILED: i32 = 36;
pub const EXIT_NO_PRODUCT: i32 = 37;

const CONFIG_SUFFIX: &str = "-配置.json";
const DEFAULT_CONFIG_NAME: &str = "nuitka-config.json";


/// GUI 版靠这个判断该不该进命令行：只要出现以 `-` 开头的参数就走 CLI。
pub fn looks_like_cli(args: &[OsString]) -> bool {
    args.iter().any(|arg| {
        let text = arg.to_string_lossy();
        text.starts_with('-') && text != "-"
    })
}

#[derive(Debug, Default)]
struct Args {
    help: bool,
    version: bool,
    json: bool,
    quiet: bool,
    scan: bool,
    check: bool,
    strict: bool,
    build: Option<String>,
    preview: bool,
    preset: Option<String>,
    list_presets: bool,
    use_config: Option<PathBuf>,
    save_config: Option<PathBuf>,
    out_file: Option<PathBuf>,
    python: Option<String>,
    compiler: Option<String>,
    out_dir: Option<String>,
    name: Option<String>,
    icon: Option<String>,
    extra: Option<String>,
    include_data_dirs: Vec<String>,
    include_data_files: Vec<String>,
    include_packages: Vec<String>,
    include_modules: Vec<String>,
    plugins: Vec<String>,
    uac_admin: bool,
    uac_uiaccess: bool,
    company: Option<String>,
    product: Option<String>,
    file_version: Option<String>,
    product_version: Option<String>,
    copyright: Option<String>,
    jobs: Option<u32>,
    timeout: Option<u64>,
    no_compression: bool,
    lto: Option<bool>,
    onefile: Option<bool>,
    console: Option<bool>,
    smoke: Option<bool>,
    degrade: Option<bool>,
    download: Option<bool>,
    progress: Option<bool>,
    ascii_retry: Option<bool>,
    install: Option<String>,
    install_dir: Option<PathBuf>,
    python_ver: Option<String>,
    yes: bool,
    path: Option<String>,
}

#[derive(Debug)]
struct CliError {
    code: i32,
    message: String,
}

impl CliError {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_USAGE,
            message: message.into(),
        }
    }

    fn config(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_CONFIG,
            message: message.into(),
        }
    }
}

type CliResult<T> = Result<T, CliError>;

/// 一次命令真正用到的配置：表单 + 解释器 + 编译器。
///
/// `compiler_kind` 给这次打包用（`msvc:14.50` / `gcc`），
/// `compiler_path` 是配置文件里那个字段的口径（VS 安装根、winlibs 目录、cl.exe），
/// 两者不能混：后者写进 JSON 后图形界面会当成路径去校验。
#[derive(Debug)]
struct Effective {
    form: Form,
    python: String,
    compiler_kind: String,
    compiler_path: String,
    warnings: Vec<String>,
}

fn next_value(
    raw: &[OsString],
    index: &mut usize,
    inline: Option<String>,
    name: &str,
) -> CliResult<String> {
    if let Some(value) = inline {
        if value.trim().is_empty() {
            return Err(CliError::usage(format!("{name} 需要一个值")));
        }
        return Ok(value);
    }
    *index += 1;
    let Some(value) = raw.get(*index) else {
        return Err(CliError::usage(format!("{name} 需要一个值")));
    };
    let value = value.to_string_lossy().to_string();
    if value.trim().is_empty() {
        return Err(CliError::usage(format!("{name} 需要一个值")));
    }
    Ok(value)
}

fn reject_inline(key: &str, inline: &Option<String>) -> CliResult<()> {
    if inline.is_some() {
        Err(CliError::usage(format!("{key} 不接受等号赋值")))
    } else {
        Ok(())
    }
}

fn parse(raw: &[OsString]) -> CliResult<Args> {
    let mut args = Args::default();
    let mut index = 0;
    while index < raw.len() {
        let token = raw[index].to_string_lossy().to_string();
        let (key, inline) = match token.split_once('=') {
            Some((key, value)) => (key.to_string(), Some(value.to_string())),
            None => (token.clone(), None),
        };
        match key.as_str() {
            "--help" | "-h" => {
                reject_inline(&key, &inline)?;
                args.help = true;
            }
            "--version" | "-V" => {
                reject_inline(&key, &inline)?;
                args.version = true;
            }
            "--json" => {
                reject_inline(&key, &inline)?;
                args.json = true;
            }
            "--quiet" | "-q" => {
                reject_inline(&key, &inline)?;
                args.quiet = true;
            }
            "--scan" => {
                reject_inline(&key, &inline)?;
                args.scan = true;
            }
            "--check" => {
                reject_inline(&key, &inline)?;
                args.check = true;
            }
            "--strict" => {
                reject_inline(&key, &inline)?;
                args.strict = true;
            }
            "--preview" => {
                reject_inline(&key, &inline)?;
                args.preview = true;
            }
            "--preset" => {
                args.preset = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--listPresets" | "--list-presets" => {
                reject_inline(&key, &inline)?;
                args.list_presets = true;
            }
            "--build" | "-b" => {
                args.build = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--useConfig" | "--use-config" => {
                args.use_config = Some(PathBuf::from(next_value(raw, &mut index, inline, &key)?));
            }
            "--saveConfig" | "--save-config" => {
                args.save_config = Some(PathBuf::from(next_value(raw, &mut index, inline, &key)?));
            }
            "--out-file" => {
                args.out_file = Some(PathBuf::from(next_value(raw, &mut index, inline, &key)?));
            }
            "--out" | "--out-dir" => {
                args.out_dir = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--name" => {
                args.name = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--icon" => {
                args.icon = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--python" => {
                args.python = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--compiler" => {
                args.compiler = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--extra" => {
                args.extra = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--include-data-dir" => {
                args.include_data_dirs
                    .push(next_value(raw, &mut index, inline, &key)?);
            }
            "--include-data-file" => {
                args.include_data_files
                    .push(next_value(raw, &mut index, inline, &key)?);
            }
            "--include-package" => {
                args.include_packages
                    .push(next_value(raw, &mut index, inline, &key)?);
            }
            "--include-module" => {
                args.include_modules
                    .push(next_value(raw, &mut index, inline, &key)?);
            }
            "--plugin" => {
                args.plugins
                    .push(next_value(raw, &mut index, inline, &key)?);
            }
            "--uac-admin" => {
                reject_inline(&key, &inline)?;
                args.uac_admin = true;
            }
            "--uac-uiaccess" => {
                reject_inline(&key, &inline)?;
                args.uac_uiaccess = true;
            }
            "--company" => {
                args.company = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--product" => {
                args.product = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--file-version" => {
                args.file_version = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--product-version" => {
                args.product_version = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--copyright" => {
                args.copyright = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--jobs" => {
                let value = next_value(raw, &mut index, inline, &key)?;
                let jobs: u32 = value.parse().map_err(|_| {
                    CliError::usage(format!("--jobs 需要 1-128 的整数，收到：{value}"))
                })?;
                if !(1..=128).contains(&jobs) {
                    return Err(CliError::usage(format!(
                        "--jobs 只接受 1-128，收到：{value}"
                    )));
                }
                args.jobs = Some(jobs);
            }
            "--timeout" => {
                let value = next_value(raw, &mut index, inline, &key)?;
                let seconds: u64 = value.parse().map_err(|_| {
                    CliError::usage(format!("--timeout 需要正整数秒数，收到：{value}"))
                })?;
                // 单位是秒；给到几万基本是拿毫秒当秒填了，拦一下比事后查快
                if !(1..=7 * 24 * 3600).contains(&seconds) {
                    return Err(CliError::usage(format!(
                        "--timeout 只接受 1-604800 秒，收到：{value}"
                    )));
                }
                args.timeout = Some(seconds);
            }
            "--no-compression" => {
                reject_inline(&key, &inline)?;
                args.no_compression = true;
            }
            "--lto" => {
                reject_inline(&key, &inline)?;
                args.lto = Some(true);
            }
            "--no-lto" => {
                reject_inline(&key, &inline)?;
                args.lto = Some(false);
            }
            "--onefile" => {
                reject_inline(&key, &inline)?;
                args.onefile = Some(true);
            }
            "--standalone" => {
                reject_inline(&key, &inline)?;
                args.onefile = Some(false);
            }
            "--console" => {
                reject_inline(&key, &inline)?;
                args.console = Some(true);
            }
            "--windowed" | "--no-console" => {
                reject_inline(&key, &inline)?;
                args.console = Some(false);
            }
            "--smoke" => {
                reject_inline(&key, &inline)?;
                args.smoke = Some(true);
            }
            "--no-smoke" => {
                reject_inline(&key, &inline)?;
                args.smoke = Some(false);
            }
            "--degrade" => {
                reject_inline(&key, &inline)?;
                args.degrade = Some(true);
            }
            "--no-degrade" => {
                reject_inline(&key, &inline)?;
                args.degrade = Some(false);
            }
            "--download" => {
                reject_inline(&key, &inline)?;
                args.download = Some(true);
            }
            "--no-download" => {
                reject_inline(&key, &inline)?;
                args.download = Some(false);
            }
            "--progress" => {
                reject_inline(&key, &inline)?;
                args.progress = Some(true);
            }
            "--no-progress" => {
                reject_inline(&key, &inline)?;
                args.progress = Some(false);
            }
            "--ascii-retry" => {
                reject_inline(&key, &inline)?;
                args.ascii_retry = Some(true);
            }
            "--no-ascii-retry" => {
                reject_inline(&key, &inline)?;
                args.ascii_retry = Some(false);
            }
            "--install" => {
                args.install = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--path" => {
                let value = match inline {
                    Some(value) => value,
                    None => match raw.get(index + 1) {
                        Some(next) if !next.to_string_lossy().starts_with('-') => {
                            index += 1;
                            next.to_string_lossy().to_string()
                        }
                        _ => "status".to_string(),
                    },
                };
                let action = value.trim().to_ascii_lowercase();
                if !matches!(action.as_str(), "add" | "remove" | "status") {
                    return Err(CliError::usage(format!(
                        "--path 只支持 add / remove / status，收到：{value}"
                    )));
                }
                args.path = Some(action);
            }
            "--install-dir" => {
                args.install_dir = Some(PathBuf::from(next_value(raw, &mut index, inline, &key)?));
            }
            "--python-ver" => {
                args.python_ver = Some(next_value(raw, &mut index, inline, &key)?);
            }
            "--yes" | "-y" => {
                reject_inline(&key, &inline)?;
                args.yes = true;
            }
            other if other.starts_with('-') => {
                let hint = match spec::suggest(other) {
                    Some(candidate) => format!("，是不是 {candidate}？"),
                    None => String::new(),
                };
                return Err(CliError::usage(format!(
                    "不认识的参数：{other}{hint}（用 --help 看支持哪些）"
                )));
            }
            _ => {
                // 允许 `nuitka-cli app.py` 这种最省事的写法
                if args.build.is_none() {
                    args.build = Some(token);
                } else {
                    return Err(CliError::usage(format!("多余的参数：{token}")));
                }
            }
        }
        index += 1;
    }
    Ok(args)
}

/// 配置文件路径：`--useConfig` 可以给文件，也可以给目录。
fn find_config_file(raw: &Path) -> CliResult<PathBuf> {
    if raw.is_file() {
        return Ok(raw.to_path_buf());
    }
    if !raw.is_dir() {
        return Err(CliError::config(format!(
            "找不到配置文件：{}",
            raw.display()
        )));
    }
    let preferred = raw.join(DEFAULT_CONFIG_NAME);
    if preferred.is_file() {
        return Ok(preferred);
    }
    let mut matches: Vec<PathBuf> = std::fs::read_dir(raw)
        .map_err(|error| CliError::config(format!("读不了目录 {}：{error}", raw.display())))?
        .filter_map(|entry| entry.ok().map(|item| item.path()))
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    matches.sort();
    if matches.len() == 1 {
        return Ok(matches.remove(0));
    }
    if matches.is_empty() {
        return Err(CliError::config(format!(
            "目录里没有配置 JSON：{}（先跑一次 --saveConfig）",
            raw.display()
        )));
    }
    let names: Vec<String> = matches
        .iter()
        .map(|path| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string()
        })
        .collect();
    Err(CliError::config(format!(
        "目录里有多个 JSON，请指明用哪个：{}",
        names.join("、")
    )))
}

/// `--saveConfig` 指向目录时，用脚本名生成一个文件名。
fn save_config_path(raw: &Path, form: &Form) -> PathBuf {
    let text = raw.to_string_lossy().to_string();
    let treat_as_dir = raw.is_dir() || text.ends_with('\\') || text.ends_with('/');
    if treat_as_dir {
        let stem = Path::new(form.script.trim())
            .file_stem()
            .map(|item| item.to_string_lossy().to_string())
            .filter(|item| !item.trim().is_empty())
            .unwrap_or_else(|| "nuitka".to_string());
        return raw.join(format!("{stem}{CONFIG_SUFFIX}"));
    }
    if raw.extension().is_none() {
        return raw.with_extension("json");
    }
    raw.to_path_buf()
}

fn default_python() -> String {
    nuitka::select_python()
        .map(|item| item.path.display().to_string())
        .unwrap_or_default()
}

fn looks_like_path(value: &str) -> bool {
    value.contains('\\') || value.contains('/') || value.ends_with(".exe")
}

/// `--compiler` 只接受选择器；路径写进配置或设置，避免“传了路径却没生效”的假象。
fn normalize_compiler_kind(raw: &str) -> CliResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    match value.as_str() {
        "" | "auto" => Ok(String::new()),
        "msvc" => Ok("msvc".to_string()),
        "gcc" | "mingw" | "winlibs" => Ok("gcc".to_string()),
        _ if value.starts_with("msvc:") => Ok(value),
        _ => Err(CliError::usage(format!(
            "--compiler 只接受 msvc、msvc:<版本>、gcc、auto 或路径，收到：{raw}"
        ))),
    }
}

/// 配置里存的是编译器路径，打包时需要换成 `msvc:14.50` / `gcc` 这种选择器。
fn compiler_kind_for_path(raw: &str) -> Option<String> {
    let path = Path::new(raw.trim());
    if raw.trim().is_empty() || !path.exists() {
        return None;
    }
    for item in scanmsvc::scan() {
        if item.matches_path(path) {
            return Some(format!(
                "msvc:{}.{}",
                item.toolset.major, item.toolset.minor
            ));
        }
    }
    if scangcc::scan().iter().any(|item| item.matches_path(path)) {
        return Some("gcc".to_string());
    }
    None
}

fn resolve(args: &Args) -> CliResult<Effective> {
    let mut form = Form::default();
    let mut python = String::new();
    let mut compiler_path = String::new();
    let mut compiler_kind = String::new();
    let mut warnings = Vec::new();

    // 优先级：默认值 → 预设 → --useConfig → 其余命令行参数
    if let Some(name) = &args.preset {
        let _ = nuitka::presets::seed();
        let imported = nuitka::presets::load(name).map_err(CliError::config)?;
        form = imported.form;
        python = imported.python;
        compiler_path = imported.compiler;
        if !imported.missing.is_empty() {
            warnings.push(format!(
                "预设里有本机找不到的路径：{}（打包前请确认或换路径）",
                imported.missing.join("、")
            ));
        }
    }

    if let Some(raw) = &args.use_config {
        let file = find_config_file(raw)?;
        let imported = config::import_from(&file)
            .map_err(|error| CliError::config(format!("{}：{error}", file.display())))?;
        form = imported.form;
        python = imported.python;
        compiler_path = imported.compiler;
        if !imported.missing.is_empty() {
            warnings.push(format!(
                "配置里有本机找不到的路径：{}（打包前请确认或换路径）",
                imported.missing.join("、")
            ));
        }
    }

    if let Some(value) = &args.python {
        python = value.clone();
    }
    if let Some(value) = &args.compiler {
        if looks_like_path(value) {
            compiler_path = value.clone();
        } else {
            compiler_kind = normalize_compiler_kind(value)?;
        }
    }
    if let Some(value) = &args.build {
        form.script = value.clone();
    }
    if let Some(value) = &args.out_dir {
        form.out_dir = value.clone();
    }
    if let Some(value) = &args.name {
        form.name = value.clone();
    }
    if let Some(value) = &args.icon {
        form.icon = value.clone();
    }
    if let Some(value) = &args.extra {
        form.extra = value.clone();
    }
    if let Some(onefile) = args.onefile {
        form.mode = if onefile { "onefile" } else { "standalone" }.to_string();
    }
    if let Some(console) = args.console {
        form.console = if console { "force" } else { "disable" }.to_string();
    }
    if let Some(value) = args.smoke {
        form.smoke = value;
    }
    if let Some(value) = args.degrade {
        form.degrade = value;
    }
    if let Some(value) = args.download {
        form.download = value;
    }
    if let Some(value) = args.progress {
        form.progress = value;
    }
    if let Some(value) = args.ascii_retry {
        form.ascii_retry = value;
    }
    form.plugins.extend(args.plugins.iter().cloned());
    form.include_packages
        .extend(args.include_packages.iter().cloned());
    form.include_modules
        .extend(args.include_modules.iter().cloned());
    form.include_data_dirs
        .extend(args.include_data_dirs.iter().cloned());
    form.include_data_files
        .extend(args.include_data_files.iter().cloned());
    form.uac_admin = form.uac_admin || args.uac_admin;
    form.uac_uiaccess = form.uac_uiaccess || args.uac_uiaccess;
    if let Some(value) = &args.company {
        form.company_name = value.clone();
    }
    if let Some(value) = &args.product {
        form.product_name = value.clone();
    }
    if let Some(value) = &args.file_version {
        form.file_version = value.clone();
    }
    if let Some(value) = &args.product_version {
        form.product_version = value.clone();
    }
    if let Some(value) = &args.copyright {
        form.copyright = value.clone();
    }
    if let Some(jobs) = args.jobs {
        form.jobs = jobs;
    }
    if args.no_compression {
        form.no_compression = true;
    }
    if let Some(lto) = args.lto {
        form.lto = if lto { "yes" } else { "no" }.to_string();
    }

    // 配置里的编译器路径优先翻译成选择器；否则沿用设置/检测结果，
    // 不显式指定时 Nuitka 在 Windows 上默认挑 MinGW，往往挑错。
    if compiler_kind.is_empty() && !compiler_path.trim().is_empty() {
        match compiler_kind_for_path(&compiler_path) {
            Some(kind) => compiler_kind = kind,
            None => warnings.push(format!(
                "配置里的编译器路径在本机找不到对应工具链：{compiler_path}（改用自动检测）"
            )),
        }
    }
    if compiler_kind.is_empty() {
        compiler_kind = nuitka::status().compiler_kind;
    }
    if python.trim().is_empty() {
        python = default_python();
    }

    Ok(Effective {
        form,
        python,
        compiler_kind,
        compiler_path,
        warnings,
    })
}

fn request_of(effective: &Effective) -> build::Request {
    let form = &effective.form;
    build::Request {
        python: effective.python.clone(),
        script: form.script.clone(),
        out_dir: form.out_dir.clone(),
        name: form.name.clone(),
        icon: form.icon.clone(),
        onefile: form.mode != "standalone",
        console: form.console == "force",
        show_progress: form.progress,
        download: form.download,
        smoke: form.smoke,
        degrade: form.degrade,
        ascii_retry: form.ascii_retry,
        compiler: effective.compiler_kind.clone(),
        extra: form.extra.clone(),
        plugins: form.plugins.clone(),
        include_packages: form.include_packages.clone(),
        include_modules: form.include_modules.clone(),
        include_data_dirs: form.include_data_dirs.clone(),
        include_data_files: form.include_data_files.clone(),
        uac_admin: form.uac_admin,
        uac_uiaccess: form.uac_uiaccess,
        company_name: form.company_name.clone(),
        product_name: form.product_name.clone(),
        file_version: form.file_version.clone(),
        product_version: form.product_version.clone(),
        copyright: form.copyright.clone(),
        jobs: form.jobs,
        no_compression: form.no_compression,
        lto: form.lto.clone(),
        // 极端模式目前只由 GUI 的目标弹窗驱动；CLI 请求保持普通构建。
        goal: String::new(),
        nofollow_imports: Vec::new(),
        forbidden_python_flags: Vec::new(),
        forbidden_noinclude: Vec::new(),
    }
}

struct Output {
    file: Option<std::fs::File>,
    quiet: bool,
    json: bool,
}

impl Output {
    fn new(raw: Option<&Path>, quiet: bool, json: bool) -> CliResult<Self> {
        let file = match raw {
            Some(path) => {
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    std::fs::create_dir_all(parent).map_err(|error| {
                        CliError::usage(format!("创建输出目录失败：{error}"))
                    })?;
                }
                Some(std::fs::File::create(path).map_err(|error| {
                    CliError::usage(format!("写不了输出文件 {}：{error}", path.display()))
                })?)
            }
            None => None,
        };
        let mut out = Self { file, quiet, json };
        if let Some(file) = &mut out.file {
            // Windows 记事本 / PowerShell 5 默认按 ANSI 读文本，带 BOM 才不会把中文看成乱码
            let _ = file.write_all(&[0xEF, 0xBB, 0xBF]);
        }
        Ok(out)
    }

    fn write_to_file(&mut self, text: &str) {
        if let Some(file) = &mut self.file {
            let _ = writeln!(file, "{text}");
        }
    }

    /// 进度/日志：默认走 stdout；`--json` 时改走 stderr，免得污染结果。
    fn line(&mut self, text: &str) {
        if !self.quiet {
            if self.json {
                eprintln!("{text}");
            } else {
                println!("{text}");
            }
        }
        self.write_to_file(text);
    }

    /// 结果：命令要 stdout 的地方都走这里，不受 `--quiet` 影响。
    fn data(&mut self, text: &str) {
        println!("{text}");
        self.write_to_file(text);
    }

    fn error(&mut self, text: &str) {
        eprintln!("[错误] {text}");
        self.write_to_file(&format!("[错误] {text}"));
    }
}

fn scan_text(report: &Report) -> String {
    let mut out = String::new();
    out.push_str("== Python ==\n");
    out.push_str(&report.python);
    out.push_str("\n\n== Nuitka ==\n");
    out.push_str(&report.nuitka);
    out.push_str("\n\n== 编译器 ==\n");
    out.push_str(&report.compilers);
    out.push_str("\n\n== 依赖组件 ==\n");
    out.push_str(&report.components);
    out.push_str("\n\n== 编译缓存 ==\n");
    out.push_str(&report.cache);
    out.push_str("\n\n== 推荐 ==\n");
    out.push_str(&report.recommendation);
    out.push_str("\n\n== 编译自检 ==\n");
    out.push_str(&report.selfcheck);
    out.push('\n');
    out
}

#[derive(serde::Serialize)]
struct PythonJson {
    path: String,
    version: String,
    implementation: String,
    bits: u8,
    venv: bool,
    source: String,
}

#[derive(serde::Serialize)]
struct NuitkaJson {
    version: String,
    interpreter: String,
    python_version: String,
    supported: Vec<String>,
    partial: Vec<String>,
    unsupported: Vec<String>,
    recommended: Option<String>,
    interpreter_support: String,
}

#[derive(serde::Serialize)]
struct MsvcJson {
    toolset: String,
    install: String,
    host: String,
    path: String,
    sdk: bool,
    env_ready: bool,
    status: String,
}

#[derive(serde::Serialize)]
struct GccJson {
    version: String,
    path: String,
    source: String,
    shadowed: bool,
    status: String,
}

#[derive(serde::Serialize)]
struct ScanJson {
    tool: String,
    schema: u32,
    status: EnvStatus,
    report: Report,
    pythons: Vec<PythonJson>,
    nuitka: Vec<NuitkaJson>,
    msvc: Vec<MsvcJson>,
    gcc: Vec<GccJson>,
}

fn scan_command(args: &Args, out: &mut Output) -> i32 {
    let report = nuitka::report();
    let status = nuitka::status();
    if !args.json {
        out.data(&scan_text(&report));
        return EXIT_OK;
    }

    let pythons = python_discovery::scan(&Policy::default());
    let nuitkas = scannuitka::scan(&pythons);
    let probe = nuitkas
        .first()
        .map(|item| item.python_version)
        .unwrap_or_else(|| python_discovery::PyVersion::new(3, 12, 0));
    let msvcs = scanmsvc::scan();
    let gccs = scangcc::scan();

    let payload = ScanJson {
        tool: "Nuitka++".to_string(),
        schema: 1,
        status,
        report,
        pythons: pythons
            .iter()
            .map(|item| PythonJson {
                path: item.executable.display().to_string(),
                version: item.version.to_string(),
                implementation: item.implementation.clone(),
                bits: item.bits,
                venv: item.is_venv(),
                source: item.source.tag().to_string(),
            })
            .collect(),
        nuitka: nuitkas
            .iter()
            .map(|item| NuitkaJson {
                version: item.version.to_string(),
                interpreter: item.interpreter.display().to_string(),
                python_version: item.python_version.to_string(),
                supported: item.supported.iter().map(ToString::to_string).collect(),
                partial: item.partial.iter().map(ToString::to_string).collect(),
                unsupported: item.unsupported.iter().map(ToString::to_string).collect(),
                recommended: item.recommended.map(|value| value.to_string()),
                interpreter_support: item.interpreter_support().label().to_string(),
            })
            .collect(),
        msvc: msvcs
            .iter()
            .map(|item| MsvcJson {
                toolset: item.toolset.to_string(),
                install: item.install.clone(),
                host: item.host.clone(),
                path: item.path.display().to_string(),
                sdk: item.sdk,
                env_ready: item.env_ready,
                status: item.status(probe).label().to_string(),
            })
            .collect(),
        gcc: gccs
            .iter()
            .map(|item| GccJson {
                version: item.version.to_string(),
                path: item.path.display().to_string(),
                source: item.source.tag().to_string(),
                shadowed: item.shadowed,
                status: item.status().label().to_string(),
            })
            .collect(),
    };
    match serde_json::to_string_pretty(&payload) {
        Ok(text) => {
            out.data(&text);
            EXIT_OK
        }
        Err(error) => {
            out.error(&format!("编码 JSON 失败：{error}"));
            EXIT_USAGE
        }
    }
}

/// `--check` 用退出码说话，脚本直接看退出码就行。
fn check_code(status: &EnvStatus, strict: bool) -> i32 {
    if status.python_path.trim().is_empty() {
        return EXIT_NO_PYTHON;
    }
    if status.nuitka.contains("未找到") {
        return EXIT_NO_NUITKA;
    }
    if !status.ready {
        return EXIT_NO_COMPILER;
    }
    if strict && !status.verified {
        return EXIT_UNVERIFIED;
    }
    EXIT_OK
}

/// 环境缺什么，按 `check_code` 的同一优先级只报第一件：修好它才有意义问下一件。
fn missing_of(status: &EnvStatus) -> Vec<&'static str> {
    if status.python_path.trim().is_empty() {
        return vec!["python"];
    }
    if status.nuitka.contains("未找到") {
        return vec!["nuitka"];
    }
    if !status.ready {
        return vec!["compiler"];
    }
    Vec::new()
}

fn check_command(args: &Args, out: &mut Output) -> i32 {
    let status = nuitka::status();
    let code = check_code(&status, args.strict);
    if args.json {
        let mut payload = serde_json::to_value(&status)
            .unwrap_or_else(|_| serde_json::Value::Object(serde_json::Map::new()));
        if let serde_json::Value::Object(map) = &mut payload {
            map.insert("schema".to_string(), serde_json::json!(spec::SCHEMA));
            map.insert("ok".to_string(), serde_json::json!(code == EXIT_OK));
            map.insert("exit".to_string(), serde_json::json!(code));
            map.insert("missing".to_string(), serde_json::json!(missing_of(&status)));
        }
        match serde_json::to_string_pretty(&payload) {
            Ok(text) => out.data(&text),
            Err(error) => {
                out.error(&format!("编码 JSON 失败：{error}"));
                return EXIT_USAGE;
            }
        }
    } else {
        out.data(&format!(
            "环境：{}（{}）\nPython：{}\nNuitka：{}\n编译器：{}\n提示：{}",
            if status.ready { "就绪" } else { "未就绪" },
            status.level,
            status.python,
            status.nuitka,
            status.compiler,
            status.hint
        ));
    }
    code
}

/// `--install <目标>`：CI 一条命令把环境装好。
///
/// 目前只认 `all`（Python + Nuitka + 编译器一体，已有组件自动跳过）和 `msvc`（单独装 MSVC）。
/// `--install-dir <目录>` 指定安装根目录；不给就用默认私有目录。
/// `--python-ver <3.12>` 指定 Python 小版本；`--yes` 非交互，缺权限直接失败不弹确认。
fn install_command(args: &Args, out: &mut Output) -> i32 {
    let target = args.install.as_deref().unwrap_or("all").trim();
    if target != "all" && target != "msvc" {
        return report_failure(
            out,
            args.json,
            EXIT_USAGE,
            &format!("--install 只支持 all 或 msvc，收到：{target}"),
        );
    }

    // 安装根目录：显式 --install-dir 优先，否则用配置里选过的或默认私有目录。
    let base = match &args.install_dir {
        Some(dir) => dir.clone(),
        None => match crate::nuitka::paths::base() {
            Some(dir) => dir,
            None => {
                return report_failure(out, args.json, EXIT_ENVIRONMENT, "找不到 LOCALAPPDATA，无法确定安装目录");
            }
        },
    };

    // Python 小版本：--python-ver 优先，否则沿用已选/默认。
    let python_line = match &args.python_ver {
        Some(line) => {
            if crate::nuitka::bootstrap::parse_python_line(line).is_none() {
                return report_failure(
                    out,
                    args.json,
                    EXIT_USAGE,
                    &format!("不支持的 Python 版本：{line}（可用 3.11 / 3.12 / 3.13 / 3.14）"),
                );
            }
            line.trim().to_string()
        }
        None => crate::nuitka::bootstrap::selected_python_line(),
    };

    if let Err(error) = std::fs::create_dir_all(&base) {
        return report_failure(
            out,
            args.json,
            EXIT_ENVIRONMENT,
            &format!("创建安装目录失败：{error}"),
        );
    }

    // 显式 --install-dir 是一次性目标（CI 临时目录），不写回全局默认；沿用默认/配置时才持久化。
    let persist = args.install_dir.is_none();
    match target {
        "msvc" => install_msvc(args, &base, &python_line, out),
        _ => install_all(args, &base, &python_line, persist, out),
    }
}

fn install_all(args: &Args, base: &Path, python_line: &str, persist: bool, out: &mut Output) -> i32 {
    out.line(&format!("安装根目录：{}", base.display()));
    out.line(&format!("目标 Python：{python_line}"));
    let result = crate::nuitka::bootstrap::prepare(base, python_line, persist, |event| {
        match event.kind {
            "download" => out.line(&format!(
                "[下载] {} · {} · {}/{} · {:.1} MB/s",
                event.stage,
                event.detail,
                event.bytes,
                event.total,
                event.speed / 1_048_576.0
            )),
            "log" => out.line(&event.detail),
            _ => out.line(&format!("[{}] {}", event.stage, event.detail)),
        }
    });

    match result {
        Ok(ready) => {
            if args.json {
                let payload = serde_json::json!({
                    "schema": 1,
                    "ok": true,
                    "exit": EXIT_OK,
                    "kind": "install",
                    "target": "all",
                    "nuitka": ready.nuitka,
                    "verified": ready.verified,
                    "detail": ready.detail,
                });
                out.data(&serde_json::to_string_pretty(&payload).unwrap_or_default());
            } else {
                out.data(&format!("环境就绪：Nuitka {} · {}", ready.nuitka, ready.detail));
            }
            EXIT_OK
        }
        Err(error) => report_failure(out, args.json, EXIT_ENVIRONMENT, &format!("环境安装失败：{error}")),
    }
}

fn install_msvc(args: &Args, base: &Path, python_line: &str, out: &mut Output) -> i32 {
    let python = crate::nuitka::bootstrap::parse_python_line(python_line)
        .unwrap_or(python_discovery::PyVersion::new(3, 12, 0));
    out.line(&format!("安装根目录：{}", base.display()));
    out.line("目标：MSVC C++ 生成工具（需要管理员权限）");
    let result = crate::nuitka::msvc_install::install(base, python, |event| {
        match event.kind {
            "download" => out.line(&format!(
                "[下载] {} · {} · {}/{} · {:.1} MB/s",
                event.stage,
                event.detail,
                event.bytes,
                event.total,
                event.speed / 1_048_576.0
            )),
            "log" => out.line(&event.detail),
            _ => out.line(&format!("[{}] {}", event.stage, event.detail)),
        }
    });

    match result {
        Ok(outcome) => {
            let method = outcome.method;
            let toolset = outcome.toolset;
            let reboot = outcome.need_reboot;
            if args.json {
                let payload = serde_json::json!({
                    "schema": 1,
                    "ok": true,
                    "exit": EXIT_OK,
                    "kind": "install",
                    "target": "msvc",
                    "method": method,
                    "toolset": toolset,
                    "need_reboot": reboot,
                });
                out.data(&serde_json::to_string_pretty(&payload).unwrap_or_default());
            } else {
                out.data(&format!(
                    "MSVC 安装完成：{method} · 工具集 {}{}",
                    if toolset.is_empty() { "未扫到" } else { &toolset },
                    if reboot { "（需重启生效）" } else { "" }
                ));
            }
            EXIT_OK
        }
        Err(error) => {
            let prefix = if args.yes { "非交互模式下安装失败" } else { "MSVC 安装失败" };
            report_failure(out, args.json, EXIT_ENVIRONMENT, &format!("{prefix}：{error}"))
        }
    }
}

/// `--path`：把 exe 目录写进 HKCU\Environment 的 Path，用户在任意终端能直接敲 `nuitka-rs`。
/// 只动当前用户，不碰系统 PATH、不要管理员；`--path remove` 原样撤回。
fn path_command(args: &Args, out: &mut Output) -> i32 {
    let action = args.path.as_deref().unwrap_or("status");
    let Some(dir) = config::program_dir() else {
        return report_failure(out, args.json, EXIT_ENVIRONMENT, "定位不到程序目录");
    };
    let result = match action {
        "add" => nuitka::path_env::add(&dir),
        "remove" => nuitka::path_env::remove(&dir),
        _ => nuitka::path_env::status(&dir),
    };
    let status = match result {
        Ok(status) => status,
        Err(error) => return report_failure(out, args.json, EXIT_ENVIRONMENT, &error),
    };

    if args.json {
        let payload = serde_json::json!({
            "tool": spec::TOOL,
            "schema": spec::SCHEMA,
            "ok": true,
            "exit": EXIT_OK,
            "kind": "path",
            "action": action,
            "dir": status.dir,
            "registered": status.registered,
            "changed": status.changed,
            "expand": status.expand,
            "entries": status.entries,
            "length": status.length,
            "note": "改完 PATH 要新开一个终端才生效",
        });
        out.data(&serde_json::to_string_pretty(&payload).unwrap_or_default());
        return EXIT_OK;
    }

    match action {
        "add" => {
            if status.changed {
                out.data(&format!(
                    "已加入用户 PATH：{}\n新开一个终端就能直接敲 nuitka-rs --check（当前这个窗口不会变）",
                    status.dir
                ));
            } else {
                out.data(&format!("已经在用户 PATH 里，没有重复添加：{}", status.dir));
            }
        }
        "remove" => {
            if status.changed {
                out.data(&format!(
                    "已从用户 PATH 移除：{}\n新开的终端才会变回去",
                    status.dir
                ));
            } else {
                out.data(&format!("本来就不在用户 PATH 里：{}", status.dir));
            }
        }
        _ => {
            if status.registered {
                out.data(&format!(
                    "命令行入口：已加入（{}）\nPATH 里现在 {} 条，共 {} 个字符",
                    status.dir, status.entries, status.length
                ));
            } else {
                out.data(&format!(
                    "命令行入口：未加入\n不想每次敲 .\\nuitka-rs.exe 的话跑一次：nuitka-rs.exe --path add\n目录：{}",
                    status.dir
                ));
            }
        }
    }
    EXIT_OK
}

fn list_presets_command(args: &Args, out: &mut Output) -> i32 {
    if let Err(error) = nuitka::presets::seed() {
        out.line(&format!("[提示] 预设目录初始化失败：{error}"));
    }
    let presets = nuitka::presets::list();
    if args.json {
        let payload = serde_json::json!({
            "tool": spec::TOOL,
            "schema": spec::SCHEMA,
            "ok": true,
            "dir": nuitka::presets::dir_string(),
            "count": presets.len(),
            "presets": presets,
        });
        match serde_json::to_string_pretty(&payload) {
            Ok(text) => out.data(&text),
            Err(error) => {
                out.error(&format!("编码 JSON 失败：{error}"));
                return EXIT_USAGE;
            }
        }
        return EXIT_OK;
    }
    if presets.is_empty() {
        out.data(&format!(
            "还没有可用预设。预设目录：{}",
            nuitka::presets::dir_string()
        ));
        return EXIT_OK;
    }
    out.data(&format!("预设目录：{}", nuitka::presets::dir_string()));
    let width = presets
        .iter()
        .map(|preset| spec::display_width(&preset.title))
        .max()
        .unwrap_or(0);
    for preset in &presets {
        let pad = " ".repeat(width.saturating_sub(spec::display_width(&preset.title)));
        if preset.valid {
            out.data(&format!(
                "  {}{}  {}",
                preset.title, pad, preset.description
            ));
        } else {
            out.data(&format!(
                "  {}{}  [无效] {}",
                preset.title, pad, preset.error
            ));
        }
    }
    out.data("--preset 用中文名或文件名都行；这些 JSON 可以直接改，改坏了删掉会重新生成。");
    EXIT_OK
}

fn describe_form(form: &Form, python: &str, compiler_kind: &str) -> String {
    let mode = if form.mode == "standalone" {
        "单目录"
    } else {
        "单文件"
    };
    let console = if form.console == "force" {
        "显示控制台"
    } else {
        "隐藏控制台"
    };
    format!(
        "脚本：{}\n输出目录：{}\n产物名：{}\n图标：{}\n模式：{mode}（{console}）\n额外参数：{}\n\
         Python：{}\n编译器：{}\n试运行：{}\n自动降级：{}\n自动下载：{}",
        empty_as_dash(&form.script),
        empty_as_dash(&form.out_dir),
        empty_as_dash(&form.name),
        empty_as_dash(&form.icon),
        empty_as_dash(&form.extra),
        empty_as_dash(python),
        empty_as_dash(compiler_kind),
        if form.smoke { "是" } else { "否" },
        if form.degrade { "是" } else { "否" },
        if form.download { "是" } else { "否" }
    )
}

fn empty_as_dash(value: &str) -> &str {
    if value.trim().is_empty() { "—" } else { value }
}

fn save_config(args: &Args, effective: &Effective, out: &mut Output) -> CliResult<PathBuf> {
    let raw = args
        .save_config
        .as_deref()
        .ok_or_else(|| CliError::usage("--saveConfig 需要一个路径"))?;
    let path = save_config_path(raw, &effective.form);
    config::export_to(
        &path,
        &effective.form,
        &effective.python,
        &effective.compiler_path,
    )
    .map_err(CliError::config)?;
    out.line(&format!("[配置] 已保存：{}", path.display()));
    Ok(path)
}

fn config_summary(args: &Args, effective: &Effective, saved: Option<&Path>, out: &mut Output) -> i32 {
    for warning in &effective.warnings {
        out.line(&format!("[提示] {warning}"));
    }
    if args.json {
        let payload = Bundle {
            tool: "Nuitka++".to_string(),
            version: 1,
            saved_unix: String::new(),
            form: effective.form.clone(),
            python: effective.python.clone(),
            compiler: effective.compiler_path.clone(),
        };
        let mut value = serde_json::to_value(&payload)
            .unwrap_or_else(|_| serde_json::Value::Object(serde_json::Map::new()));
        if let Some(path) = saved
            && let serde_json::Value::Object(map) = &mut value
        {
            map.insert(
                "saved_to".to_string(),
                serde_json::json!(path.display().to_string()),
            );
        }
        match serde_json::to_string_pretty(&value) {
            Ok(text) => out.data(&text),
            Err(error) => {
                out.error(&format!("编码 JSON 失败：{error}"));
                return EXIT_USAGE;
            }
        }
    } else {
        out.data(&describe_form(
            &effective.form,
            &effective.python,
            &effective.compiler_kind,
        ));
    }
    EXIT_OK
}

fn report_failure(out: &mut Output, json: bool, code: i32, message: &str) -> i32 {
    out.error(message);
    if json {
        let payload = serde_json::json!({
            "tool": spec::TOOL,
            "schema": spec::SCHEMA,
            "ok": false,
            "exit": code,
            "kind": spec::kind_of(code),
            "error": message,
            "log": log_path(),
        });
        if let Ok(text) = serde_json::to_string_pretty(&payload) {
            out.data(&text);
        }
    }
    code
}

/// `--json` 结果里最多带这么多行、每行最多这么宽。
/// 给 agent 用：够看清「最后炸在哪」，又不至于把几 MB 日志塞进上下文。
const TAIL_LINES: usize = 20;
const TAIL_WIDTH: usize = 400;

/// 把一行塞进「最后 N 行」的环形缓冲。
fn push_tail(tail: &mut VecDeque<String>, line: &str) {
    let cleaned = strip_ansi(line);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return;
    }
    let mut text: String = trimmed.chars().take(TAIL_WIDTH).collect();
    if trimmed.chars().count() > TAIL_WIDTH {
        text.push('…');
    }
    if tail.len() == TAIL_LINES {
        tail.pop_front();
    }
    tail.push_back(text);
}

/// 去掉 ANSI 颜色转义：Nuitka 的警告里带 `\x1b[94m…\x1b[0m`，
/// 原样塞进 JSON 只是噪声，读的人还得自己过滤。
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            // CSI 序列：ESC [ 参数… 终止符（@ 到 ~ 之间的一个字符）
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

/// 完整日志的路径：结果里带上，需要细节就让调用方去读文件。
fn log_path() -> String {
    nuitka::log::path()
        .map(|path| path.display().to_string())
        .unwrap_or_default()
}

fn build_command(args: &Args, effective: &Effective, out: &mut Output) -> i32 {
    for warning in &effective.warnings {
        out.line(&format!("[提示] {warning}"));
    }

    let mut request = request_of(effective);
    if request.python.trim().is_empty() {
        request.python = default_python();
    }
    if request.script.trim().is_empty() {
        return report_failure(
            out,
            args.json,
            EXIT_USAGE,
            "没有要打包的脚本：用 --build <脚本.py> 或在配置里填 script",
        );
    }

    if args.preview {
        let command = build::command_line(&request);
        if args.json {
            let payload = serde_json::json!({
                "tool": spec::TOOL,
                "schema": spec::SCHEMA,
                "ok": true,
                "exit": EXIT_OK,
                "kind": "preview",
                "script": request.script,
                "out_dir": request.out_dir,
                "onefile": request.onefile,
                "console": request.console,
                "compiler": request.compiler,
                "command": command,
            });
            match serde_json::to_string_pretty(&payload) {
                Ok(text) => out.data(&text),
                Err(error) => return report_failure(out, false, EXIT_USAGE, &error.to_string()),
            }
        } else {
            out.data(&command);
        }
        return EXIT_OK;
    }

    if request.python.trim().is_empty() {
        return report_failure(
            out,
            args.json,
            EXIT_NO_PYTHON,
            "没有找到可用的 Python，请先用图形界面准备环境，或用 --python 指定",
        );
    }

    out.line(&format!("[打包] {} 开始", request.script));
    // 结果里只带最后几行：完整的 Nuitka 日志在文件里，agent 的上下文塞不下几 MB 输出
    let mut tail: VecDeque<String> = VecDeque::new();
    let result = build::run_with_timeout(
        &request,
        args.timeout.map(Duration::from_secs),
        |line| {
            push_tail(&mut tail, line);
            out.line(line);
        },
    );
    match result {
        Ok(outcome) => {
            let code = match outcome.kind {
                build::OutcomeKind::Success => EXIT_OK,
                build::OutcomeKind::Cancelled => EXIT_CANCELLED,
                build::OutcomeKind::Timeout => EXIT_TIMEOUT,
                build::OutcomeKind::CompileFailed => EXIT_BUILD_FAILED,
                build::OutcomeKind::SmokeMissing | build::OutcomeKind::SmokeCrashed => EXIT_SMOKE_FAILED,
                build::OutcomeKind::NoProduct => EXIT_NO_PRODUCT,
            };
            if args.json {
                let payload = serde_json::json!({
                    "schema": 1,
                    "ok": outcome.ok,
                    "exit": code,
                    "kind": outcome.kind,
                    "target": outcome.target,
                    "seconds": outcome.seconds,
                    "detail": outcome.detail,
                    "notices": outcome.notices,
                    "escaped_to": outcome.escaped_to,
                    "log": log_path(),
                    "tail": tail,
                });
                match serde_json::to_string_pretty(&payload) {
                    Ok(text) => out.data(&text),
                    Err(error) => {
                        out.error(&format!("编码 JSON 失败：{error}"));
                        return EXIT_BUILD_FAILED;
                    }
                }
            } else {
                if outcome.ok {
                    out.data(&format!(
                        "打包完成：{}（{} 秒）",
                        outcome.target, outcome.seconds
                    ));
                } else {
                    out.error(&outcome.detail);
                }
                for notice in &outcome.notices {
                    out.line(&format!("[提示] {notice}"));
                }
            }
            code
        }
        Err(error) => {
            let code = match &error {
                build::BuildError::ScriptMissing(_) => EXIT_SCRIPT_MISSING,
                build::BuildError::PythonMissing(_) => EXIT_PYTHON_MISSING,
                build::BuildError::IconMissing(_) => EXIT_ICON_MISSING,
                build::BuildError::IconNotIco(_) => EXIT_ICON_NOT_ICO,
                build::BuildError::OutDirCreate(_) => EXIT_OUT_DIR_CREATE,
                build::BuildError::Busy(_) => EXIT_BUSY,
                build::BuildError::Environment(_) => EXIT_ENVIRONMENT,
            };
            report_failure(out, args.json, code, error.message())
        }
    }
}

/// 被外部程序（CI、DSH 插件）用「新建控制台」的方式拉起来时，这个控制台里只有我们自己：
/// 直接藏掉窗口，别让人看见一个黑框一闪而过。从用户终端里跑时控制台里还挂着
/// powershell，`GetConsoleProcessList` 返回 2 以上，这里就什么都不做。
#[cfg(windows)]
fn hide_own_console() {
    use windows::Win32::System::Console::{GetConsoleProcessList, GetConsoleWindow};
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
    unsafe {
        let mut pids = [0u32; 4];
        if GetConsoleProcessList(&mut pids) != 1 {
            return;
        }
        let window = GetConsoleWindow();
        if !window.is_invalid() {
            let _ = ShowWindow(window, SW_HIDE);
        }
    }
}

#[cfg(not(windows))]
fn hide_own_console() {}

/// Ctrl+C 以前是直接掀桌子：进程立刻结束，Nuitka 和 cl.exe 留在后台继续编译。
/// 现在先看有没有打包在跑，有就杀掉进程树、让主流程照常收尾并返回 21。
#[cfg(windows)]
unsafe extern "system" fn on_console_interrupt(event: u32) -> windows::core::BOOL {
    use windows::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT};
    use windows::core::BOOL;
    if (event == CTRL_C_EVENT || event == CTRL_BREAK_EVENT)
        && build::running_now()
        && build::cancel().is_ok()
    {
        return BOOL(1);
    }
    // 没有任务在跑（或取消失败）：交回默认行为，Ctrl+C 该退就退
    BOOL(0)
}

#[cfg(windows)]
fn install_interrupt_handler() {
    use windows::Win32::System::Console::SetConsoleCtrlHandler;
    unsafe {
        // 装不上也不致命：退回系统默认，子进程还有 Job 对象兜底
        let _ = SetConsoleCtrlHandler(Some(on_console_interrupt), true);
    }
}

#[cfg(not(windows))]
fn install_interrupt_handler() {}

/// 真正跑一条命令。返回进程退出码。
pub fn run(raw: &[OsString]) -> i32 {
    hide_own_console();
    install_interrupt_handler();

    let args = match parse(raw) {
        Ok(args) => args,
        Err(error) => return fail_parse(raw, &error),
    };

    let mut out = match Output::new(args.out_file.as_deref(), args.quiet, args.json) {
        Ok(out) => out,
        Err(error) => {
            eprintln!("[错误] {}", error.message);
            return error.code;
        }
    };

    if args.help {
        if args.json {
            out.data(&spec::help_json_text());
        } else {
            out.data(&spec::help_text());
        }
        return EXIT_OK;
    }
    if args.version {
        if args.json {
            out.data(&spec::version_json_text());
        } else {
            out.data(&format!(
                "Nuitka++ {}（{} {}）",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            ));
        }
        return EXIT_OK;
    }
    if args.scan {
        return scan_command(&args, &mut out);
    }
    if args.check {
        return check_command(&args, &mut out);
    }
    if args.list_presets {
        return list_presets_command(&args, &mut out);
    }
    if args.install.is_some() {
        return install_command(&args, &mut out);
    }
    if args.path.is_some() {
        return path_command(&args, &mut out);
    }

    let needs_config = args.use_config.is_some()
        || args.save_config.is_some()
        || args.build.is_some()
        || args.preset.is_some()
        || args.preview;
    if !needs_config {
        if args.json {
            let payload = serde_json::json!({
                "tool": spec::TOOL,
                "schema": spec::SCHEMA,
                "ok": false,
                "exit": EXIT_USAGE,
                "error": "没有指定命令",
                "hint": "用 --help 看命令，用 --help --json 取参数清单",
            });
            out.data(&serde_json::to_string_pretty(&payload).unwrap_or_default());
        } else {
            out.data(&spec::help_text());
        }
        return EXIT_USAGE;
    }

    let effective = match resolve(&args) {
        Ok(effective) => effective,
        Err(error) => return report_failure(&mut out, args.json, error.code, &error.message),
    };

    let mut saved: Option<PathBuf> = None;
    if args.save_config.is_some() {
        match save_config(&args, &effective, &mut out) {
            Ok(path) => saved = Some(path),
            Err(error) => return report_failure(&mut out, args.json, error.code, &error.message),
        }
    }

    if args.build.is_some() || args.preview {
        return build_command(&args, &effective, &mut out);
    }
    config_summary(&args, &effective, saved.as_deref(), &mut out)
}

/// `--json` 时用法错误也要吐 JSON：调用方（CI、插件）不该为「参数写错」多写一条文本解析。
fn wants_json(raw: &[OsString]) -> bool {
    raw.iter().any(|arg| arg.to_string_lossy() == "--json")
}

fn fail_parse(raw: &[OsString], error: &CliError) -> i32 {
    if wants_json(raw) {
        let payload = serde_json::json!({
            "tool": spec::TOOL,
            "schema": spec::SCHEMA,
            "ok": false,
            "exit": error.code,
            "error": error.message,
            "hint": "用 --help --json 取参数清单",
        });
        if let Ok(text) = serde_json::to_string_pretty(&payload) {
            println!("{text}");
        }
    }
    eprintln!("[错误] {}", error.message);
    eprintln!("用 --help 查看用法。");
    error.code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args_of(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn only_dash_arguments_switch_to_cli_mode() {
        assert!(!looks_like_cli(&[]));
        assert!(!looks_like_cli(&args_of(&["app.py"])));
        assert!(looks_like_cli(&args_of(&["--scan"])));
        assert!(looks_like_cli(&args_of(&["--build", "app.py"])));
    }

    #[test]
    fn parses_the_batch_workflow() {
        let args = parse(&args_of(&[
            "--useConfig",
            "配置.json",
            "--build",
            "app.py",
            "--out",
            "dist",
            "--onefile",
            "--windowed",
            "--json",
        ]))
        .expect("解析");
        assert_eq!(args.use_config, Some(PathBuf::from("配置.json")));
        assert_eq!(args.build.as_deref(), Some("app.py"));
        assert_eq!(args.out_dir.as_deref(), Some("dist"));
        assert_eq!(args.onefile, Some(true));
        assert_eq!(args.console, Some(false));
        assert!(args.json);
    }

    #[test]
    fn accepts_equals_and_camel_case_aliases() {
        let args =
            parse(&args_of(&["--saveConfig=cfg.json", "--useConfig=cfg.json"])).expect("解析");
        assert_eq!(args.save_config, Some(PathBuf::from("cfg.json")));
        assert_eq!(args.use_config, Some(PathBuf::from("cfg.json")));
    }

    #[test]
    fn positional_script_is_accepted() {
        let args = parse(&args_of(&["app.py", "--onefile"])).expect("解析");
        assert_eq!(args.build.as_deref(), Some("app.py"));
    }

    #[test]
    fn unknown_flag_and_missing_value_are_usage_errors() {
        let unknown = parse(&args_of(&["--whatever"])).expect_err("要报错");
        assert_eq!(unknown.code, EXIT_USAGE);
        let missing = parse(&args_of(&["--build"])).expect_err("要报错");
        assert_eq!(missing.code, EXIT_USAGE);
        let empty = parse(&args_of(&["--out="])).expect_err("要报错");
        assert_eq!(empty.code, EXIT_USAGE);
    }

    #[test]
    fn parses_timeout_in_seconds() {
        let args = parse(&args_of(&["--build", "app.py", "--timeout", "600"])).expect("解析");
        assert_eq!(args.timeout, Some(600));
        // 0 / 负数 / 拿毫秒当秒填，都按用法错误处理
        for bad in ["0", "-5", "abc", "99999999"] {
            let error = parse(&args_of(&["--build", "app.py", "--timeout", bad]))
                .expect_err("要报错");
            assert_eq!(error.code, EXIT_USAGE, "--timeout {bad}");
        }
    }

    #[test]
    fn tail_keeps_only_the_last_lines_and_trims_width() {
        let mut tail = VecDeque::new();
        for index in 0..TAIL_LINES + 10 {
            push_tail(&mut tail, &format!("line {index}"));
        }
        assert_eq!(tail.len(), TAIL_LINES);
        assert_eq!(tail.front().map(String::as_str), Some("line 10"));

        push_tail(&mut tail, &"x".repeat(TAIL_WIDTH + 50));
        let last = tail.back().expect("最后一行");
        assert!(last.chars().count() <= TAIL_WIDTH + 1, "每行要截断");
        assert!(last.ends_with('…'));

        let before = tail.len();
        push_tail(&mut tail, "   ");
        assert_eq!(tail.len(), before, "空行不占位置");
    }

    #[test]
    fn parses_presets() {
        let args = parse(&args_of(&["--preset", "console-tool", "--listPresets"])).expect("解析");
        assert_eq!(args.preset.as_deref(), Some("console-tool"));
        assert!(args.list_presets);
    }

    #[test]
    fn parses_advanced_options() {
        let args = parse(&args_of(&[
            "--plugin",
            "pyside6",
            "--plugin",
            "tk-inter",
            "--include-data-dir",
            "assets=assets",
            "--include-data-file",
            "a.txt=docs/a.txt",
            "--include-package",
            "mypkg",
            "--include-module",
            "mypkg.extra",
            "--uac-admin",
            "--uac-uiaccess",
            "--company",
            "示例公司",
            "--product",
            "示例产品",
            "--file-version",
            "1.2.3.4",
            "--product-version",
            "1.2.3.4",
            "--copyright",
            "© 2026",
            "--jobs",
            "8",
            "--no-compression",
            "--lto",
        ]))
        .expect("解析");
        assert_eq!(args.plugins, vec!["pyside6", "tk-inter"]);
        assert_eq!(args.include_data_dirs, vec!["assets=assets"]);
        assert_eq!(args.include_data_files, vec!["a.txt=docs/a.txt"]);
        assert_eq!(args.include_packages, vec!["mypkg"]);
        assert_eq!(args.include_modules, vec!["mypkg.extra"]);
        assert!(args.uac_admin && args.uac_uiaccess);
        assert_eq!(args.company.as_deref(), Some("示例公司"));
        assert_eq!(args.product.as_deref(), Some("示例产品"));
        assert_eq!(args.file_version.as_deref(), Some("1.2.3.4"));
        assert_eq!(args.product_version.as_deref(), Some("1.2.3.4"));
        assert_eq!(args.copyright.as_deref(), Some("© 2026"));
        assert_eq!(args.jobs, Some(8));
        assert!(args.no_compression);
        assert_eq!(args.lto, Some(true));
    }

    #[test]
    fn jobs_must_be_in_range() {
        assert_eq!(
            parse(&args_of(&["--jobs", "0"])).expect_err("0 不行").code,
            EXIT_USAGE
        );
        assert_eq!(
            parse(&args_of(&["--jobs", "129"]))
                .expect_err("太大不行")
                .code,
            EXIT_USAGE
        );
        assert_eq!(
            parse(&args_of(&["--jobs", "abc"]))
                .expect_err("非数字不行")
                .code,
            EXIT_USAGE
        );
    }

    #[test]
    fn advanced_options_reach_the_build_request() {
        let form = Form {
            plugins: vec!["pyside6".to_string()],
            include_packages: vec!["mypkg".to_string()],
            include_modules: vec!["mypkg.extra".to_string()],
            include_data_dirs: vec!["assets=assets".to_string()],
            include_data_files: vec!["a.txt=docs/a.txt".to_string()],
            uac_admin: true,
            uac_uiaccess: true,
            company_name: "示例公司".to_string(),
            product_name: "示例产品".to_string(),
            file_version: "1.2.3.4".to_string(),
            product_version: "1.2.3.4".to_string(),
            copyright: "© 2026".to_string(),
            jobs: 8,
            no_compression: true,
            lto: "yes".to_string(),
            ..Form::default()
        };
        let effective = Effective {
            form,
            python: String::new(),
            compiler_kind: String::new(),
            compiler_path: String::new(),
            warnings: Vec::new(),
        };
        let request = request_of(&effective);
        assert_eq!(request.plugins, vec!["pyside6"]);
        assert_eq!(request.include_packages, vec!["mypkg"]);
        assert_eq!(request.include_modules, vec!["mypkg.extra"]);
        assert_eq!(request.include_data_dirs, vec!["assets=assets"]);
        assert_eq!(request.include_data_files, vec!["a.txt=docs/a.txt"]);
        assert!(request.uac_admin && request.uac_uiaccess);
        assert_eq!(request.company_name, "示例公司");
        assert_eq!(request.product_name, "示例产品");
        assert_eq!(request.file_version, "1.2.3.4");
        assert_eq!(request.product_version, "1.2.3.4");
        assert_eq!(request.copyright, "© 2026");
        assert_eq!(request.jobs, 8);
        assert!(request.no_compression);
        assert_eq!(request.lto, "yes");
    }

    #[test]
    fn copied_plus_command_round_trips_to_the_same_build_request() {
        let original = build::Request {
            python: r"C:\Program Files\Python312\python.exe".to_string(),
            script: r"D:\我的项目\main.py".to_string(),
            out_dir: r"D:\我的项目\out dir".to_string(),
            name: "演示 程序".to_string(),
            icon: r"D:\我的项目\图标.ico".to_string(),
            onefile: false,
            console: true,
            show_progress: false,
            download: false,
            smoke: true,
            degrade: false,
            ascii_retry: true,
            compiler: "msvc:14.50".to_string(),
            extra: r#"--include-data-dir="D:\我的项目\数据 文件=data" --follow-imports"#.to_string(),
            plugins: vec!["pyside6".to_string(), "tk-inter".to_string()],
            include_packages: vec!["mypkg".to_string()],
            include_modules: vec!["mypkg.extra".to_string()],
            include_data_dirs: vec!["assets=assets".to_string()],
            include_data_files: vec!["a.txt=docs/a.txt".to_string()],
            uac_admin: true,
            uac_uiaccess: true,
            company_name: "示例公司".to_string(),
            product_name: "示例产品".to_string(),
            file_version: "1.2.3.4".to_string(),
            product_version: "1.2.3.4".to_string(),
            copyright: "© 2026".to_string(),
            jobs: 8,
            no_compression: true,
            lto: "no".to_string(),
            goal: String::new(),
            nofollow_imports: Vec::new(),
            forbidden_python_flags: Vec::new(),
            forbidden_noinclude: Vec::new(),
        };
        // plus_arguments 就是完整命令去掉 exe 后的参数；喂给真正的 CLI 解析器，再还原成构建请求。
        let words = build::plus_arguments(&original);
        let borrowed: Vec<&str> = words.iter().map(String::as_str).collect();
        let parsed = parse(&args_of(&borrowed)).expect("Nuitka++ 语法应能被自己的 CLI 解析");
        let effective = resolve(&parsed).expect("解析后的配置应可生效");
        let rebuilt = request_of(&effective);
        assert_eq!(rebuilt, original);
    }

    #[test]
    fn save_config_into_a_directory_uses_the_script_name() {
        let dir = std::env::temp_dir().join(format!("nuitka-cli-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建目录");
        let form = Form {
            script: "C:\\demo\\main.py".to_string(),
            ..Form::default()
        };
        assert_eq!(save_config_path(&dir, &form), dir.join("main-配置.json"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn save_config_without_extension_gets_json() {
        let form = Form::default();
        let path = save_config_path(Path::new("我的配置"), &form);
        assert_eq!(path, PathBuf::from("我的配置.json"));
    }

    #[test]
    fn config_file_round_trips_through_export_and_import() {
        let dir = std::env::temp_dir().join(format!("nuitka-cli-round-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建目录");
        let raw = dir.join("cfg");
        let form = Form {
            script: "app.py".to_string(),
            mode: "standalone".to_string(),
            ..Form::default()
        };
        let effective = Effective {
            form: form.clone(),
            python: "C:\\py\\python.exe".to_string(),
            compiler_kind: "msvc:14.50".to_string(),
            compiler_path: "C:\\VS\\2022".to_string(),
            warnings: Vec::new(),
        };
        let args = Args {
            save_config: Some(raw.clone()),
            ..Args::default()
        };
        let mut out = Output::new(None, true, false).expect("输出");
        let path = save_config(&args, &effective, &mut out).expect("保存");
        assert_eq!(path, dir.join("cfg.json"));
        let file = find_config_file(&dir).expect("找到配置");
        let imported = config::import_from(&file).expect("导入");
        assert_eq!(imported.form.script, "app.py");
        assert_eq!(imported.form.mode, "standalone");
        assert_eq!(imported.python, "C:\\py\\python.exe");
        assert_eq!(imported.compiler, "C:\\VS\\2022");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn compiler_selectors_are_validated() {
        assert_eq!(normalize_compiler_kind("msvc").expect("msvc"), "msvc");
        assert_eq!(normalize_compiler_kind("gcc").expect("gcc"), "gcc");
        assert_eq!(
            normalize_compiler_kind("MSVC:14.50").expect("版本"),
            "msvc:14.50"
        );
        assert_eq!(normalize_compiler_kind("auto").expect("auto"), "");
        assert_eq!(
            normalize_compiler_kind("rubber").expect_err("要报错").code,
            EXIT_USAGE
        );
    }

    #[test]
    fn missing_config_directory_is_a_config_error() {
        let error =
            find_config_file(Path::new("C:\\definitely\\missing\\dir")).expect_err("要报错");
        assert_eq!(error.code, EXIT_CONFIG);
    }

    #[test]
    fn check_codes_follow_the_environment_state() {
        let base = |ready: bool, verified: bool, python: &str, nuitka: &str| EnvStatus {
            ready,
            verified,
            level: "可用".to_string(),
            python: "Python 3.12".to_string(),
            python_path: python.to_string(),
            nuitka: nuitka.to_string(),
            compiler: "MSVC 14.50".to_string(),
            compiler_kind: "msvc:14.50".to_string(),
            hint: String::new(),
        };
        assert_eq!(check_code(&base(false, false, "", ""), false), EXIT_NO_PYTHON);
        assert_eq!(
            check_code(
                &base(false, false, "C:\\py\\python.exe", "未找到 Nuitka"),
                false
            ),
            EXIT_NO_NUITKA
        );
        assert_eq!(
            check_code(&base(false, false, "C:\\py\\python.exe", "Nuitka 4.1"), false),
            EXIT_NO_COMPILER
        );
        assert_eq!(
            check_code(&base(true, false, "C:\\py\\python.exe", "Nuitka 4.1"), false),
            EXIT_OK
        );
        assert_eq!(
            check_code(&base(true, false, "C:\\py\\python.exe", "Nuitka 4.1"), true),
            EXIT_UNVERIFIED
        );
    }

    #[test]
    fn json_usage_errors_stay_machine_readable() {
        assert!(wants_json(&args_of(&["--hlep", "--json"])));
        assert!(!wants_json(&args_of(&["--hlep"])));
        let error = parse(&args_of(&["--hlep"])).expect_err("要报错");
        assert_eq!(error.code, EXIT_USAGE);
        assert!(
            error.message.contains("--help"),
            "拼错的参数要给建议：{}",
            error.message
        );
    }

    #[test]
    fn missing_reports_only_the_first_blocker() {
        let base = |ready: bool, python: &str, nuitka: &str| EnvStatus {
            ready,
            verified: false,
            level: "可用".to_string(),
            python: "Python 3.12".to_string(),
            python_path: python.to_string(),
            nuitka: nuitka.to_string(),
            compiler: "MSVC 14.50".to_string(),
            compiler_kind: "msvc:14.50".to_string(),
            hint: String::new(),
        };
        assert_eq!(missing_of(&base(false, "", "")), vec!["python"]);
        assert_eq!(
            missing_of(&base(false, "C:\\py\\python.exe", "未找到 Nuitka")),
            vec!["nuitka"]
        );
        assert_eq!(
            missing_of(&base(false, "C:\\py\\python.exe", "Nuitka 4.1")),
            vec!["compiler"]
        );
        assert!(missing_of(&base(true, "C:\\py\\python.exe", "Nuitka 4.1")).is_empty());
    }

    #[test]
    fn cli_module_never_touches_the_gui() {
        let source = include_str!("mod.rs");
        let forbidden_gui = ["crate", "::ui"].concat();
        let forbidden_tauri = ["t", "auri::"].concat();
        assert!(
            !source.contains(&forbidden_gui),
            "CLI 不得引用 GUI 模块，入口必须和图形界面分开"
        );
        assert!(!source.contains(&forbidden_tauri), "CLI 不得依赖 Tauri");
    }
}
