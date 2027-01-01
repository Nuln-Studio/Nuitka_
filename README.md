<p align="center">
  <img src="nuitka-rs/icons/icon.png" width="112" height="112" alt="Nuitka++">
</p>

<h1 align="center">Nuitka++</h1>

<p align="center">
  <b>Read in English</b>: <a href="README.Eng.md">English</a>
</p>

<!-- 徽章梯形：2-3-2-1，上宽下窄 -->
<p align="center">
  <a href="https://www.microsoft.com/windows"><img src="https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011-0078D6.svg?logo=windows&style=flat-square&labelColor=555" alt="Windows 10 / 11"></a>&nbsp;&nbsp;<a href="https://nuitka.net/"><img src="https://img.shields.io/badge/Compiler-MSVC%20%7C%20MinGW-5C2D91.svg?style=flat-square&labelColor=555" alt="MSVC / MinGW"></a><br>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-1.75+-orange.svg?logo=rust&style=flat-square&labelColor=555" alt="Rust 1.75+"></a>&nbsp;&nbsp;<a href="https://tauri.app/"><img src="https://img.shields.io/badge/Tauri-2.0-24C8DB.svg?logo=tauri&style=flat-square&labelColor=555" alt="Tauri 2.0"></a>&nbsp;&nbsp;<a href="https://www.python.org/"><img src="https://img.shields.io/badge/Python-3.8%2B-3776AB.svg?logo=python&style=flat-square&labelColor=555" alt="Python 3.8+"></a><br>
  <a href="https://developer.microsoft.com/microsoft-edge/webview2/"><img src="https://img.shields.io/badge/Runtime-WebView2-24C8DB.svg?logo=microsoftedge&style=flat-square&labelColor=555" alt="WebView2"></a>&nbsp;&nbsp;<a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-blue.svg?style=flat-square&labelColor=555" alt="GPL-3.0"></a><br>
  <a href="https://github.com/Nuln-Studio/Nuitka_/pulls"><img src="https://img.shields.io/badge/PRs-welcome-brightgreen.svg?style=flat-square&labelColor=555" alt="PRs Welcome"></a>
</p>

***
**从零构建PythonEXE程序，即使你没有Python，即使你没装nuitka，即使你没有适合的C编译器，都可以用Nuitka++来一键解决！**



