// 单一入口：双击 → 图形界面；带 `-` 开头的参数 → 命令行。
//
// 为什么是 console 子系统：脚本要能可靠地等它结束、拿到退出码、接住 stdout，
// 而 PowerShell/cmd 只对控制台程序这么做。图形模式启动后第一件事是关掉这个
// 控制台（见 ui::run），所以双击时只会闪一下黑框。
#![windows_subsystem = "console"]

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if nuitka_rs::cli::looks_like_cli(&args) {
        std::process::exit(nuitka_rs::cli::run(&args));
    }
    nuitka_rs::ui::run();
}
