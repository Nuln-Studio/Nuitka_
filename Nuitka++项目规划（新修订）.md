# Nuitka++ 开发规划

> 2026-12-04 按当前代码修订。基线：版本 0.3.5，`cargo test --lib` 176 passed / 5 ignored，`cargo clippy --all-targets -- -D warnings` 全绿。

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

## 计划外已交付：人民的意见（反馈通道）

不在上面三个模块里，是后来加的，单独记账，免得下次对账被当成跑偏。

- **桌面端**：项目配置外的独立反馈页——反馈内容、必填回信邮箱、附带环境信息/最新日志（INFO/WARN/ERROR 保留，进度噪声剔除）、日志预览、发送后弹「同志您好！感谢您的反馈。我们将尽快解决您的诉求！」
- **接收端**：Cloudflare Pages Functions（`/api/feedback`）写入 KV，同时用 Email Sending 发邮件到工坊邮箱；失败不影响入库
- **后台**：`/api/feedback?token=...` 管理页，搜索、版本筛选、导出 JSON、详情抽屉、删除
- **文档**：`nuitka-rs/server/feedback-pages/README.md`

## 剩余待办

- **M4 核心**：Nuitka 输出逐行推到界面（现在只推进度，日志落盘）
- **杀软提示**：完成页加一行小字，提示把输出目录加白名单
- **中文路径策略拍板**：保持「默认关闭的失败救援」，还是改成始终生效
- **M3**：指令库 / 画布 / 实时命令预览
- **发布流程**：安装包与「检查更新」入口（按钮现在禁用）

---

本文档 2026-12-04 按现状修订，原稿由 蓝色大肥鱼（DeepSeek） 整理生成。
