//! 极端模式四道门禁：结构、启动、能力、环境。
//! 任一硬性项失败，调用方会从备份整档恢复，而不是事后补文件。

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::build;
use super::extreme::Profile;
use super::prune::{self, Backup};
use super::report::GateReport;

const STARTUP_TIMEOUT: Duration = Duration::from_secs(8);
const IMPORT_TIMEOUT: Duration = Duration::from_secs(2);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

fn pass_or_fail(failures: Vec<String>) -> String {
    if failures.is_empty() {
        "pass".to_string()
    } else {
        format!("fail:{}", failures.join(","))
    }
}

pub(crate) fn main_exe(target: &Path) -> Option<PathBuf> {
    if target.is_file() {
        return Some(target.to_path_buf());
    }
    if !target.is_dir() {
        return None;
    }
    let stem = target
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let base = stem.strip_suffix(".dist").unwrap_or(&stem);
    let preferred = target.join(format!("{base}.exe"));
    if preferred.is_file() {
        return Some(preferred);
    }
    let mut candidates = Vec::new();
    if let Ok(entries) = std::fs::read_dir(target) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("exe"))
            {
                candidates.push(path);
            }
        }
    }
    candidates.sort();
    if candidates.len() == 1 {
        candidates.pop()
    } else {
        None
    }
}

fn loadable_pe(exe: &Path) -> Result<(), String> {
    let bytes = std::fs::read(exe).map_err(|error| format!("读取主程序失败：{error}"))?;
    prune::pe_imports_from_bytes(&bytes)
        .map(|_| ())
        .map_err(|error| format!("主程序不是可加载的 PE：{error}"))?;
    #[cfg(windows)]
    {
        use windows::Win32::Storage::FileSystem::GetBinaryTypeW;
        use windows::core::HSTRING;
        let path = HSTRING::from(exe.as_os_str());
        let mut kind = 0u32;
        // SAFETY: path 与 kind 在调用期间有效；GetBinaryTypeW 只读取路径并写入一个 u32。
        unsafe { GetBinaryTypeW(&path, &mut kind) }
            .map_err(|error| format!("系统无法把主程序识别为可执行文件：{error}"))?;
    }
    Ok(())
}

/// 结构门禁：主 exe 存在且是系统可识别的 PE，产物内没有 0 字节文件，
/// 备份副本与本进程改动前记下的清单一致。
pub(crate) fn check_structure(target: &Path, backup: Option<&Backup>) -> String {
    let mut failures = Vec::new();
    let Some(exe) = main_exe(target) else {
        return "fail:main_exe_missing".to_string();
    };
    if let Err(error) = loadable_pe(&exe) {
        failures.push(format!("main_exe_invalid({error})"));
    }
    if let Some(backup) = backup {
        match prune::backup_intact(backup) {
            Ok(true) => {}
            Ok(false) => failures.push("backup_mismatch".to_string()),
            Err(error) => failures.push(format!("backup_unreadable({error})")),
        }
    }
    if target.is_dir() {
        match prune::zero_length_files(target) {
            Ok(list) if !list.is_empty() => {
                failures.push(format!("zero_byte_files:{}", list.join(",")));
            }
            Ok(_) => {}
            Err(error) => failures.push(format!("unreadable({error})")),
        }
    } else if std::fs::metadata(target)
        .map(|item| item.len())
        .unwrap_or(0)
        == 0
    {
        failures.push("zero_byte_artifact".to_string());
    }
    pass_or_fail(failures)
}

#[cfg(windows)]
fn has_visible_window(pid: u32) -> bool {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
    };
    use windows::core::BOOL;

    struct Search {
        pid: u32,
        found: bool,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: lparam 来自下面 EnumWindows 调用，指向当前栈帧里的 Search。
        let search = unsafe { &mut *(lparam.0 as *mut Search) };
        let mut window_pid = 0u32;
        // SAFETY: hwnd 由 EnumWindows 提供；window_pid 是本栈帧里的有效输出指针。
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut window_pid)) };
        // SAFETY: hwnd 有效。
        if window_pid == search.pid && unsafe { IsWindowVisible(hwnd) }.as_bool() {
            search.found = true;
            return BOOL(0);
        }
        BOOL(1)
    }

    let mut search = Search { pid, found: false };
    // SAFETY: 回调只在本次调用期间存在；search 指针也只在调用期间传给系统。
    let _ = unsafe { EnumWindows(Some(callback), LPARAM(&mut search as *mut Search as isize)) };
    search.found
}

