// 单一入口：双击 → 图形界面；带 `-` 开头的参数 → 命令行。
//
// 为什么是 console 子系统：脚本要能可靠地等它结束、拿到退出码、接住 stdout，
// 而 PowerShell/cmd 只对控制台程序这么做。图形模式启动后第一件事是关掉这个
// 控制台（见 ui::run），所以双击时只会闪一下黑框。
#![windows_subsystem = "console"]

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if nuitka_rs::cli::looks_like_cli(&args) {
        let code = nuitka_rs::cli::run(&args);
        if code != 0 {
            // PowerShell / cmd 不会把退出码打到屏幕上，只放在 `$LASTEXITCODE` / `%ERRORLEVEL%` 里；
            // 非零时补一行 stderr，人眼能直接看到，也免得以为程序「什么都没报就结束了」。
            // 真正的门禁仍然看进程退出码，这行只是提示（--json 时 stdout 依旧只有 JSON）。
            eprintln!("[退出码] {code}");
        }
        std::process::exit(code);
    }
    nuitka_rs::ui::run();
}
