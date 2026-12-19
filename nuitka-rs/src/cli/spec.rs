use serde_json::{Map, Value, json};

pub(crate) const TOOL: &str = "Nuitka++";
pub(crate) const SCHEMA: u32 = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    Command,
    Build,
    Install,
    Advanced,
    Output,
}

impl Group {
    fn key(self) -> &'static str {
        match self {
            Group::Command => "command",
            Group::Build => "build",
            Group::Install => "install",
            Group::Advanced => "advanced",
            Group::Output => "output",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Group::Command => "命令：",
            Group::Build => "打包选项（不填就用配置或默认值）：",
            Group::Install => "安装选项（配合 --install）：",
            Group::Advanced => "高级参数（可重复的项可以写多次）：",
            Group::Output => "输出：",
        }
    }
}

const GROUPS: [Group; 5] = [
    Group::Command,
    Group::Build,
    Group::Install,
    Group::Advanced,
    Group::Output,
];

pub(crate) struct Flag {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub value: Option<&'static str>,
    pub desc: &'static str,
    pub group: Group,
    pub values: &'static [&'static str],
    pub default: Option<&'static str>,
    pub pairs_with: &'static [&'static str],
    pub repeat: bool,
}

pub(crate) const FLAGS: &[Flag] = &[
    flag("--scan", Group::Command, "扫描 Python / Nuitka / 编译器，打印报告"),
    flag("--check", Group::Command, "只判断环境是否就绪，用退出码表达结果"),
    flag(
        "--strict",
        Group::Command,
        "配合 --check：要求编译自检也通过，否则退出码 14",
    ),
    Flag {
        value: Some("<脚本.py>"),
        aliases: &["-b"],
        ..flag("--build", Group::Command, "打包脚本（也可以直接写 nuitka-rs.exe app.py）")
    },
    flag(
        "--preview",
        Group::Command,
        "只打印将要执行的 Nuitka 命令，不打包",
    ),
    Flag {
        value: Some("<名字>"),
        ..flag(
            "--preset",
            Group::Command,
            "套用 exe 同目录 presets\\ 里的预设（中文名或文件名都认）",
        )
    },
    Flag {
        aliases: &["--list-presets"],
        ..flag(
            "--listPresets",
            Group::Command,
            "列出可用预设（首次运行会生成内置预设）",
        )
    },
    Flag {
        value: Some("<目标>"),
        values: &["all", "msvc"],
        ..flag(
            "--install",
            Group::Command,
            "安装环境：all（Python + Nuitka + 编译器一体）/ msvc（单独装 MSVC）",
        )
    },
    Flag {
        value: Some("<路径>"),
        aliases: &["--use-config"],
        ..flag(
            "--useConfig",
            Group::Command,
            "读取 JSON 配置（文件，或包含配置的目录）",
        )
    },
    Flag {
        value: Some("<路径>"),
        aliases: &["--save-config"],
        ..flag(
            "--saveConfig",
            Group::Command,
            "把当前生效配置保存成 JSON（文件，或目录）",
        )
    },
    Flag {
        value: Some("<add|remove|status>"),
        values: &["add", "remove", "status"],
        ..flag(
            "--path",
            Group::Command,
            "把 exe 目录加进用户 PATH，之后可以直接敲 nuitka-rs（默认 status）",
        )
    },
    Flag {
        aliases: &["-h"],
        ..flag("--help", Group::Command, "显示本帮助")
    },
    Flag {
        aliases: &["-V"],
        ..flag("--version", Group::Command, "显示版本")
    },
    Flag {
        value: Some("<目录>"),
        aliases: &["--out-dir"],
        ..flag("--out", Group::Build, "输出目录")
    },
    Flag {
        value: Some("<文件名>"),
        ..flag("--name", Group::Build, "产物名（不含扩展名）")
    },
    Flag {
        value: Some("<图标.ico>"),
        ..flag("--icon", Group::Build, "程序图标")
    },
    Flag {
        pairs_with: &["--standalone"],
        ..flag("--onefile", Group::Build, "单文件 exe")
    },
    Flag {
        pairs_with: &["--onefile"],
        ..flag("--standalone", Group::Build, "单目录")
    },
    Flag {
        pairs_with: &["--windowed"],
        ..flag("--console", Group::Build, "显示控制台窗口")
    },
    Flag {
        aliases: &["--no-console"],
        pairs_with: &["--console"],
        ..flag("--windowed", Group::Build, "隐藏控制台窗口")
    },
    Flag {
        pairs_with: &["--no-smoke"],
        ..flag("--smoke", Group::Build, "打包后试运行一次产物")
    },
    Flag {
        pairs_with: &["--smoke"],
        ..flag("--no-smoke", Group::Build, "打包后不试运行产物")
    },
    Flag {
        pairs_with: &["--no-degrade"],
        ..flag(
            "--degrade",
            Group::Build,
            "内存不足时自动关压缩、降并行",
        )
    },
    Flag {
        pairs_with: &["--degrade"],
        ..flag("--no-degrade", Group::Build, "内存不足时也不自动降级")
    },
    Flag {
        pairs_with: &["--no-download"],
        ..flag("--download", Group::Build, "允许 Nuitka 自动下载缺失组件")
    },
    Flag {
        pairs_with: &["--download"],
        ..flag("--no-download", Group::Build, "Nuitka 不自动下载缺失组件")
    },
    Flag {
        pairs_with: &["--no-progress"],
        ..flag("--progress", Group::Build, "让 Nuitka 输出编译进度（默认）")
    },
    Flag {
        pairs_with: &["--progress"],
        ..flag("--no-progress", Group::Build, "不向 Nuitka 传 --show-progress")
    },
    Flag {
        pairs_with: &["--no-ascii-retry"],
        ..flag(
            "--ascii-retry",
            Group::Build,
            "中文路径导致失败时自动换纯英文工作区重试",
        )
    },
    Flag {
        pairs_with: &["--ascii-retry"],
        ..flag(
            "--no-ascii-retry",
            Group::Build,
            "关闭英文工作区自动重试（默认）",
        )
    },
    Flag {
        value: Some("<python.exe>"),
        ..flag(
            "--python",
            Group::Build,
            "指定解释器（不给就自动检测）",
        )
    },
    Flag {
        value: Some("<值>"),
        values: &["msvc", "msvc:<版本>", "gcc", "auto"],
        ..flag(
            "--compiler",
            Group::Build,
            "编译器后端，也可以直接给安装路径",
        )
    },
    Flag {
        value: Some("<参数>"),
        ..flag("--extra", Group::Build, "原样追加给 Nuitka 的原始参数")
    },
    Flag {
        value: Some("<秒>"),
        default: Some("不限"),
        ..flag(
            "--timeout",
            Group::Build,
            "整次打包的总时长上限（1-604800 秒），到点连 Nuitka 进程树一起结束",
        )
    },
    Flag {
        value: Some("<目录>"),
        ..flag(
            "--install-dir",
            Group::Install,
            "安装根目录（不给就用默认私有目录；CI 可指临时目录）",
        )
    },
    Flag {
        value: Some("<3.12>"),
        values: &["3.11", "3.12", "3.13", "3.14"],
        ..flag("--python-ver", Group::Install, "指定 Python 小版本")
    },
    Flag {
        aliases: &["-y"],
        ..flag(
            "--yes",
            Group::Install,
            "非交互：缺权限直接失败，不等待人工确认",
        )
    },
    Flag {
        value: Some("<名字>"),
        repeat: true,
        ..flag(
            "--plugin",
            Group::Advanced,
            "启用 Nuitka 插件（pyside6 / pyqt6 / tk-inter …）",
        )
    },
    Flag {
        value: Some("<包>"),
        repeat: true,
        ..flag("--include-package", Group::Advanced, "强制包含某个包")
    },
    Flag {
        value: Some("<模块>"),
        repeat: true,
        ..flag("--include-module", Group::Advanced, "强制包含某个模块")
    },
    Flag {
        value: Some("<源=目标>"),
        repeat: true,
        ..flag(
            "--include-data-dir",
            Group::Advanced,
            "把整个目录打进产物",
        )
    },
    Flag {
        value: Some("<源=目标>"),
        repeat: true,
        ..flag("--include-data-file", Group::Advanced, "把单个文件打进产物")
    },
    flag(
        "--uac-admin",
        Group::Advanced,
        "启动时请求管理员权限",
    ),
    flag(
        "--uac-uiaccess",
        Group::Advanced,
        "请求 UI 辅助功能权限",
    ),
    Flag {
        value: Some("<名称>"),
        ..flag("--company", Group::Advanced, "文件属性里的公司名")
    },
    Flag {
        value: Some("<名称>"),
        ..flag("--product", Group::Advanced, "文件属性里的产品名")
    },
    Flag {
        value: Some("<x.y.z.w>"),
        ..flag("--file-version", Group::Advanced, "文件版本")
    },
    Flag {
        value: Some("<x.y.z.w>"),
        ..flag("--product-version", Group::Advanced, "产品版本")
    },
    Flag {
        value: Some("<文本>"),
        ..flag("--copyright", Group::Advanced, "版权信息")
    },
    Flag {
        value: Some("<N>"),
        default: Some("按内存自动"),
        ..flag(
            "--jobs",
            Group::Advanced,
            "并行编译线程数，1-128",
        )
    },
    flag(
        "--no-compression",
        Group::Advanced,
        "单文件模式强制不压缩",
    ),
    Flag {
        pairs_with: &["--no-lto"],
        ..flag("--lto", Group::Advanced, "打开链接时优化")
    },
    Flag {
        pairs_with: &["--lto"],
        ..flag("--no-lto", Group::Advanced, "关闭链接时优化")
    },
    flag(
        "--json",
        Group::Output,
        "结果只输出 JSON 到 stdout，进度改走 stderr",
    ),
    Flag {
        aliases: &["-q"],
        ..flag("--quiet", Group::Output, "不打印进度")
    },
    Flag {
        value: Some("<文件>"),
        ..flag(
            "--out-file",
            Group::Output,
            "输出同时写入文件（UTF-8 带 BOM）",
        )
    },
];