#[cfg(not(windows))]
fn has_visible_window(_pid: u32) -> bool {
    false
}

fn check_windowed_startup(exe: &Path) -> Result<(), String> {
    let mut command = crate::util::command(exe);
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command
        .spawn()
        .map_err(|error| format!("无法启动产物：{error}"))?;
    let deadline = Instant::now() + STARTUP_TIMEOUT;
    let mut window = false;
    let mut exited = None;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => {
                exited = Some(status);
                break;
            }
            Ok(None) => {
                if has_visible_window(child.id()) {
                    window = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("读取产物状态失败：{error}"));
            }
        }
    }
    if window {
        let _ = child.kill();
        let _ = child.wait();
        return Ok(());
    }
    let _ = child.kill();
    let _ = child.wait();
    match exited {
        Some(status) if status.success() => Err("窗口程序在显示可见窗口前就退出".to_string()),
        Some(status) => Err(format!(
            "窗口程序启动失败，退出码 {}",
            status.code().unwrap_or(-1)
        )),
        None => Err(format!(
            "{} 秒内没有出现可见窗口",
            STARTUP_TIMEOUT.as_secs()
        )),
    }
}

pub(crate) fn check_startup(target: &Path, console: bool) -> String {
    let Some(exe) = main_exe(target) else {
        return "fail:main_exe_missing".to_string();
    };
    if !console && cfg!(windows) {
        return match check_windowed_startup(&exe) {
            Ok(()) => "pass".to_string(),
            Err(error) => format!("fail:{error}"),
        };
    }
    match build::smoke_run(&exe) {
        Ok(build::Smoke::Started) => "pass".to_string(),
        Ok(build::Smoke::Missing(modules)) => {
            format!("fail:missing_{}", modules.join(","))
        }
        Ok(build::Smoke::Crashed { code, detail }) => {
            format!("fail:crash_{code}({detail})")
        }
        Err(error) => format!("fail:{}", error.message()),
    }
}

fn fixed_probe_python() -> &'static str {
    r#"
import json, os, socket, ssl, sqlite3, sys, tempfile, threading, lzma
payload = json.load(sys.stdin)
artifact = os.path.abspath(payload['artifact'])
sys.path[:] = [artifact] + [p for p in sys.path if p and artifact != os.path.abspath(p)]
sys.path[:] = [artifact] + [p for p in sys.path[1:] if 'site-packages' not in p.lower() and 'dist-packages' not in p.lower()]
probe = payload['probe']

def encoding_probe():
    text = '中文ABC'
    for codepage in ('utf-8', 'utf-16-le', 'latin-1', 'ascii'):
        value = text if codepage != 'ascii' and codepage != 'latin-1' else 'ASCII'
        assert value.encode(codepage).decode(codepage) == value

def socket_probe():
    server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    server.bind(('127.0.0.1', 0))
    server.listen(1)
    port = server.getsockname()[1]
    result = {}
    def run():
        conn, _ = server.accept()
        with conn:
            data = conn.recv(4)
            conn.sendall(data.upper())
            result['server'] = True
    thread = threading.Thread(target=run)
    thread.start()
    with socket.create_connection(('127.0.0.1', port), timeout=3) as client:
        client.sendall(b'ping')
        assert client.recv(4) == b'PING'
    thread.join(3)
    server.close()
    assert result.get('server')

def sqlite_probe():
    with sqlite3.connect(':memory:') as db:
        assert db.execute('select 1').fetchone()[0] == 1

def lzma_probe():
    data = b'forbidden-mode-lzma' * 64
    assert lzma.decompress(lzma.compress(data)) == data

