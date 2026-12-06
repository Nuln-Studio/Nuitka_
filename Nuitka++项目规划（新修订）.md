# Nuitka++ 开发规划

> 2026-12-06 按当前代码修订（本次新增 M5）。基线：版本 0.3.5，`cargo test --lib` 191 passed / 5 ignored，`cargo clippy --all-targets -- -D warnings` 全绿。

## 先说几条硬的

- 目标是「开箱即用」。帮助用户，让用户彻底解放双手，只需要确认和预留空间。
- 编译器只有两条路：MSVC，或者 Nuitka 自己下载的 winlibs。没有第三条，也别想绕。
- **中文路径**：原条款要求「构建必须离开中文路径」。现在的实现是**失败救援**——打包失败、开关打开、且脚本/输出/临时目录含中文时，才在输出盘符下建纯英文工作区重试；开关默认关闭，收尾自动清理。始终生效还是保持可选，**待拍板**。
- 环境探测之外，下载、解压、注入也已经落地（见 M1），别推倒重来。

## 这是什么

一个用 Tauri 写的 Nuitka 图形编译工具，把 Python 脚本打成 exe。

它要挡住两件让普通用户翻车的事：一是编译器环境，Nuitka 背后得有 MSVC 或 MinGW64；二是命令行参数，`--standalone --onefile --windows-disable-console --include-data-dir=...` 这么一长串，靠记不可能，靠抄容易漏。

## 技术栈

| 层 | 选型 |
| --- | --- |
| 前端 | HTML / CSS / JavaScript |
| 后端 | Rust，Tauri 2.0 |
| 引擎 | Nuitka |

## 三个模块

### 环境向导，Rust 主导

启动时探测本机有没有 Python、MSVC、GCC，以及 Nuitka 装没装、哪一版。缺什么补什么：从国内镜像拉便携版 Python 和 MinGW64，解压到 AppData 私有目录，不碰系统环境。真正编译时只在子进程里注入需要的变量，退出即还原。

边界很清楚：它只负责让编译能跑起来，不管打包参数。

现状：**已完成**。探测、下载（含断点续传）、解压、注入、MSVC 安装、便携 Python 的 `ensurepip` 都在 `bootstrap.rs` / `toolchain.rs` / `msvc_install.rs` 里。

### 可视化编排，前端主导

左边指令库，按基础、GUI 插件、Pygame、资源、高级分类；中间画布；右边实时命令行预览。每个拖拽块由一份 config.json 定义，写清楚 ID、类型、对应的 Nuitka 参数。再配几个一键模板。冲突组合要当场标红，比如同时拖入 `--standalone` 和 `--onefile`。

现状：**未开始**。现在是表单式（项目配置页 + 预设 + 附加数据 + 附加参数），不是画布。`presets.rs` 的 JSON 定义算给指令库打了个底，「附加数据」是资源类参数的第一个正式入口。

### 实时构建台，前后端协作

Rust 用管道接住 Nuitka 的输出，逐行推给前端，而不是等编译完再一次性返回。用户最怕点了没反应，流式日志就是治这个的。匹配到成功关键字就弹提示，带一个「打开输出目录」。

现状：**部分完成**。已有进度环、阶段文字、取消、打开输出目录、失败弹窗、完整日志落盘；**还差逐行日志推送到界面**。另外打包结束后会自检：真跑一次产物，抓「一启动就崩溃 / 缺包」（见坑 10、11）。

## 已经做出来的东西

### 探测四件套（原规划）

四个组件，各自独立可调用，互相之间没有依赖，共用 `python_discovery` 里的版本类型和进程捕获。

| 组件 | 负责 | 入口 | 状态 |
| --- | --- | --- | --- |
| `python_discovery` | 从注册表、PATH、常见目录找 Python，探针确认版本、实现、位数、是否 venv | `scan(&Policy)` | 完成 |
| `scannuitka` | 找 Nuitka，读出它支持哪些 Python 版本 | `scan(&[Python])` | 完成 |
| `scanmsvc` | 找 MSVC 工具集，按 Python 版本判够不够，检查 SDK 与命令行环境 | `scan()` / `status(python)` / `best()` | 完成 |
| `scangcc` | 找 gcc，区分「Nuitka 自带」和「外来」，检测 PATH 抢占 | `scan()` / `status()` / `best()` | 完成 |