const fn flag(name: &'static str, group: Group, desc: &'static str) -> Flag {
    Flag {
        name,
        aliases: &[],
        value: None,
        desc,
        group,
        values: &[],
        default: None,
        pairs_with: &[],
        repeat: false,
    }
}

pub(crate) const EXIT_CODES: &[(i32, &str, &str)] = &[
    (0, "success", "成功 / 环境就绪"),
    (2, "usage", "参数写错了（未知参数、缺值、互相矛盾）"),
    (3, "config", "配置读不了 / 不是 Nuitka++ 的配置 / 版本太新"),
    (10, "no_python", "没找到 Python"),
    (11, "no_nuitka", "没找到 Nuitka"),
    (12, "no_compiler", "有 Python 和 Nuitka，但缺可用编译器"),
    (13, "script_missing", "入口脚本不存在"),
    (14, "unverified", "环境就绪但没过编译自检（--check --strict）"),
    (20, "build_failed", "打包失败（脚本报错、Nuitka 非零退出）"),
    (21, "cancelled", "打包被取消（Ctrl+C 或界面取消）"),
    (22, "timeout", "超过 --timeout，已终止"),
    (30, "python_missing", "指定的 Python 不存在"),
    (31, "icon_missing", "图标不存在"),
    (32, "icon_not_ico", "图标不是 .ico"),
    (33, "out_dir_create", "输出目录创建失败"),
    (34, "busy", "已有任务在跑（只在界面模式出现）"),
    (35, "environment", "环境不兼容 / 进程起不来（含 --install 失败）"),
    (36, "smoke_failed", "产物自检失败（缺包或启动崩溃）"),
    (37, "no_product", "编译成功但无产物"),
];