<!-- 下载入口：看完使用说明再给按钮 -->
> [!TIP]
> **当前版本：0.5.6-21（Beta）** · 图形编程模式与极端模式已上线
>
> [GitHub Releases](https://github.com/Nuln-Studio/Nuitka_/releases) 取最新那个 `.exe`，可直接安装；GitHub 打不开就换 [Gitee 镜像](https://gitee.com/nuln-studio/Nuitka_)（发行版还没往那边传，需要自己编译）。
>
> [![Nuitka 官网](https://img.shields.io/badge/Nuitka-官网-F5A623.svg?style=flat-square&labelColor=555)](https://nuitka.net/) [![Nuitka 仓库](https://img.shields.io/badge/Nuitka-仓库-181717.svg?logo=github&logoColor=white&style=flat-square&labelColor=555)](https://github.com/Nuitka/Nuitka)<br>[![下载最新版](https://img.shields.io/badge/下载-Nuitka%2B%2B%20最新版-2ea44f.svg?style=for-the-badge&logo=github&logoColor=white)](https://github.com/Nuln-Studio/Nuitka_/releases)&emsp;[![Gitee 镜像](https://img.shields.io/badge/Gitee-代码镜像-C71D23.svg?style=for-the-badge&logo=gitee&logoColor=white)](https://gitee.com/nuln-studio/Nuitka_)
>
>`软件下载完成后，如果你的环境不完整，点击准备环境或立刻准备环境，随后按需选择Python版本或C编译器种类(3.13 及以上只能用 MSVC；3.12 及以下 MSVC 和 winlibs 都行，其中 3.12 推荐 MSVC、3.11 及以下推荐 winlibs)，确认即可开始自动帮您配置环境`

| 你的环境还不错 | 你的环境不咋地 |
| -- | -- |
| ![不错](docs/screenshots/haibucuo.png) | ![不咋地](docs/screenshots/buzadi.png) |
***


内核是 [Nuitka](https://nuitka.net/)，外壳是 Tauri 2 + Rust

环境检查通过后，在模式选择里选「标准模式」或「图形编程模式」。不想记参数就用图形模式：把积木拖进搭建区，右侧生成并复制命令；也可以继续用标准表单。

![配置页](docs/screenshots/config.png)

## 能做什么

- **环境自检**：找 Python / Nuitka / MSVC / winlibs gcc，缺什么补什么（下载便携 Python、镜像源装 Nuitka、触发 winlibs 下载或者无人值守安装MSVC）
- **真编译验证**：准备完会真编一个 hello 程序并运行它，跑通才算「优秀」，只看版本号最多算「待验证」
- **一键打包**：单文件 exe 或单目录，支持程序图标、控制台窗口开关、附加参数、附加数据（qss / 配置 / 资源目录）
- **图形编程模式（RC.2）**：把 Nuitka 参数当积木拖进搭建区；支持搜索、排序、拖回积木库、拖进垃圾桶（必选积木不可删），冲突自动变灰，右键看参数详情；右侧手动刷新并复制命令
- **极端模式（RC.1）**：签完风险协议、滑块拖到底、再点确认才能启用；每次打包前问一次「本次要什么」（压体积 / 加速度 / 均衡），按选择对产物做剥 / 关 / 删 / 压，每档过四道门禁，任一道不过就整档回滚
- **两种模式双向同步**：图形里的积木切回标准模式仍保留；标准模式里的额外参数进入图形模式会尽量转成积木；预设管理和配置导入导出仍从「完整设置」进入
- **打包预设**：内置 9 套（控制台、调试、PySide6、PyQt6、Tkinter、Pygame、带数据文件桌面、管理员权限、桌面发布版），JSON 完整覆盖表单字段并支持 `tags` / `platforms` / `extends` 继承
- **打包后自检**：真跑一次产物，缺包或一启动就崩会当场报原因，不再「打包成功但双击没反应」
- **只给进度，不刷日志**：打包时是进度环 + 阶段文字，出错弹窗给原因；完整输出在程序目录的 `nuitka-rs.log`
- **中文路径救援**：打包失败且脚本/输出/临时目录含中文时，可在设置里打开「自动换纯英文工作区重试」（默认关闭，结束自动清理）
- **人民的意见**：标准模式和图形模式共用同一张整页反馈页，附带脱敏后的环境与日志，直接提交到工坊；入口在工作台、图形设置和标准设置页
- **检查更新**：启动时默认自动检查（可在设置的「启动与更新」里关闭）：先显示转圈窗口，自动识别当前是 tag 发布版还是自编译版，再和对应通道的最新版本比较；发现新版本提示前往 GitHub Releases，没有新版本或检查失败会在 5 秒后自动进入主界面，也可以点「直接进入」跳过；关于页的手动「检查更新」仍会读取仓库根目录的 [versions.json](versions.json)（Gitee / GitHub raw 依次尝试，都失败时提示读取失败并给出发布页入口，不再内置离线清单），按 Release 已发布 / Release 未发布 / Beta 版 / Beta 调试版（自编译）分组列出全部版本，最新已发布版本放大高亮，给出推荐与下载入口

首次启动先做一轮环境检查，够格才放你进去：

![启动检查](docs/screenshots/wizard.png)

| 打包中 | 完成 |
| --- | --- |
| ![打包中](docs/screenshots/building.png) | ![完成](docs/screenshots/done.png) |

## 图形编程模式（RC.2）

环境检查通过后，在模式选择里选择「图形编程模式」。左侧是可按中文名或参数名搜索的积木库，中间是搭建区，右侧是命令预览和工作台；积木可以拖入、排序、拖回积木库，或者拖进垃圾桶删除。必选积木可以排序，但不能删除。

![图形编程模式](docs/screenshots/graph-mode.png)

- 拖拽时原件会变淡，悬浮块带果冻式跟手、挤压和回弹，搭建区显示落点线。
- 积木冲突会自动变灰或禁止放入；Nuitka 当前版本不支持的参数默认隐藏，可以在积木库底部打开。
- 右键任意积木会调出参数详情，并带 Nuitka 官方文档链接；左上角积木搜索支持中文标题和参数本名。
- 切换回标准模式时，积木会同步成配置表单；标准模式里的 `extra` 参数会尽量还原成积木，无法识别的原样保留。
- 预设管理和配置导入导出仍在图形设置的「常规」→「完整设置」里，界面尚未单独提供预设面板。

完整操作见 [docs/图形编程模式.md](docs/图形编程模式.md)。

## 极端模式（RC.1）

设置 →「实验性」里有一个开关。它不是那种勾一下就完事的选项，得走完三步：**把风险协议滚到最底 → 把滑块从最左拖到最右 → 点红色确认按钮**。任何一个条件没满足，按钮就是灰的。

启用之后，每次开始打包都会先问一句「这次要什么」：

| 本次目标 | 取舍 |
| --- | --- |
| 压体积 | 体积优先，容忍启动变慢 |
| 加速度 | 启动优先，容忍体积大一点 |
| 均衡 | 两边都不吃亏 |

这个选择只对这一次打包生效，不记忆、不写进项目文件。

**它到底对产物做什么**（完整说明见 [docs/禁忌模式.md](docs/禁忌模式.md)）：

- **量**：先按顶层包聚合产物体积，出一张 `numpy 61.2MB / Qt6 48.7MB / 其余 9.3MB` 这样的表，再决定动谁
- **剥**：按静态导入闭包裁模块——整包、子包、C 扩展、单个 `.py` 逐级往下，而不是背一份「这几个包应该没用」的名单
- **关**：编译期把解释器的可选能力摘掉（断言、文档字符串、`site` 初始化、运行时注解）
- **删**：构建后从产物里删构建元数据（`.pyi`/`.h`/`.lib`/`.pdb`/`.dist-info`）、测试与文档、未触达的扩展与 DLL
- **压**：单文件压缩、静态资源去重、可选的 stdlib 打包

每一档都要过四道门禁（结构 / 启动 / 能力 / 环境），任何一道不过就**整档从备份回滚**，报告里写明是哪一项没过；每条删除都必须能回答「为什么删它」。

极端模式只动 `--output-dir` 里那份产物，源码、项目配置和 `python3xx.dll` 都不碰。它目前是 RC.1（候选发布）：裁剪后的产物出问题时往往没有明确报错，定位成本高于常规产物，正式交付前请在测试环境完整跑一遍。

## 命令行（批量打包）

还是这一个 exe：不带参数双击打开界面，带参数就是命令行。把界面上的选项存成一份 JSON
（`--saveConfig`），之后批量时只换脚本路径（`--useConfig`）。

```powershell
nuitka-rs.exe --build app.py --onefile --windowed --out dist
nuitka-rs.exe --preset gui-pyside6 --build app.py --out dist
nuitka-rs.exe --saveConfig dist\打包配置.json --build app.py --onefile
Get-ChildItem tools\*.py | ForEach-Object {
    nuitka-rs.exe --useConfig dist\打包配置.json --build $_.FullName --out dist
}
nuitka-rs.exe --check
```

PowerShell 不打印退出码（要看 `$LASTEXITCODE`）；批量循环里每条命令后面最好加
`if ($LASTEXITCODE -ne 0) { throw }`，不然中间某次打包失败会被下一次的 0 盖过去。

命令行分支在进入图形界面之前就分流：不初始化 Tauri、不抢单实例锁、不弹对话框。
参数、配置文件字段、退出码和批量示例见 [docs/CLI.md](docs/CLI.md)。

预设显示在项目配置页最下方，可在设置里关掉；设置页的「预设 JSON」可以打开目录或导入外部配置。
套用预设时会要求补全公司名、产品名、文件版本和产品版本（版权可空），下方会显示将执行的命令。

预设 JSON 与导出配置同格式，另带 `name`、`description`、`tags`、`platforms`、`extends` 元数据；`form` 覆盖全部字段，插件写在 `plugins` 数组。`extends` 填基础预设的文件名或中文名，子预设只需写差异字段，支持链式继承；缺失基础、循环继承、未知字段、非法取值或冲突组合会被标为无效并阻止套用。例如：

```json
{
  "tool": "Nuitka++",
  "name": "我的 PyQt 工具",
  "extends": "gui-pyqt6",
  "tags": ["gui"],
  "platforms": ["windows"],
  "form": {
    "console": "force",
    "include_data_dirs": ["assets=assets"]
  }
}
```

## 环境要求

| 项 | 要求 |
| --- | --- |
| 系统 | Windows 10 / 11 x64 |
| Python | 3.8 及以上，推荐 3.11 及以上(程序可装) |
| 编译器 | MSVC 或 Nuitka 自带的 winlibs，二选一(程序可装) |
| 运行时 | WebView2 Runtime(Win10/Win11 自带) |

## 构建

```bash
cd nuitka-rs
cargo build          # 或 cargo run
cargo test --lib     # 单元测试
```

构建产物目录在 [`nuitka-rs/.cargo/config.toml`](nuitka-rs/.cargo/config.toml) 里指向 `D:/cargo-target/nuitka-rs`，换机器记得改这一行，或者在 IDE 里设 `CARGO_TARGET_DIR`。

单元测试之外还有几个会真编译一个 exe 的测试，默认跳过，需要本机环境齐全（比较慢，会真的调 MSVC）：

```bash
cargo test -- --ignored --nocapture
```

## 目录

```
nuitka-rs/
├── src/nuitka/       # 内核：组件集 + 准备环境 + 打包执行
├── src/ui/           # 外壳：Tauri 命令与前端
│   └── web/          # index.html / style.css / js / views / styles / contrib
├── icons/            # 应用图标（自绘占位图标，tauri.conf.json 已引用）
├── presets/          # 内置打包预设（JSON）
├── server/           # 反馈接收端：Cloudflare Pages Functions / Worker
└── capabilities/     # 窗口权限
```

完整目录树和设计约定见 [项目结构.md](项目结构.md)。

## 文档

| 文档 | 内容 |
| --- | --- |
| [项目结构.md](项目结构.md) | 目录树、分层约定、思维导图 |
| [Nuitka++项目规划（新修订）.md](Nuitka++项目规划（新修订）.md) | 产品原则与阶段规划 |
| [python_discovery.md](nuitka-rs/src/nuitka/python_discovery/python_discovery.md) | Python 探测：注册表 / PATH / 常见目录 |
| [scannuitka.md](nuitka-rs/src/nuitka/scannuitka/scannuitka.md) | Nuitka 探测与版本矩阵 |
| [scanmsvc.md](nuitka-rs/src/nuitka/scanmsvc/scanmsvc.md) | MSVC 探测与版本要求 |
| [scangcc.md](nuitka-rs/src/nuitka/scangcc/scangcc.md) | gcc / winlibs 探测与 PATH 冲突判定 |
| [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) | 贡献指南：分支命名、提交规范、质量门、代码约定 |
| [docs/CLI.md](docs/CLI.md) | 命令行参数、配置文件格式、退出码与批量示例 |
| [docs/CLI详细上手说明.md](docs/CLI详细上手说明.md) | 命令行从零上手：环境检查、最小例子、配置文件、CI 与退出码 |
| [docs/图形编程模式.md](docs/图形编程模式.md) | 图形编程模式：入口、拖拽与垃圾桶、参数文档、和标准模式的同步 |
| [docs/禁忌模式.md](docs/禁忌模式.md) | 极端模式：剥 / 关 / 删 / 压四类动作、目标与档位、四道门禁与回滚、报告与审计 |
| [docs/预设测试报告.md](docs/预设测试报告.md) | 9 套内置预设的列表校验、命令预览、真实编译与继承机制测试记录 |
| [更新摘要.txt](更新摘要.txt) | 各版本更新摘要（最新条目 0.5.6-21） |
| [versions.json](versions.json) | 版本清单：各版本分类、推荐与下载入口（程序内「检查更新」的数据源） |
| [server/feedback-pages/README.md](nuitka-rs/server/feedback-pages/README.md) | 反馈接收端：Pages Functions、KV、邮件通知与管理页 |
| [docs/改进计划.md](docs/改进计划.md) | 待修 Bug、小功能清单与质量门 |
| [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) | 行为准则 |

## 一些实现上的取舍

- **编译器必须显式指定**：Nuitka 在 Windows 上默认走 MinGW，会无视已经验证过的 MSVC，所以打包时一律传 `--msvc=<版本>`；这个版本号是从扫描结果里取的，不是 `latest`（Nuitka 认不出比它新的 VS）。
- **失败自动降级**：MSVC 编译失败且本机有 Nuitka 缓存的 winlibs 时，自动换 `--mingw64` 重试一次。
- **下载要校验**：优先比对上游的 sha256，没有就验证压缩包完整性；解压先落到 staging，确认有 `python.exe` 才改名成正式目录。
- **同一时间只跑一个**：准备环境有目录锁，程序本身是单实例。

## 版本清单与检查更新

程序「关于」页的「检查更新」读取仓库根目录的 [versions.json](versions.json)，不内置离线副本：

程序启动时默认也会自动检查一次，可在设置 →「启动与更新」关闭。自动检查先显示转圈窗口；发现新版本会提示前往 GitHub Releases 下载，没有新版本或检查失败会在 5 秒后自动进入主界面，也可以随时点「直接进入」。

检查会自动识别当前构建通道：当前版本在清单里有 Release tag 时按 **tag 发布版** 处理，只和最新已发布版比较；没有 tag 时按 **自编译版** 处理，和最新源码版比较（清单里没有的版本按未收录版本、同样看最新源码版）。这样 tag 发布版不会被更新的 beta-debug 源码版误提示升级。

- Gitee raw：`https://gitee.com/nuln-studio/Nuitka_/raw/master/versions.json`
- GitHub raw：`https://raw.githubusercontent.com/Nuln-Studio/Nuitka_/master/versions.json`

读取顺序为 Gitee → GitHub；两个来源都失败时，界面提示读取失败，并给出 GitHub Releases / Gitee 仓库入口。

`versions.json` 顶层字段：`schema`（当前 1）、`latest`（最新源码版本）、`recommended`（推荐版本，通常是已发布的那个）、`recommendation`（推荐文案）、`sources`（两个 raw 链接）和 `releases`。每个版本用 `category` 分类：

| category | 含义 |
| --- | --- |
| `release-published` | Release 已发布：正式版本号，且已经发布过 Release |
| `release-unpublished` | Release 未发布：已有正式版本号，但还没有发布 Release |
| `beta` | Beta 版：已经发布到 Releases 的 Beta 版本 |
| `beta-debug` | Beta 调试版（自编译）：源码里的 Beta 版本，未发布 Release |

已发布版本还要填 `release` 对象（`tag` / `url` / `asset` / `publishedAt`，Gitee 发布页可填 `gitee`）。后端按版本号从新到旧排序；界面把推荐（已发布）版本所在分组排第一，最新自编译版所在分组紧随其后，并只放大高亮最新已发布版本。

发新版时：在 `releases` 顶部加一条、更新 `latest` / `recommended` / `recommendation`，然后推送到 Gitee 和 GitHub。raw 有缓存（Gitee 约 1 分钟、GitHub 最长约 5 分钟），刚推送完可能要等一会儿才会生效。

## 已知限制

- 单文件模式下，脚本里用相对路径读的 qss / 配置 / 资源要按 `__file__` 定位：数据运行时解压到临时目录，打包器不会改进程的当前目录；不想改代码就用单目录
- MSVC 装完后要重启程序（有时要重启系统）才能扫到新工具集，没有自动复检
- VS 版本比 Nuitka 已知列表还新时可能识别失败，可用环境变量 `NUITKA_RS_MSVC=14.50` 钉死版本
- 图形模式的积木顺序是图形界面的编辑状态；切回标准模式再回来时，参数本身会保留，但视觉顺序会按标准表单的顺序重建
- 图形模式的预设管理、配置导入导出仍从「完整设置」进入
- 极端模式处于 RC.1：四道门禁能拦住结构性损坏，但裁剪后的产物若出问题，现象通常缺少明确报错，定位与复现成本高于常规产物
- 极端模式的开关状态存在本地 `forbidden.ack.json`（协议版本 + 确认时间 + 正文摘要，不联网）；协议正文一改，版本号 +1，会要求重新确认
- 关掉极端模式不会回滚已经生成的产物，要拿到常规产物得重新打包
- 界面暂无深色/浅色切换，只有浅色（以后会做吧）

## 参与贡献

欢迎 PR。不是只有代码才算：一个能复现的 Issue、一段日志、一张界面截图、一句文档表述的纠正，都是贡献。仓库采用 GPL-3.0，提交即视为同意以同一协议发布。

动手之前，这几份建议先看一遍：

| 文档 | 什么时候看 |
| --- | --- |
| [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) | 第一次提 PR 前。分支命名、提交规范、质量门、代码约定全在里面 |
| [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) | 技术可以吵，人不能踩。这条线的具体写法在这里 |
| [.github/pull_request_template.md](.github/pull_request_template.md) | 提 PR 时自动带出来，Checklist 逐条打勾 |
| [.github/ISSUE_TEMPLATE/bug_report.yml](.github/ISSUE_TEMPLATE/bug_report.yml) | 报 Bug 时会问你要 `nuitka-rs.log`，以及 Python / 编译器版本 |

提 PR 前至少跑一遍质量门：

```bash
cd nuitka-rs
cargo build && cargo test --lib
```

只想改文档也行。这个仓库是中文为主、英文同名加 `.Eng.md`（`README.Eng.md`、`docs/CONTRIBUTING.Eng.md`），改一份记得同步另一份。


---
> [!WARNING]
> **需要注意的是，我们团队拒绝接受任何 Claude 以及其公司有关的内容**：PR、Issue、评论、文档、工具链；带 `Anthropic` 字样的 PR 或 issue 直接退回。细则见 [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) 的「AI 提交政策」。
>
> 只针对 PR 及 issue 相关贡献，我们的软件支持打包 Claude 相关内容，您的体验不会受到任何限制。

---
协议仍是 GPL-3.0，但我们另挂了一份 [MITNC-1.0 立场声明](NOTICE.md)：不欢迎本项目被拿去训练 Anthropic 的模型。那份声明的法律边界写得很明白，值得看一眼。

## 版本号说明

对外 Release 与源码版本是两套编号：仓库 `Cargo.toml` 与程序「关于」页显示的是源码版本（当前 `0.5.6-21`），随每次构建递增；Release 页的安装包按对外编号发，两者不对应同一个数字。装哪个看 Release 说明，程序内部是哪个版本看「关于」页。