def tls_probe():
    cert = tempfile.NamedTemporaryFile('w', suffix='.pem', delete=False)
    key = tempfile.NamedTemporaryFile('w', suffix='.pem', delete=False)
    try:
        cert.write(payload['cert']); cert.close()
        key.write(payload['key']); key.close()
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(cert.name, key.name)
        server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        server.bind(('127.0.0.1', 0)); server.listen(1)
        port = server.getsockname()[1]
        result = {}
        def run():
            try:
                conn, _ = server.accept()
                with context.wrap_socket(conn, server_side=True) as tls:
                    data = tls.recv(4)
                    tls.sendall(data.upper())
                    result['server'] = True
            except Exception as error:
                result['error'] = repr(error)
        thread = threading.Thread(target=run, daemon=True)
        thread.start()
        client = ssl.create_default_context(cafile=cert.name)
        with client.wrap_socket(socket.create_connection(('127.0.0.1', port), timeout=4),
                                server_hostname='localhost') as tls:
            tls.sendall(b'ping')
            assert tls.recv(4) == b'PING'
        thread.join(4)
        assert result.get('server'), result
    finally:
        try: os.unlink(cert.name)
        except OSError: pass
        try: os.unlink(key.name)
        except OSError: pass

if probe == 'encoding': encoding_probe()
elif probe == 'socket': socket_probe()
elif probe == 'ssl_context': ssl.create_default_context(); assert hasattr(ssl, 'SSLContext')
elif probe == 'sqlite3': sqlite_probe()
elif probe == 'lzma': lzma_probe()
elif probe == 'tls_handshake': tls_probe()
elif probe.startswith('plugin:'):
    import importlib
    module = probe.split(':', 1)[1]
    loaded = importlib.import_module(module)
    assert loaded is not None
else:
    raise RuntimeError('unknown probe: ' + probe)
"#
}

fn import_probe_python() -> &'static str {
    r#"
import importlib, json, os, sys
payload = json.load(sys.stdin)
artifact = os.path.abspath(payload['artifact'])
sys.path[:] = [artifact] + [p for p in sys.path if p and artifact != os.path.abspath(p)]
sys.path[:] = [artifact] + [p for p in sys.path[1:] if 'site-packages' not in p.lower() and 'dist-packages' not in p.lower()]
name = payload['module']
if name in sys.modules:
    # 解释器启动时已经加载的 encodings 等模块无法被产物覆盖；留给固定能力探针检查。
    pass
else:
    module = importlib.import_module(name)
    origin = getattr(module, '__file__', '') or ''
    if origin and not os.path.abspath(origin).lower().startswith(artifact.lower() + os.sep.lower()):
        raise RuntimeError('resolved outside artifact: ' + origin)
"#
}

const TEST_CERT_PEM: &str = r#"-----BEGIN CERTIFICATE-----
MIIC5TCCAc2gAwIBAgIUYFsPez/DJ9ObLyfp0MrhI3CH/eEwDQYJKoZIhvcNAQEL
BQAwFDESMBAGA1UEAwwJbG9jYWxob3N0MB4XDTI2MTIyMzEyMTA1MFoXDTM2MTIy
MTEyMTA1MFowFDESMBAGA1UEAwwJbG9jYWxob3N0MIIBIjANBgkqhkiG9w0BAQEF
AAOCAQ8AMIIBCgKCAQEA2/LwP2qzCV5OZiz7yEcw1pGBl3TLhXksmYnV7jVkz61u
DKEAyioh1bVV6ptcD85VhUlmHzRggyi4XxRDZO4O0+Ag8P9Kvb2zfestDIcj/EhQ
AwVE7hqky2HJy3VkqVjs4/fMr7wl5BFQcVTZmjANhidpT2P08a+0kSn7zkp0FnMb
Opnq+qjGkKp9GPGJ3T5PSbTb267bDRknpmMdgzt85arKlIFDpUzlDZJbyyQvGfEQ
l4Dmm+qe1Le7PlXGLWU2AvPNCaUbD3EYULUx5Qgff7H3E/ypyOrhlLSQ+ZOPz5WG
+wZCYnnZMkPTnKsE3ABvexRj4sek5heX4doyxz2CoQIDAQABoy8wLTAaBgNVHREE
EzARgglsb2NhbGhvc3SHBH8AAAEwDwYDVR0TAQH/BAUwAwEB/zANBgkqhkiG9w0B
AQsFAAOCAQEAkadhxp/rwZ+k+MKQNMDV94OoRx1QB9j3BwQHL0TN9qR8orWaQhUK
L/J7/8bkEJfInkKQXj77ErubCySibUgvxTNQ5p7dRBF+0l/dRif5CbVQJMeGDgDh
ZbyV/WEw4WiswO2A/CwzcckrKxRh7/HC9YGFPuqmSIGkuLD8blhBs98x+btCOmc/
ymosDWbBe9cic9lz/jZIUAfgj2pDHo4Nul0Qo4A7m9oGJC7WYZzfvC3k1cKLthQF
0lY3lXfSV0KCnSb4FDu5Cu/lEdYFrCvWgGMrFoYwTZftGjLoR64Pgs0tiAd3EHU0
MOBjgTJqlZKID/bQZ52ijyLVP2MG2bj4eA==
-----END CERTIFICATE-----
"#;