pub(crate) const EXAMPLES: &[&str] = &[
    "nuitka-rs.exe --build app.py --onefile --out dist --windowed",
    "nuitka-rs.exe --useConfig 打包配置.json --build app.py",
    "nuitka-rs.exe --saveConfig dist\\配置.json --build app.py --onefile",
    "nuitka-rs.exe --scan --json",
    "nuitka-rs.exe --install all --yes",
    "nuitka-rs.exe --install all --python-ver 3.12 --install-dir D:\\ci\\env --yes",
    "nuitka-rs.exe --install msvc --yes",
    "nuitka-rs.exe --path add          （之后直接敲 nuitka-rs --check）",
    "nuitka-rs.exe --help --json",
];

pub(crate) fn display_width(text: &str) -> usize {
    text.chars()
        .map(|ch| if (ch as u32) < 0x7f { 1 } else { 2 })
        .sum()
}

fn left_column(flag: &Flag) -> String {
    match flag.value {
        Some(value) => format!("{} {value}", flag.name),
        None => flag.name.to_string(),
    }
}

fn detail(flag: &Flag) -> String {
    let mut text = flag.desc.to_string();
    if let Some(default) = flag.default {
        text.push_str(&format!("（默认{default}）"));
    }
    if let Some(other) = flag.pairs_with.first() {
        text.push_str(&format!("；与 {other} 二选一"));
    }
    text
}