每个组件对外有三个面：`scan()` 给 GUI 拿原始数据，`status()` / `best()` 给 CLI 拿结论，`report()` 直接出排版好的文本。

### 规划之后补的组件

| 组件 | 负责 | 状态 |
| --- | --- | --- |
| `bootstrap` | 便携 Python / winlibs / MSVC 的下载、解压、`ensurepip`，支持断点续传 | 完成 |
| `toolchain` | 把 MSVC/gcc 的环境变量注入子进程，退出即还原 | 完成 |
| `build` | 参数拼装、执行 Nuitka、进度解析、取消、自检、中文路径救援 | 完成 |
| `settings` / `presets` | 设置与项目配置落盘、预设 JSON | 完成 |
| `feedback` | 反馈内容整理、脱敏、预览、HTTPS 提交、本地存档 | 完成 |

质量门：`cargo test --lib` **176 passed / 5 ignored**，`cargo clippy --all-targets -- -D warnings` 干净，`node --check src/ui/web/app.js` 通过。

## 实测踩到的坑

这几条和「通用做法」不一样，是拿本机试出来的，写下来免得以后重踩。

1. MSVC 不是有 `cl.exe` 就行。把 cl 的目录塞进 PATH 没用，`INCLUDE`、`LIB`、`VCINSTALLDIR` 还是空的，编译照样失败。要么先跑 `VsDevCmd.bat -arch=x64` 拿它生成的一整套变量，要么别指望普通命令行能用。
2. GCC 不能随便注入。Nuitka 只认自己下载的那份 winlibs。PATH 上只要存在别的 gcc，它会先选中那个，然后直接 `FATAL: Only this specific gcc is supported`，不会回退。所以要么把 PATH 指向 Nuitka 自带的 winlibs，要么把外来 gcc 从子进程环境里摘掉。
3. 版本号别用 semver 硬套。MSVC 工具集是 `14.50.35717`，三段都可能是大数，塞进 `u8` 会被截断。Python 版本又可能是 `3.13.0rc1` 这种。各自建类型，别图省事共用一个。
4. 别用 `Command::new("python")`。PATH 上的 python 可能是 Microsoft Store 的存根，跑起来只会弹商店。用探测阶段解析出来的绝对路径。
5. 中文路径。Nuitka、Python、C 编译器在中文路径下都容易出问题。现在的兜底是失败后换纯英文工作区（默认关闭）。
6. 杀毒软件。编译会频繁调用 gcc.exe，容易被 Defender 或 360 拦。**界面上还没有把输出目录加白名单的提示**，待补。
7. 下载要能续传。环境包一百多 MB，断一次网从头再来，用户会骂人。`bootstrap.rs` 已实现。
8. 便携版 Python 没有 pip。解压完要自动跑一次 `ensurepip`。已实现。
9. 相对路径的基准不是 Nuitka++。Nuitka 在 Nuitka++ 的 exe 目录里跑，`--include-data-dir=UI=UI` 会报 `must specify existing source data directory`。现在子进程 cwd 设成脚本目录，数据路径也按脚本目录补全，只写 `UI` 也认。
10. 单文件模式的数据不在当前目录。`--include-data-dir` 打进 exe 的数据运行时解压到 `%TEMP%\onefile_*`，进程 CWD 不变；脚本里 `open("UI/...")` 会 `FileNotFoundError`。要么用 `__file__` 定位，要么打单目录。这跟打包工具无关，是单文件的运行方式。
11. 自检要按双击的方式跑：CWD 设成产物目录；单目录产物是 `.dist` 目录，要进去找 `.exe`；不是缺包、但带 traceback 退出的也要判失败，否则「双击没反应」会被报成成功。

## 里程碑

