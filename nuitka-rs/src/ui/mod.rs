use std::path::PathBuf;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use crate::nuitka;
use crate::nuitka::bootstrap::{
    EnvPlan, PythonOptions, plan, python_options as build_python_options,
};
use crate::nuitka::build;
use crate::nuitka::feedback;
use crate::nuitka::project::{
    CLOSE_FLUSH_EVENT, LoadedProject, ProjectInput, ProjectStore, SaveReceipt,
};
use crate::nuitka::settings::{self as config, Form, Imported, Loaded, Settings};
use crate::nuitka::{EnvStatus, Report};

#[tauri::command]
async fn scan() -> Result<Report, String> {
    tauri::async_runtime::spawn_blocking(nuitka::report)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn env_status() -> Result<EnvStatus, String> {
    tauri::async_runtime::spawn_blocking(nuitka::status)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn pick_dir(window: tauri::WebviewWindow, title: String) -> Option<String> {
    nuitka::dialog::pick_folder(hwnd_of(&window), &title)
}

#[tauri::command]
fn pick_script(window: tauri::WebviewWindow, title: String) -> Option<String> {
    nuitka::dialog::pick_file(hwnd_of(&window), &title, "Python 脚本", "*.py")
}

#[tauri::command]
fn pick_icon(window: tauri::WebviewWindow, title: String) -> Option<String> {
    nuitka::dialog::pick_file(hwnd_of(&window), &title, "图标文件", "*.ico")
}

#[tauri::command]
fn pick_python(window: tauri::WebviewWindow, title: String) -> Option<String> {
    nuitka::dialog::pick_file(hwnd_of(&window), &title, "可执行文件", "*.exe")
}

/// 图形模式里有任意路径型的参数（启动图、用户插件等），需要一个不做类型限制的文件选择器。
#[tauri::command]
fn pick_any_file(window: tauri::WebviewWindow, title: String) -> Option<String> {
    nuitka::dialog::pick_file(hwnd_of(&window), &title, "文件", "*.*")
}

#[tauri::command]
fn read_config() -> Loaded {
    config::load()
}

#[tauri::command]
fn write_settings(payload: Settings) -> Result<(), String> {
    config::save_settings(&payload)
}

#[tauri::command]
fn load_project(store: tauri::State<'_, ProjectStore>) -> LoadedProject {
    store.load()
}

/// 工程写入在阻塞线程里做；同步命令会占用窗口事件循环，慢盘时连关闭都会卡住。
#[tauri::command]
async fn save_project(
    app: AppHandle,
    revision: u64,
    project: ProjectInput,
) -> Result<SaveReceipt, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<ProjectStore>().save(revision, project)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// 前端的最后一次提交已经返回（不论成功、停用还是失败）后，办理真正的窗口关闭。
#[tauri::command]
fn confirm_close(app: AppHandle) {
    let _ = app.state::<ProjectStore>().confirm_close();
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.close();
    }
}

#[tauri::command]
fn presets_list() -> Vec<nuitka::presets::Preset> {
    nuitka::presets::list()
}

#[tauri::command]
fn presets_dir() -> String {
    nuitka::presets::dir_string()
}

#[tauri::command]
fn presets_reset(name: String) -> Result<String, String> {
    nuitka::presets::reset(&name).map(|path| path.display().to_string())
}

/// 套用预设 = 读一份配置，前端拿到的结构和「导入配置」完全一致。
#[tauri::command]
fn preset_load(name: String) -> Result<Imported, String> {
    nuitka::presets::load(&name)
}

/// 把外部 JSON 复制进预设目录，供用户把导出的配置直接变成预设。
#[tauri::command]
fn import_preset(window: tauri::WebviewWindow) -> Result<Option<String>, String> {
    let Some(path) =
        nuitka::dialog::pick_file(hwnd_of(&window), "导入预设", "Nuitka++ 配置", "*.json")
    else {
        return Ok(None);
    };
    nuitka::presets::import_file_from(std::path::Path::new(&path)).map(Some)
}

/// 导出配置：带绝对路径、Python 版本和编译器。
#[tauri::command]
fn export_config(
    window: tauri::WebviewWindow,
    form: Form,
    python: String,
    compiler: String,
) -> Result<Option<String>, String> {
    let stem = std::path::Path::new(&form.script)
        .file_stem()
        .map(|item| item.to_string_lossy().to_string())
        .filter(|item| !item.trim().is_empty())
        .unwrap_or_else(|| "nuitka-rs".to_string());
    let default_name = format!("{stem}-配置.json");
    let Some(path) = nuitka::dialog::pick_save_file(hwnd_of(&window), "导出配置", &default_name)
    else {
        return Ok(None);
    };
    config::export_to(std::path::Path::new(&path), &form, &python, &compiler)?;
    nuitka::log::write(&format!("已导出配置：{path}"));
    Ok(Some(path))
}

/// 导入配置：路径落不到盘的项不拦截，交给前端提示用户重选。
#[tauri::command]
fn import_config(window: tauri::WebviewWindow) -> Result<Option<Imported>, String> {
    let Some(path) = nuitka::dialog::pick_file(hwnd_of(&window), "导入配置", "Nuitka++ 配置", "*.json")
    else {
        return Ok(None);
    };
    let imported = config::import_from(std::path::Path::new(&path))?;
    nuitka::log::write(&format!("已导入配置：{path}"));
    Ok(Some(imported))
}

/// 把窗口句柄交给对话框当宿主，否则对话框会被主窗口盖住。
#[cfg(windows)]
fn hwnd_of(window: &tauri::WebviewWindow) -> isize {
    window
        .hwnd()
        .map(|handle| handle.0 as isize)
        .unwrap_or_default()
}

#[cfg(not(windows))]
fn hwnd_of(_window: &tauri::WebviewWindow) -> isize {
    0
}

#[tauri::command]
async fn export_diagnostics() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| {
        nuitka::diagnostics::export().map(|path| path.display().to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// 「人民的意见」：读一次环境与最近一次打包日志，脱敏后交给界面预览。
#[tauri::command]
async fn feedback_preview(request: feedback::Context) -> Result<feedback::Feedback, String> {
    tauri::async_runtime::spawn_blocking(move || feedback::preview(&request))
        .await
        .map_err(|error| error.to_string())
}

/// 发送反馈：正文落盘 + 拉起系统邮件客户端。客户端没拉起来也算成功，界面会引导手动发信。
#[tauri::command]
async fn send_feedback(request: feedback::Request) -> Result<feedback::Sent, String> {
    tauri::async_runtime::spawn_blocking(move || feedback::send(request))
        .await
        .map_err(|error| error.to_string())?
}

/// 页脚那行「或者直接发送邮件至 …」：只开空信。
#[tauri::command]
fn open_feedback_mail() -> Result<(), String> {
    feedback::open_plain_mail()
}

#[tauri::command]
async fn python_options() -> Result<PythonOptions, String> {
    tauri::async_runtime::spawn_blocking(build_python_options)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn plan_env(base: String, python: String) -> Result<EnvPlan, String> {
    tauri::async_runtime::spawn_blocking(move || {
        plan(std::path::Path::new(&base), &python)
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn prepare_env(app: AppHandle, base: String, python: String) -> Result<EnvStatus, String> {
    let dir = std::path::PathBuf::from(&base);
    let handle = app.clone();
    let python_line = python.clone();

    let prepared = tauri::async_runtime::spawn_blocking(move || {
        nuitka::bootstrap::prepare(&dir, &python_line, true, |event| {
            let _ = handle.emit("env-progress", event);
        })
    })
    .await
    .map_err(|error| error.to_string())?;

    match prepared {
        Ok(ready) => {
            let _ = nuitka::paths::set_python(&python);
            let _ = app.emit(
                "env-progress",
                nuitka::bootstrap::PrepareEvent::stage(
                    "环境准备完成",
                    format!(
                        "Nuitka {} · 自检{}",
                        ready.nuitka,
                        if ready.verified {
                            "通过".to_string()
                        } else {
                            format!("未通过：{}", ready.detail)
                        }
                    ),
                ),
            );
            tauri::async_runtime::spawn_blocking(nuitka::status)
                .await
                .map_err(|error| error.to_string())
        }
        Err(error) => {
            nuitka::log::error(&format!("准备环境失败：{error}"));
            Err(error)
        }
    }
}

/// 装 MSVC 生成工具：无人值守安装，UAC 与许可由系统安装器自己处理。
#[tauri::command]
async fn install_msvc(app: AppHandle, python: String) -> Result<String, String> {
    let handle = app.clone();
    let version = nuitka::bootstrap::parse_python_line(&python)
        .unwrap_or(nuitka::python_discovery::PyVersion::new(3, 13, 0));
    let cache = nuitka::paths::private_root()
        .unwrap_or_else(std::env::temp_dir)
        .join("cache");
    tauri::async_runtime::spawn_blocking(move || {
        nuitka::msvc_install::install(&cache, version, |event| {
            let _ = handle.emit("env-progress", event);
        })
        .map(|outcome| {
            if outcome.need_reboot {
                "安装完成，重启程序后生效。".to_string()
            } else if outcome.toolset.is_empty() {
                "安装完成，但还没扫到工具链，重启程序后重试。".to_string()
            } else {
                format!("安装完成，工具集 {}（{}）", outcome.toolset, outcome.method)
            }
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn preview_command(request: build::Request) -> String {
    build::command_line(&request)
}

/// 同一份请求的 Nuitka++ 写法。exe 用当前正在运行的这个，复制出去可直接执行。
#[tauri::command]
fn preview_plus_command(request: build::Request) -> String {
    let executable = std::env::current_exe()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    build::plus_command_line(&request, &executable)
}

/// 图形模式的参数目录需要知道当前安装的 Nuitka 到底认哪些开关。
///
/// 这里只把 `--help` 原样交给前端解析，不缓存、不联网：版本升级或换解释器后，
/// 下一次进入图形模式拿到的就是新版本的清单。调用可能花几秒，前端会显示加载圈。
#[tauri::command]
async fn nuitka_help(python: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let executable = if python.trim().is_empty() {
            nuitka::select_python()
                .map(|item| item.path)
                .map_err(|_| "还没有可用的 Python，无法读取 Nuitka 参数".to_string())?
        } else {
            PathBuf::from(python.trim())
        };
        if !executable.is_file() {
            return Err(format!("Python 解释器不存在：{}", executable.display()));
        }
        let (success, stdout) = nuitka::python_discovery::run_capture(
            &executable,
            &["-X", "utf8", "-m", "nuitka", "--help"],
            Duration::from_secs(30),
        )
        .ok_or_else(|| "读取 Nuitka 参数超时或启动失败".to_string())?;
        if !success {
            return Err("当前 Python 里运行 Nuitka --help 失败".to_string());
        }
        Ok(String::from_utf8_lossy(&stdout).to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}
/// 单文件打包前先问一句：这个 Python 里有没有 zstandard。
#[tauri::command]
async fn compression_ready(python: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        build::compression_ready(std::path::Path::new(&python))
    })
    .await
    .map_err(|error| error.to_string())
}

/// 缺件时就地补装，不用把整个「准备环境」重跑一遍。
#[tauri::command]
async fn install_compression(python: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        nuitka::bootstrap::install_zstandard(std::path::Path::new(&python), |line| {
            nuitka::log::write(&line);
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

/// 设置页「扫描」：列出本机所有 Python，附带各自装了多少库。
/// 库数少的基本就是纯净解释器，打出来的 exe 最容易缺库，所以单独标出来。
#[derive(serde::Serialize)]
struct PythonOption {
    path: String,
    version: String,
    source: String,
    packages: usize,
    /// Nuitka++ 自己下载的那个：只该用来编译，别指望它带着业务依赖
    managed: bool,
    hint: String,
}

#[tauri::command]
async fn scan_pythons() -> Result<Vec<PythonOption>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let policy = nuitka::python_discovery::Policy::default();
        let mut list: Vec<PythonOption> = nuitka::python_discovery::scan(&policy)
            .into_iter()
            .map(|python| {
                let packages = nuitka::deps::package_count(&python.executable);
                let managed = nuitka::deps::managed_python(&python.executable);
                let hint = if managed {
                    "Nuitka++ 自行下载，仅用于编译，不推荐用来打包带依赖的项目".to_string()
                } else if packages == 0 {
                    "一个第三方库都没有，打包带依赖的项目会缺库".to_string()
                } else {
                    String::new()
                };
                PythonOption {
                    path: python.executable.display().to_string(),
                    version: python.version.to_string(),
                    source: python.source.tag().to_string(),
                    packages,
                    managed,
                    hint,
                }
            })
            .collect();
        // 库多的排前面：用户通常就是用这个开发环境跑的脚本
        list.sort_by_key(|item| std::cmp::Reverse(item.packages));
        list
    })
    .await
    .map_err(|error| error.to_string())
}

/// 检查更新：读取仓库根目录的 versions.json（Gitee → GitHub，都失败时返回错误）。
#[tauri::command]
async fn check_updates() -> Result<nuitka::update::UpdateCheck, String> {
    tauri::async_runtime::spawn_blocking(nuitka::update::check)
        .await
        .map_err(|error| error.to_string())?
}

/// 启动打包。缺库这件事不再靠静态检查预判（按名字猜容易猜错，代价是让人去装不存在的包），
/// 而是由 `build::run` 在产物生成后试运行一次，真缺库了再顺着报错指回 Python 环境。
#[derive(serde::Deserialize)]
struct ForbiddenAcceptPayload {
    agreement_version: u32,
    confirmation: String,
}

#[tauri::command]
fn forbidden_state() -> nuitka::extreme::AckState {
    nuitka::extreme::state()
}

#[tauri::command]
fn forbidden_accept(payload: ForbiddenAcceptPayload) -> Result<nuitka::extreme::AckState, String> {
    nuitka::extreme::accept(payload.agreement_version, &payload.confirmation)
}

#[tauri::command]
fn forbidden_forget() -> Result<(), String> {
    nuitka::extreme::forget()
}

#[tauri::command]
async fn start_build(app: AppHandle, request: build::Request) -> Result<build::Outcome, String> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut tracker = build::Tracker::default();
        build::run(&request, |line| {
            // 界面不显示日志，但完整输出要落盘，出错时让用户去看
            nuitka::log::write(line);
            if let Some(progress) = tracker.feed(line) {
                let _ = handle.emit("build-progress", progress);
            }
        })
        .map_err(|error| error.message().to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn open_log() -> Result<(), String> {
    let path = nuitka::log::path().ok_or_else(|| "找不到日志文件位置".to_string())?;
    if !path.is_file() {
        return Err(format!("日志文件还没有生成：{}", path.display()));
    }
    crate::util::command("explorer.exe")
        .arg(format!("/select,{}", path.display()))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("无法打开日志：{error}"))
}

#[tauri::command]
fn cancel_build() -> Result<(), String> {
    build::cancel()
}

#[tauri::command]
fn open_path(window: tauri::WebviewWindow, path: String) -> Result<(), String> {
    let dir = std::path::Path::new(path.trim());
    if !dir.exists() {
        return Err(format!("目录不存在：{}", dir.display()));
    }
    open_directory(hwnd_of(&window), dir)
}

/// 让系统 Shell 打开目录。相比直接拉 `explorer.exe` 子进程，ShellExecute 会交给
/// 当前桌面会话的文件管理器处理，并把窗口带到前台；失败也能返回明确原因。
fn open_directory(owner: isize, dir: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::HSTRING;

        let operation = HSTRING::from("open");
        let target = HSTRING::from(dir.to_string_lossy().as_ref());
        // SAFETY: 两个 HSTRING 在调用期间都有效，ShellExecuteW 只读取它们。
        let result = unsafe {
            ShellExecuteW(
                Some(HWND(owner as *mut core::ffi::c_void)),
                &operation,
                &target,
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        let code = result.0 as isize;
        if code > 32 {
            return Ok(());
        }

        // 某些精简系统上 ShellExecute 没有可用的默认文件管理器，退回旧实现再试一次。
        // 显式断开标准流：从没有控制台的宿主启动时，继承的失效句柄会让 CreateProcess
        // 以 ERROR_NOT_SUPPORTED 拒绝启动（os error 50）。
        let fallback = crate::util::command("explorer.exe")
            .arg(dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        match fallback {
            Ok(_) => Ok(()),
            Err(error) => Err(format!(
                "系统没有打开文件管理器（ShellExecute 返回 {code}：{error}）"
            )),
        }
    }

    #[cfg(not(windows))]
    {
        let _ = owner;
        crate::util::command("xdg-open")
            .arg(dir)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("无法打开目录：{error}"))
    }
}

/// 「关于」里的官网入口。这个命令本质上是替用户开浏览器，
/// 所以只认项目自己的站点：不设白名单就等于留了个任意 URL 启动器。
const SITES: &[&str] = &[
    "https://www.nulnstudio.com/",
    "https://github.com/Nuln-Studio/",
    "https://gitee.com/nuln-studio/",
    // 图形模式的参数说明页只允许跳到 Nuitka 官方文档，不放开任意地址
    "https://nuitka.net/user-documentation/",
];

#[tauri::command]
fn open_url(window: tauri::WebviewWindow, url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !SITES.iter().any(|prefix| trimmed.starts_with(prefix)) {
        return Err(format!("这个链接不在白名单里：{trimmed}"));
    }
    open_link(hwnd_of(&window), trimmed)
}

/// 让系统 Shell 打开网页。和文件管理器一样，优先走 ShellExecute，由系统决定用哪个
/// 浏览器并把窗口带到前台；直接拉 `rundll32` 子进程在某些环境下会被 CreateProcess
/// 以 ERROR_NOT_SUPPORTED 拒绝，所以只保留为兜底。
fn open_link(owner: isize, url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::HSTRING;

        let operation = HSTRING::from("open");
        let target = HSTRING::from(url);
        // SAFETY: 两个 HSTRING 在调用期间都有效，ShellExecuteW 只读取它们。
        let result = unsafe {
            ShellExecuteW(
                Some(HWND(owner as *mut core::ffi::c_void)),
                &operation,
                &target,
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        let code = result.0 as isize;
        if code > 32 {
            return Ok(());
        }

        // 交给 url.dll 而不是 `cmd /c start`：后者会把 URL 里的 & 当成命令分隔符。
        // 同样断开标准流，避免继承失效句柄导致 os error 50。
        crate::util::command("rundll32.exe")
            .arg("url.dll,FileProtocolHandler")
            .arg(url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("打不开链接（ShellExecute 返回 {code}：{error}）"))
    }

    #[cfg(not(windows))]
    {
        let _ = owner;
        crate::util::command("xdg-open")
            .arg(url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("打不开链接：{error}"))
    }
}

/// 读回用户选的 `.ico`，编码成 data URI 给界面画预览。
///
/// 意图上只服务预览：限 1 MB、必须是 `.ico`，不做通用文件读取。
#[tauri::command]
fn icon_preview(path: String) -> Result<String, String> {
    let file = std::path::Path::new(path.trim());
    if !file.is_file() {
        return Err(format!("图标文件不存在：{}", file.display()));
    }
    let is_ico = file
        .extension()
        .map(|ext| ext.to_string_lossy().eq_ignore_ascii_case("ico"))
        .unwrap_or(false);
    if !is_ico {
        return Err(format!("图标必须是 .ico 文件：{}", file.display()));
    }
    let size = std::fs::metadata(file)
        .map_err(|error| format!("读不到图标信息：{error}"))?
        .len();
    if size > 1024 * 1024 {
        return Err("图标文件超过 1 MB，不像是 .ico".to_string());
    }
    let bytes = std::fs::read(file).map_err(|error| format!("读取图标失败：{error}"))?;
    Ok(crate::util::base64(&bytes))
}

#[tauri::command]
fn enter_main(window: tauri::Window) -> Result<(), String> {
    window
        .set_resizable(true)
        .map_err(|error| error.to_string())?;
    window
        .set_size(tauri::LogicalSize::new(1080.0, 760.0))
        .map_err(|error| error.to_string())?;
    let _ = window.center();
    Ok(())
}

/// 图形模式要摆下三栏，标准模式那套 1080×760 太挤。模式选择仍在小窗里，选完再换尺寸。
#[tauri::command]
fn enter_graph(window: tauri::Window) -> Result<(), String> {
    window
        .set_resizable(true)
        .map_err(|error| error.to_string())?;
    let _ = window.set_min_size(Some(tauri::LogicalSize::new(1080.0, 680.0)));
    window
        .set_size(tauri::LogicalSize::new(1260.0, 800.0))
        .map_err(|error| error.to_string())?;
    let _ = window.center();
    Ok(())
}

/// GUI 模式下没有控制台，panic 默认什么都看不到，至少留条记录到日志里。
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        nuitka::log::error(&format!("未处理的 panic：{info}"));
    }));
}

/// 图形模式不需要控制台。程序是 console 子系统（为了让脚本能等它、拿退出码），
/// 双击打开时系统会先建一个黑框，这里第一件事就是把它关掉。
fn detach_console() {
    #[cfg(windows)]
    unsafe {
        let _ = windows::Win32::System::Console::FreeConsole();
    }
}

/// 关闭前只做一件事：让渲染进程把已经发生的修改交给后端并等到写入返回。
/// 实时保存仍是主路径；渲染进程卡死时超时放行，磁盘上的完整快照保持可用。
fn handle_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if window.label() != "main" {
        return;
    }
    let tauri::WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let app = window.app_handle();
    match app.state::<ProjectStore>().request_close() {
        nuitka::project::CloseDecision::Allow => {}
        nuitka::project::CloseDecision::Wait => api.prevent_close(),
        nuitka::project::CloseDecision::Flush => {
            api.prevent_close();
            if let Err(error) = window.emit(CLOSE_FLUSH_EVENT, ()) {
                nuitka::log::error(&format!("请求前端提交最后一次工程修改失败：{error}"));
                if app.state::<ProjectStore>().timeout_allow_close()
                    && let Some(main) = app.get_webview_window("main")
                {
                    let _ = main.close();
                }
                return;
            }
            let timeout_app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1800));
                if timeout_app.state::<ProjectStore>().timeout_allow_close()
                    && let Some(main) = timeout_app.get_webview_window("main")
                {
                    let _ = main.close();
                }
            });
        }
    }
}

pub fn run() {
    detach_console();
    install_panic_hook();

    if !nuitka::instance::acquire() {
        nuitka::instance::notify_already_running();
        return;
    }

    // 首次运行把内置预设写到 exe 同目录；只补缺的，不覆盖用户改过的
    if let Err(error) = nuitka::presets::seed() {
        nuitka::log::error(&format!("补齐预设失败：{error}"));
    }

    tauri::Builder::default()
        .manage(ProjectStore::open(
            nuitka::project::default_path(),
            nuitka::settings::read_form(),
        ))
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_theme(Some(tauri::Theme::Light));
            }
            Ok(())
        })
        .on_window_event(handle_window_event)
        .invoke_handler(tauri::generate_handler![
            scan,
            env_status,
            pick_dir,
            pick_script,
            pick_icon,
            icon_preview,
            pick_python,
            pick_any_file,
            read_config,
            write_settings,
            load_project,
            save_project,
            confirm_close,
            presets_list,
            presets_dir,
            presets_reset,
            preset_load,
            import_preset,
            export_config,
            import_config,
            export_diagnostics,
            feedback_preview,
            send_feedback,
            open_feedback_mail,
            preview_command,
            preview_plus_command,
            nuitka_help,
            compression_ready,
            install_compression,
            scan_pythons,
            check_updates,
            start_build,
            cancel_build,
            forbidden_state,
            forbidden_accept,
            forbidden_forget,
            open_log,
            open_path,
            open_url,
            python_options,
            plan_env,
            prepare_env,
            install_msvc,
            enter_main,
            enter_graph
        ])
        .run(tauri::generate_context!())
        .expect("启动失败");
}
