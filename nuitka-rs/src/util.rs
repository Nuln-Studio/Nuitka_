use std::ffi::OsStr;
use std::process::{Command, Stdio};

/// 让子进程不要弹控制台窗口。
///
/// 本程序是 GUI 子系统，随便起一个 console 程序（python、curl、vswhere、cl…）
/// 都会在屏幕上闪一下黑框，这里统一用 `CREATE_NO_WINDOW` 压掉。
pub(crate) fn silent(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// 建一个默认不闪黑框的 `Command`。
pub(crate) fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    silent(&mut command);
    command
}

/// 系统 curl 的位置。Windows 10 1803 起自带在 System32。
///
/// 不用裸名交给 PATH 解析：GUI 进程的 PATH 可能被安装器或外部工具改过，
/// 解析到别处就是 `无法启动 curl.exe：不支持该请求 (os error 50)` 这种
/// 看不出原因、也不好在用户机器上复现的失败。
#[cfg(windows)]
fn curl_path() -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot")
        .unwrap_or_else(|| std::ffi::OsString::from(r"C:\Windows"));
    let exe = std::path::Path::new(&root).join("System32").join("curl.exe");
    if exe.is_file() {
        exe
    } else {
        std::path::PathBuf::from("curl.exe")
    }
}

#[cfg(not(windows))]
fn curl_path() -> std::path::PathBuf {
    std::path::PathBuf::from("curl")
}

/// curl，默认压掉黑框。
pub(crate) fn curl() -> Command {
    command(curl_path())
}

/// 同样的 curl，但不加 `CREATE_NO_WINDOW`。
///
/// 安全软件对「带隐藏控制台标志」的子进程创建更敏感，偶尔直接拒绝；
/// 下载这类长流程宁可闪一下黑框，也不要整条流程失败。
pub(crate) fn curl_plain() -> Command {
    Command::new(curl_path())
}

/// 杀掉整棵进程树。
///
/// Nuitka 下面还挂着 scons、cl.exe、link.exe 一大票子进程，只终止直接子进程会
/// 把编译留在后台继续跑——用户以为停了，CPU 还在满负荷，输出目录还会被写坏。
#[cfg(windows)]
pub(crate) fn kill_tree(pid: u32) {
    let _ = command("taskkill.exe")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// 把子进程挂到「句柄一关就整树杀掉」的 Job 上。
///
/// `taskkill` 只覆盖「我们主动取消」这一条路；本进程被外部硬杀（任务管理器、
/// agent 超时杀进程、控制台被关掉）时，Drop 不会执行，靠的就是这个 Job 内核兜底：
/// 进程退出 → 句柄被内核关闭 → 整棵树跟着结束，不会留孤儿进程。
#[cfg(windows)]
pub(crate) struct JobGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for JobGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

/// 挂进 Job；系统不允许嵌套 Job 之类的场景返回 `None`，退回普通子进程。
#[cfg(windows)]
pub(crate) fn adopt_tree(child: &std::process::Child) -> Option<JobGuard> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows::core::PCWSTR;

    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let configured = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .is_ok();
        let assigned = configured
            && AssignProcessToJobObject(job, HANDLE(child.as_raw_handle() as _)).is_ok();
        if !assigned {
            let _ = CloseHandle(job);
            return None;
        }
        Some(JobGuard(job))
    }
}

#[cfg(not(windows))]
pub(crate) fn kill_tree(_pid: u32) {}

#[cfg(not(windows))]
pub(crate) fn adopt_tree(_child: &std::process::Child) -> Option<()> {
    None
}

/// 标准 base64 编码（RFC 4648，带 `=` 填充）。
///
/// 只用来把小文件（图标，几 KB～几十 KB）编码成 data URI 给前端画预览，
/// 够用就行，不引第三方库。
pub(crate) fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(triple >> 18) as usize & 0x3f] as char);
        out.push(TABLE[(triple >> 12) as usize & 0x3f] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(triple >> 6) as usize & 0x3f] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[triple as usize & 0x3f] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_known_examples() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
    }

    #[test]
    fn command_runs_without_a_console() {
        let mut child = command("cmd.exe")
            .args(["/c", "exit 0"])
            .spawn()
            .expect("spawn");
        let status = child.wait().expect("wait");
        assert!(status.success());
    }
}