| 阶段 | 内容 | 状态 |
| --- | --- | --- |
| M0 | 环境探测：Python、Nuitka、MSVC、GCC，含平台判定与版本矩阵 | 已完成 |
| M1 | Tauri 空壳，一个按钮跑通 IPC；Rust 下载、解压、注入环境，成功执行 `nuitka --version` | 已完成 |
| M2 | 最小闭环：选 .py、勾单文件、点打包、成功弹窗。先不做拖拽 | **已完成**（含单目录/单文件、自检、预设、附加数据、失败救援） |
| M3 | 可视化：指令库、画布、实时命令预览，加 Pygame 和 PyQt 模板 | 未开始 |
| M4 | 打磨：实时日志、进度条、错误提示、一键打开输出目录 | **进行中**（进度、错误弹窗、打开目录已完成；实时日志未做） |
| M5 | 发布：首次启动询问 PATH、检查更新、安装器 | 未开始（详见下文） |

## M5：发布与安装

一句话目标：下载、双击、下一步到底，装完能直接敲 `nuitka-rs`，软件里能看有没有新版本。

做三件事，按 M5-1 → M5-3 → M5-2 的顺序落地：先做最便宜的询问（复用已有代码，一天内能收），再做读 API 的更新检查，安装器最贵、而且会把 PATH 那套逻辑再抄一遍，放最后。

### M5-1 首次启动询问（先行，纯 GUI）

前置条件：`--path` 已经能用（`nuitka-rs.exe --path add|remove|status`，见 `src/nuitka/path_env.rs`），M5-1 只是给它做一个脸。

行为：

- 时机：GUI 模式下第一次进主界面时弹一个**应用内**对话框，问要不要把本软件加进用户 PATH。
- 说明文字必须写清三件事，缺一条用户就会乱点：
  1. 干什么用的——加了之后在命令行、脚本、CI 里能直接敲 `nuitka-rs`，不用每次敲 `.\nuitka-rs.exe`；
  2. 什么时候不需要——只在界面里点按钮打包、不写脚本、不做 CI 的，**不需要加**，跳过即可，功能一点不少；
  3. 边界——只改当前用户的 PATH（`HKCU\Environment`），不碰系统变量、不要管理员，随时可撤回。
- 按钮：`加入`、`暂不`，外加复选框 `不再提示`。
- 「不再提示」= settings.json 里写 `path_prompt_done: true`，之后启动不再问。

实现要点（这几条不做就会做出个丑东西）：

- **弹窗放前端 modal，不要 `setup()` 里的原生 MessageBox**。Tauri 的窗口先建、webview 后渲染，原生弹窗会让窗口先黑一下再出现。做法：窗口 `visible: false` 起步，`setup()` 里只算「该不该问」，结果作为初始状态交给前端，前端 ready 后再显示窗口并立刻弹框。
- 问之前先查 `path_env::status(&dir).registered`：已经在 PATH 里就直接记 `path_prompt_done`，不问。安装器装过、或用户自己 `--path add` 过，都不会被重复骚扰。
- 只在无参启动（有窗口）时触发，CLI 一律不说话。
- 写注册表失败（组策略锁了 HKCU 之类）不要弹红字报错，降级成一行灰字：「没加进去，之后可用 `nuitka-rs.exe --path add` 手动加」。
- **GUI 不另写一份注册表代码**，一律调 `path_env`。两套实现必然漂移，一处修了另一处没修，PATH 写坏是用户级事故。

落点：`src/nuitka/settings.rs`（新增 `path_prompt_done`）、`src/ui/mod.rs`（算条件、把结果作为初始状态下发）、`src/ui/web/index.html` + `app.js`（modal 与设置页开关）、`src/nuitka/path_env.rs`（只调用，不改）。

必须一起补的一条（否则这是单向门）：
设置页加「命令行入口」一项，显示当前状态 + 一个开关。用户今天勾了「不再提示」、明天又想加，如果只剩命令行一条路，就自锁了——他要加 PATH 恰恰是为了不敲命令行。这条不做，M5-1 就只是个陷阱。

验收：

- 干净环境首次启动弹一次；选「加入」后新开终端能敲 `nuitka-rs --version`；再启动不弹。
- 勾「不再提示」+ 选「暂不」后，再启动不弹，PATH 未变。
- 已在 PATH 中启动，不弹。

### M5-3 检查更新

- `--version --json` 已经有了，检查更新就是拿本机版本跟 Releases 最新 tag 比。
- 界面那个禁用按钮接上：查 GitHub Releases API，有新版本就显示版本号 + Release 链接。**不做静默自动更新**——签名、回滚、半截升级变砖的成本太高，现阶段不碰。
- CLI 侧对应 `--check-update`，`--json` 输出 `{current, latest, url, newer}`，与 `--help --json` 的 schema 保持同一套。