const TEST_KEY_PEM: &str = r#"-----BEGIN PRIVATE KEY-----
MIIEvgIBADANBgkqhkiG9w0BAQEFAASCBKgwggSkAgEAAoIBAQDb8vA/arMJXk5m
LPvIRzDWkYGXdMuFeSyZidXuNWTPrW4MoQDKKiHVtVXqm1wPzlWFSWYfNGCDKLhf
FENk7g7T4CDw/0q9vbN96y0MhyP8SFADBUTuGqTLYcnLdWSpWOzj98yvvCXkEVBx
VNmaMA2GJ2lPY/Txr7SRKfvOSnQWcxs6mer6qMaQqn0Y8YndPk9JtNvbrtsNGSem
Yx2DO3zlqsqUgUOlTOUNklvLJC8Z8RCXgOab6p7Ut7s+VcYtZTYC880JpRsPcRhQ
tTHlCB9/sfcT/KnI6uGUtJD5k4/PlYb7BkJiedkyQ9OcqwTcAG97FGPix6TmF5fh
2jLHPYKhAgMBAAECggEADIJr0FmJ0v60fApzLAQDhrKaIaJ0iFP42cctfgm2oPqq
y4hVLopYqApTF3+sS+BW/BiNeLkeg5sraEnzXtBM0tdYnEhSyImbZa4cXu3pOaol
tdRFBDtK89/NDbewqNKMT5dqgnSznX3wGrACG8s/m6mOa2PinKPbA9YU0pnoshWR
IMaBwaNi0atGrHS6ug6zRX71WLVAsTu+jBzh7dEWzbXBFVL7aIzkwx+XfRFvh74e
b8Qm8n3c+pXIyJ6vO8dfvV4pVntdymc0fPDc1POQrdsGkbUcI2p0ThSrXnbXb4m5
CjJ7rdCc9cSSmerslJiSbEcj3v3b4ZTgOW+65Whc4QKBgQDvg4tPS9XjSKkTskXu
Ae1FsSSQ1JtnjD5SjbdIL1NBMZecctYIrJjLdUkMnAGkJQHWSAP4Zw9BNgOyi6hB
gmPSafgDJEROlpyYAgs2mkNn20dnN9lI8Rd8jkJJGNchn8ve1wtN2NZmY+RQyqGm
9onvihELM6RzoBuqVdBIGH3FcQKBgQDrFqSqWn/a+cVyYeC/Lpa3so+QyZ3m3wvv
70mBRAGaQ+f+eFcAuk2foiKMYGSdpJfaafVdfoWRZE5phxN8PWrdXG5KpVyovUVi
zq20vC0uS1B1sY+R8sA+QssFJ1WULyQ7sKnKlC2ZQi8rJldAT4Nb5x5hHUBxMZo+
Ej6frpo4MQKBgQC3X/9ItscLPJY2fkcL8m227ekQ+bYBkV4l1lp86b7UKyPopAM6
oOpa23ESNl8LTUoaxQhFJqKHStOJ32LyxOGoN3mq7hleEfHSb74mD/WLjlccr6Ws
MunIcyJM1LfhBncQJZSCBYIg4lnrgThCnH7+5rYl3WQLIooL36eXiyjAAQKBgQDR
X1lIX1F/tPQk6wc/Pj79XAqA6Q+4ju4Swwq0Fd1XhyMXgBX8j/CSO9SJMVBrFiwo
WjYtDoHm+27ajXLNM+X5QFj6Ikxj/C3P0kLitLWIhYsjRwCW+5w710D5Vg7h6xpa
Dv0pbs8tr8RSqdMLc8WKFEz6MRMzvPmiTp13mgnAAQKBgA+xwM5cdIWIrTL9eiuV
PVynQWOX/s6JswmK41gJIyQFz/XfdNd3dxqr8E2z6ibZ0lSY0tLGqquUoua2mW0B
ieqZqseZrI8LfvxGESfF/F7iWC4KqfEgu/+HoN8yIQjU80tCEBMeCv9kTmv/gg20
MrIa8+7Mxpbx2leMBIVqCFJP
-----END PRIVATE KEY-----
"#;