pub(crate) fn kind_of(code: i32) -> &'static str {
    EXIT_CODES
        .iter()
        .find(|(value, _, _)| *value == code)
        .map(|(_, kind, _)| *kind)
        .unwrap_or("unknown")
}

pub(crate) fn help_text() -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "{TOOL} {}（{} {}）\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    out.push_str("同一个 exe：带参数即命令行，不带参数打开界面\n\n用法：\n  nuitka-rs.exe <命令> [选项]\n");

    for group in GROUPS {
        let items: Vec<&Flag> = FLAGS.iter().filter(|item| item.group == group).collect();
        if items.is_empty() {
            continue;
        }
        out.push('\n');
        out.push_str(group.title());
        out.push('\n');
        let lefts: Vec<String> = items.iter().map(|item| left_column(item)).collect();
        let width = lefts
            .iter()
            .map(|text| display_width(text))
            .max()
            .unwrap_or(0);
        for (item, left) in items.iter().zip(lefts) {
            let pad = " ".repeat(width.saturating_sub(display_width(&left)));
            out.push_str(&format!("  {left}{pad}  {}\n", detail(item)));
        }
    }

    out.push_str("\n示例：\n");
    for example in EXAMPLES {
        out.push_str(&format!("  {example}\n"));
    }

    out.push_str("\n退出码：\n");
    for (code, _, desc) in EXIT_CODES {
        out.push_str(&format!("  {code:<3} {desc}\n"));
    }
    out.push_str("\n加 --json 走机器可读输出：--help --json 取完整参数清单。\n");
    out
}

fn features() -> Value {
    json!({
        "json": true,
        "help_json": true,
        "version_json": true,
        "scan": true,
        "check": true,
        "preview": true,
        "install": true,
        "presets": true,
        "timeout": true,
        "path_env": true,
        "events": false,
        "cancel_file": false,
    })
}

fn flag_json(flag: &Flag) -> Value {
    let mut map = Map::new();
    map.insert("name".to_string(), json!(flag.name));
    map.insert("aliases".to_string(), json!(flag.aliases));
    map.insert("group".to_string(), json!(flag.group.key()));
    map.insert("takes_value".to_string(), json!(flag.value.is_some()));
    map.insert("repeatable".to_string(), json!(flag.repeat));
    map.insert("desc".to_string(), json!(flag.desc));
    if let Some(value) = flag.value {
        map.insert("value".to_string(), json!(value));
    }
    if !flag.values.is_empty() {
        map.insert("values".to_string(), json!(flag.values));
    }
    if let Some(default) = flag.default {
        map.insert("default".to_string(), json!(default));
    }
    if !flag.pairs_with.is_empty() {
        map.insert("pairs_with".to_string(), json!(flag.pairs_with));
    }
    Value::Object(map)
}

pub(crate) fn help_json() -> Value {
    let commands: Vec<Value> = FLAGS
        .iter()
        .filter(|item| item.group == Group::Command)
        .map(flag_json)
        .collect();
    let options: Vec<Value> = FLAGS
        .iter()
        .filter(|item| item.group != Group::Command)
        .map(flag_json)
        .collect();
    let groups: Vec<Value> = GROUPS
        .iter()
        .map(|group| {
            json!({
                "key": group.key(),
                "title": group.title().trim_end_matches('：'),
            })
        })
        .collect();
    let exit_codes: Vec<Value> = EXIT_CODES
        .iter()
        .map(|(code, kind, desc)| json!({ "code": code, "kind": kind, "desc": desc }))
        .collect();

    json!({
        "tool": TOOL,
        "schema": SCHEMA,
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "usage": "nuitka-rs.exe <command> [options]",
        "features": features(),
        "groups": groups,
        "commands": commands,
        "options": options,
        "exit_codes": exit_codes,
        "examples": EXAMPLES,
    })
}