### M5-2 安装器（自己做）

- 必须排在 M5-1 之后：安装器一旦接管 PATH，首次启动就该按上面的 `registered` 判断自然跳过。顺序反了会出现「安装器问一次、首次启动又问一次」。
- 要做的：写 HKCU PATH（调 `path_env`，别用 NSIS 的 `EnVar` 插件另写一份）、注册卸载项、卸载时移除 PATH 条目并清掉 AppData 私有目录（便携 Python + winlibs 一百多 MB，卸载不清会被骂）。
- 候选 Tauri 2 自带 NSIS / WiX，倾向 NSIS（体积小、中文路径少踩坑）。CI 出包，产物给 sha256——DSH 插件下载 exe 时要校验，这一环就此打通。
- 不要默认装到 `Program Files`：需要 UAC，而环境自举是往 AppData 写的，装两处会让「私有目录」这条边界变糊。
- 便携版（解压即用）和安装版要并存，所以 M5-1 的询问逻辑不能因为有了安装器就删掉。

## 计划外已交付：人民的意见（反馈通道）

不在上面三个模块里，是后来加的，单独记账，免得下次对账被当成跑偏。

- **桌面端**：项目配置外的独立反馈页——反馈内容、必填回信邮箱、附带环境信息/最新日志（INFO/WARN/ERROR 保留，进度噪声剔除）、日志预览、发送后弹「同志您好！感谢您的反馈。我们将尽快解决您的诉求！」
- **接收端**：Cloudflare Pages Functions（`/api/feedback`）写入 KV，同时用 Email Sending 发邮件到工坊邮箱；失败不影响入库
- **后台**：`/api/feedback?token=...` 管理页，搜索、版本筛选、导出 JSON、详情抽屉、删除
- **文档**：`nuitka-rs/server/feedback-pages/README.md`

## 计划外已交付：CLI 层补齐（0.3.5）

同样不在三个模块里，是接 DSH 插件那条线顺手补的，记账用。

- `src/cli/spec.rs` 成为唯一事实源：参数表、退出码、示例、分组都写在一处，`--help` 文本与 `--help --json` 由它生成，杜绝「文档说有、程序没有」
- **所有带输出的命令都支持 `--json`**：help / version / check / listPresets / preview / saveConfig，外加用法错误也吐 JSON、`--build/--scan/--install` 原有；`features` 里 `events` / `cancel_file` 如实标 `false`
- `--path add|remove|status`：把 exe 目录写进 HKCU 的 Path，保留原值类型（`REG_SZ` / `REG_EXPAND_SZ`），写后广播 `WM_SETTINGCHANGE`，可原样撤回
- 顺手修的短板：help 首行带版本号、`--strict` 入表、二选一关系进文本与 JSON、`--timeout` 写明范围、拼错给 Levenshtein ≤2 建议（`--hlep` → 「是不是 --help？」）

## 剩余待办

- **M4 核心**：Nuitka 输出逐行推到界面（现在只推进度，日志落盘）
- **杀软提示**：完成页加一行小字，提示把输出目录加白名单
- **中文路径策略拍板**：保持「默认关闭的失败救援」，还是改成始终生效
- **M3**：指令库 / 画布 / 实时命令预览
- **设置页「命令行入口」开关**：配合 M5-1，否则「不再提示」是单向门
- **M5**：首次启动询问 PATH → 检查更新 → 安装器（见上一节）
- **文档对账**：`docs/CLI.md`、`docs/CLI详细上手说明.md` 仍是手抄副本，缺 `--install`、缺退出码 13 与 30–37、缺 `--path`、缺各命令的 `--json` 形状。建议改成由 `--help --json` 生成，别再手工同步。
- **`--events` / `--cancel-file`**：给 DSH 插件用的长任务托管能力，`spec.rs::features()` 里现为 `false`，未做（要改 `build.rs` 的调度）

---

本文档 2026-12-06 按现状修订（新增 M5），原稿由 蓝色大肥鱼（DeepSeek） 整理生成。