fn run_probe(
    python: &Path,
    script: &str,
    payload: &serde_json::Value,
    timeout: Duration,
) -> Result<(), String> {
    let mut child = Command::new(python)
        .args(["-I", "-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("启动能力探针失败：{error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let bytes = serde_json::to_vec(payload).unwrap_or_default();
        let _ = stdin.write_all(&bytes);
    }
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(value)) => break value,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("超过 {} 秒", timeout.as_secs()));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("等待探针失败：{error}"));
            }
        }
    };
    let output = child
        .wait_with_output()
        .map_err(|error| format!("收集探针输出失败：{error}"))?;
    if status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&output.stderr);
    let tail: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .rev()
        .take(3)
        .collect();
    let detail: String = tail.into_iter().rev().collect::<Vec<_>>().join(" / ");
    Err(if detail.is_empty() {
        "探针非零退出".to_string()
    } else {
        detail.chars().take(260).collect()
    })
}

fn plugin_modules(plugins: &[String]) -> Vec<String> {
    let mut out = BTreeSet::new();
    for plugin in plugins {
        let lower = plugin.trim().to_ascii_lowercase();
        let mapped: &[&str] = match lower.as_str() {
            "pyside6" => &["PySide6"],
            "pyside2" => &["PySide2"],
            "pyqt6" => &["PyQt6"],
            "pyqt5" => &["PyQt5"],
            "tk-inter" | "tkinter" => &["tkinter"],
            "numpy" => &["numpy"],
            "scipy" => &["scipy"],
            "matplotlib" => &["matplotlib"],
            "pandas" => &["pandas"],
            _ => &[],
        };
        if mapped.is_empty() {
            if !lower.is_empty()
                && lower
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.')
            {
                out.insert(lower);
            }
        } else {
            out.extend(mapped.iter().map(|name| (*name).to_string()));
        }
    }
    out.into_iter().collect()
}

fn pyd_modules(target: &Path) -> Vec<String> {
    let Ok(files) = prune::list_files(target) else {
        return Vec::new();
    };
    let mut modules = BTreeSet::new();
    for (relative, _) in files {
        if !relative.to_ascii_lowercase().ends_with(".pyd") {
            continue;
        }
        // 导入探针需要真实模块名：PyQt6/QtCore.pyd 必须写成 PyQt6.QtCore。
        let mut parts: Vec<String> = relative.split('/').map(str::to_string).collect();
        let file = parts.pop().unwrap_or_default();
        let stem = file.split('.').next().unwrap_or(&file).to_string();
        if !stem.eq_ignore_ascii_case("__init__") {
            parts.push(stem);
        }
        if !parts.is_empty() {
            modules.insert(parts.join("."));
        }
    }
    modules.into_iter().collect()
}

/// 能力门禁。基础档跑固定的编码/socket/ssl/sqlite/lzma/TLS 探针；
/// aggressive 起再逐个 import 产物内剩余的 .pyd，并探测声明插件。
pub(crate) fn check_capability(
    python: &Path,
    target: &Path,
    profile: Profile,
    plugins: &[String],
) -> String {
    if !target.is_dir() {
        return "skipped".to_string();
    }
    let artifact = target.to_string_lossy().to_string();
    let mut failures = Vec::new();
    for probe in [
        "encoding",
        "socket",
        "ssl_context",
        "sqlite3",
        "lzma",
        "tls_handshake",
    ] {
        let payload = serde_json::json!({
            "artifact": artifact,
            "probe": probe,
            "cert": TEST_CERT_PEM,
            "key": TEST_KEY_PEM,
        });
        if let Err(error) = run_probe(python, fixed_probe_python(), &payload, PROBE_TIMEOUT) {
            failures.push(format!("{probe}({error})"));
        }
    }
    for module in plugin_modules(plugins) {
        let payload = serde_json::json!({
            "artifact": artifact,
            "probe": format!("plugin:{module}"),
            "cert": TEST_CERT_PEM,
            "key": TEST_KEY_PEM,
        });
        if let Err(error) = run_probe(python, fixed_probe_python(), &payload, PROBE_TIMEOUT) {
            failures.push(format!("plugin:{module}({error})"));
        }
    }
    if profile >= Profile::Aggressive {
        for module in pyd_modules(target) {
            let payload = serde_json::json!({
                "artifact": artifact,
                "module": module,
            });
            if let Err(error) = run_probe(python, import_probe_python(), &payload, IMPORT_TIMEOUT) {
                failures.push(format!("import:{module}({error})"));
                if failures.len() >= 12 {
                    failures.push("……其余失败已省略".to_string());
                    break;
                }
            }
        }
    }
    pass_or_fail(failures)
}