pub(crate) fn help_json_text() -> String {
    serde_json::to_string_pretty(&help_json()).unwrap_or_default()
}

pub(crate) fn version_json_text() -> String {
    serde_json::to_string_pretty(&json!({
        "tool": TOOL,
        "schema": SCHEMA,
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "features": features(),
    }))
    .unwrap_or_default()
}

fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        current[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            current[j] = (prev[j] + 1)
                .min(current[j - 1] + 1)
                .min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut current);
    }
    prev[b.len()]
}

pub(crate) fn suggest(name: &str) -> Option<&'static str> {
    if name.chars().count() < 4 {
        return None;
    }
    let mut best: Option<(usize, &'static str)> = None;
    for flag in FLAGS {
        for candidate in std::iter::once(flag.name).chain(flag.aliases.iter().copied()) {
            if candidate.chars().count() < 4 {
                continue;
            }
            let measured = distance(name, candidate);
            if measured <= 2 && best.is_none_or(|(best_distance, _)| measured < best_distance) {
                best = Some((measured, candidate));
            }
        }
    }
    best.map(|(_, candidate)| candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_flag_is_in_the_text_help() {
        let text = help_text();
        for flag in FLAGS {
            assert!(text.contains(flag.name), "帮助里漏了 {}", flag.name);
            assert!(!flag.desc.trim().is_empty(), "{} 没有说明", flag.name);
        }
    }

    #[test]
    fn flag_names_are_unique() {
        for (index, flag) in FLAGS.iter().enumerate() {
            for other in &FLAGS[index + 1..] {
                assert_ne!(flag.name, other.name, "重复的参数名");
                for alias in other.aliases {
                    assert_ne!(flag.name, *alias, "别名和参数名撞了");
                }
            }
        }
    }

    #[test]
    fn help_json_exposes_commands_options_and_exit_codes() {
        let value = help_json();
        assert_eq!(value["schema"], json!(SCHEMA));
        assert_eq!(value["features"]["json"], json!(true));
        assert!(value["commands"].as_array().is_some_and(|items| items.len() > 5));
        assert!(value["options"].as_array().is_some_and(|items| items.len() > 20));
        assert_eq!(
            value["exit_codes"].as_array().map(Vec::len),
            Some(EXIT_CODES.len())
        );
        let build = value["commands"]
            .as_array()
            .expect("命令表")
            .iter()
            .find(|item| item["name"] == json!("--build"))
            .expect("--build");
        assert_eq!(build["takes_value"], json!(true));
        assert_eq!(build["value"], json!("<脚本.py>"));
    }

    #[test]
    fn version_json_carries_the_tool_and_schema() {
        let value: Value = serde_json::from_str(&version_json_text()).expect("JSON");
        assert_eq!(value["tool"], json!(TOOL));
        assert_eq!(value["schema"], json!(SCHEMA));
        assert_eq!(value["version"], json!(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn typos_get_a_suggestion() {
        assert_eq!(suggest("--hlep"), Some("--help"));
        assert_eq!(suggest("--include-data-dr"), Some("--include-data-dir"));
        assert_eq!(suggest("--windowd"), Some("--windowed"));
        assert_eq!(suggest("--whatever"), None);
    }

    #[test]
    fn pairs_are_marked_in_both_outputs() {
        let text = help_text();
        assert!(text.contains("与 --standalone 二选一"));
        let value = help_json();
        let onefile = value["options"]
            .as_array()
            .expect("选项表")
            .iter()
            .find(|item| item["name"] == json!("--onefile"))
            .expect("--onefile");
        assert_eq!(onefile["pairs_with"], json!(["--standalone"]));
    }
}