/// 环境门禁：把产物复制到 `%TEMP%\产物验证\中文路径测试\` 跑一次，
/// 再在 936 控制台下输出中文并核对 GBK 字节。
pub(crate) fn check_environment(python: &Path, target: &Path, console: bool) -> String {
    let root = std::env::temp_dir().join("产物验证").join("中文路径测试");
    if let Err(error) = prune::remove_path_public(&root) {
        return format!("fail:cleanup_{error}");
    }
    let Some(name) = target.file_name() else {
        return "fail:target_has_no_name".to_string();
    };
    let copied = root.join(name);
    if let Err(error) = prune::copy_tree_public(target, &copied) {
        return format!("fail:copy_{error}");
    }
    let mut failures = Vec::new();
    let startup = check_startup(&copied, console);
    if startup != "pass" {
        failures.push(format!("chinese_path_startup({startup})"));
    }
    match check_chinese_console(python) {
        Ok(()) => {}
        Err(error) => failures.push(format!("chinese_console({error})")),
    }
    let _ = prune::remove_path_public(&root);
    pass_or_fail(failures)
}

fn check_chinese_console(python: &Path) -> Result<(), String> {
    #[cfg(windows)]
    let output = {
        // cmd.exe 不认 Rust/Python 传入的嵌引号参数；写成临时批处理，路径本身就是参数，
        // 既保留真正的 `chcp 936`，又不把引号当成命令的一部分。
        let dir = std::env::temp_dir();
        let tag = format!(
            "{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        );
        let script = dir.join(format!("nuitka-forbidden-console-{tag}.py"));
        let batch = dir.join(format!("nuitka-forbidden-console-{tag}.bat"));
        std::fs::write(&script, "print('中文')\n")
            .map_err(|error| format!("写中文输出探针失败：{error}"))?;
        std::fs::write(
            &batch,
            format!(
                "@echo off\r\nchcp 936>nul\r\nset PYTHONIOENCODING=gbk\r\n\"{}\" \"{}\"\r\n",
                python.display(),
                script.display()
            ),
        )
        .map_err(|error| format!("写 936 控制台批处理失败：{error}"))?;
        let result = Command::new("cmd.exe")
            .args(["/d", "/c"])
            .arg(&batch)
            .stdin(Stdio::null())
            .output();
        let _ = std::fs::remove_file(&script);
        let _ = std::fs::remove_file(&batch);
        result.map_err(|error| format!("启动 936 控制台失败：{error}"))?
    };
    #[cfg(not(windows))]
    let output = Command::new(python)
        .env("PYTHONIOENCODING", "gbk")
        .args(["-c", "print('中文')"])
        .output()
        .map_err(|error| format!("启动编码探针失败：{error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let bytes = output.stdout;
    let trimmed = bytes
        .strip_suffix(b"\r\n")
        .or_else(|| bytes.strip_suffix(b"\n"))
        .unwrap_or(&bytes);
    let expected_gbk = [0xd6u8, 0xd0, 0xce, 0xc4];
    if trimmed != expected_gbk {
        return Err(format!("输出字节不是 GBK 的中文：{trimmed:?}"));
    }
    Ok(())
}

/// 启动耗时测量：console 看第一行输出或进程退出，GUI 看首个可见窗口。
/// 冷启动/热启动分别调用，报告里绝不混成一个数。
pub(crate) fn measure_startup_ms(target: &Path, console: bool) -> Option<u64> {
    let exe = main_exe(target)?;
    let started = Instant::now();
    let mut command = crate::util::command(&exe);
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    command
        .stdin(Stdio::null())
        .stdout(if console {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::null());
    let mut child = command.spawn().ok()?;
    let (sender, receiver) = mpsc::channel::<()>();
    if console && let Some(mut stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut byte = [0u8; 1];
            let _ = stdout.read(&mut byte);
            let _ = sender.send(());
        });
    }
    let deadline = Instant::now() + STARTUP_TIMEOUT;
    let mut elapsed = None;
    while Instant::now() < deadline {
        if console && receiver.try_recv().is_ok() {
            elapsed = Some(started.elapsed().as_millis() as u64);
            break;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() || console {
                    elapsed = Some(started.elapsed().as_millis() as u64);
                }
                break;
            }
            Ok(None) => {
                if !console && has_visible_window(child.id()) {
                    elapsed = Some(started.elapsed().as_millis() as u64);
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    elapsed
}

pub(crate) fn measure_startup_pair(target: &Path, console: bool) -> super::report::StartupTimes {
    let cold = measure_startup_ms(target, console).unwrap_or(0);
    let warm = measure_startup_ms(target, console).unwrap_or(0);
    super::report::StartupTimes {
        cold_ms: cold,
        warm_ms: warm,
    }
}

pub(crate) fn check_profile(
    python: &Path,
    target: &Path,
    console: bool,
    profile: Profile,
    plugins: &[String],
    backup: Option<&Backup>,
) -> GateReport {
    let structure = check_structure(target, backup);
    if structure != "pass" {
        return GateReport {
            structure,
            startup: "skipped".to_string(),
            capability: "skipped".to_string(),
            environment: "skipped".to_string(),
        };
    }
    let startup = check_startup(target, console);
    if startup != "pass" {
        return GateReport {
            structure,
            startup,
            capability: "skipped".to_string(),
            environment: "skipped".to_string(),
        };
    }
    let capability = check_capability(python, target, profile, plugins);
    let blocked = capability.starts_with("fail:");
    let environment = if profile == Profile::Bespoke && !blocked {
        check_environment(python, target, console)
    } else {
        "skipped".to_string()
    };
    GateReport {
        structure,
        startup,
        capability,
        environment,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_probe_has_balanced_delimiters() {
        // 语法错误会直接让所有能力门禁报错；这里借 Python 编译一遍提前拦住。
        let status = Command::new("python")
            .args([
                "-X",
                "utf8",
                "-c",
                "import sys; compile(sys.stdin.read(), 'probe', 'exec')",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .and_then(|mut child| {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(fixed_probe_python().as_bytes());
                }
                child.wait()
            });
        if let Ok(status) = status {
            assert!(status.success());
        }
    }

    #[test]
    fn fixed_capability_and_cp936_probes_pass_with_a_working_python() {
        let python = Path::new("python");
        if !Command::new(python)
            .args(["-c", "import ssl, sqlite3, lzma"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
        {
            return;
        }
        let dir = std::env::temp_dir().join(format!("nuitka-gate-probe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(check_capability(python, &dir, Profile::Safe, &[]), "pass");
        check_chinese_console(python).expect("936 控制台中文输出");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pyd_modules_keep_the_real_module_case() {
        let dir = std::env::temp_dir().join(format!("nuitka-gate-pyd-case-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("PyQt6")).unwrap();
        std::fs::create_dir_all(dir.join("PIL")).unwrap();
        std::fs::create_dir_all(dir.join("lower")).unwrap();
        std::fs::write(dir.join("PyQt6/__init__.pyd"), b"x").unwrap();
        std::fs::write(dir.join("PyQt6/QtCore.pyd"), b"x").unwrap();
        std::fs::write(dir.join("PIL/_imaging.cp312-win_amd64.pyd"), b"x").unwrap();
        std::fs::write(dir.join("lower/mod.pyd"), b"x").unwrap();
        let modules = pyd_modules(&dir);
        assert!(modules.contains(&"PyQt6.QtCore".to_string()), "{modules:?}");
        assert!(modules.contains(&"PyQt6".to_string()), "{modules:?}");
        assert!(modules.contains(&"PIL._imaging".to_string()), "{modules:?}");
        assert!(modules.contains(&"lower.mod".to_string()), "{modules:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
