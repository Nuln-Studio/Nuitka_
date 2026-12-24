# Nuitka++ 命令行

**Read in English**:
[English](CLI.Eng.md)

图形界面适合一次一次地打包；命令行适合**一次配置、反复批量打包**，也适合放进 CI。

命令行不是另写的一套东西：它调用的是同一个内核（环境探测、编译器选择、Nuitka 参数、日志），
只是把界面上的勾选项换成了参数，把「上次的设置」换成了 JSON 配置文件。

## 一个 exe，两种模式

没有第二个程序：**`nuitka-rs.exe` 不带参数就是图形界面，带 `-` 开头的参数就是命令行。**

| 启动方式 | 行为 |
| --- | --- |
| 双击 / 不带参数 | 打开图形界面（启动后自动关掉控制台窗口） |
| `nuitka-rs.exe --check` 等 | 命令行，不初始化 Tauri、不抢单实例锁、不弹对话框 |

为了让脚本能可靠地等它结束、拿到退出码、接住 stdout，程序是**控制台子系统**。
所以双击打开界面时会先闪一下黑框，程序启动后立刻关掉——这是单 exe 的取舍：
另一种是不闪（图形子系统），但 PowerShell/cmd 不会等它，`$LASTEXITCODE` 拿不到，批量脚本就没法用。

命令行输出随时可以用 `--out-file <文件>` 落一份到文件里，方便留档或事后查看。

> **极端模式不在命令行里。** 剥 / 关 / 删 / 压四类动作目前只由界面的目标弹窗驱动，CLI 的构建请求一律按普通构建处理；要用极端模式就开界面跑那一次。

## 预设

程序首次运行会在 **exe 同目录的 `presets\`** 下生成一套内置预设（普通 JSON，和「导出配置」同格式）。
`--preset` 就是套用其中一份；`--listPresets` 列出当前有哪些。

```powershell
nuitka-rs.exe --listPresets
nuitka-rs.exe --preset gui-pyside6 --build app.py --out dist
nuitka-rs.exe --saveConfig presets\我的预设.json --build app.py --onefile
```

内置的几份（中文名就是显示名，括号里是文件名；`--preset` 两种都认）：

| 预设 | 用途 |
| --- | --- |
| 控制台程序（`console-tool`） | 单文件、保留控制台 |
| PySide6 图形界面（`gui-pyside6`） | 单文件、隐藏控制台、`--enable-plugin=pyside6` |
| PyQt6 图形界面（`gui-pyqt6`） | 单文件、隐藏控制台、`--enable-plugin=pyqt6` |
| Tkinter 桌面工具（`gui-tkinter`） | 单文件、隐藏控制台、`--enable-plugin=tk-inter` |
| Pygame 游戏（`pygame-game`） | 单文件、隐藏控制台（资源目录自行加 `--include-data-dir`） |
| 调试构建（`debug-standalone`） | 单目录、保留控制台、不试运行 |

- 预设就是普通文件，**可以直接编辑**；改坏了删掉它，下次启动会重新生成。
- 预设 JSON 里可以带高级字段：`company_name` / `product_name` / `file_version` /
  `product_version` / `copyright`，以及插件、数据目录等（见上面「高级参数」）。
- **图形界面套用预设时会强制弹窗补全文件信息**：公司名、产品名、文件版本、产品版本必填，
  版权可留空；填完才允许套用。项目配置页的预设区下方会显示套用后将执行的命令。
- 命令行 `--preset` 不弹窗（批量场景），需要时用 `--company` / `--file-version` 等参数，
  或直接写进预设 JSON。
- 想加自己的预设：把一份导出的配置 JSON 放进 `presets\` 也算；图形界面「设置 → 预设 JSON」
  里有「修改预设」（打开目录）和「导入预设」（把外部 JSON 复制进来）。
- 图形界面「设置 → 行为开关 → 启用预设」默认打开；关掉只是项目页不显示预设，命令行不受影响。
- 优先级：**默认值 → 预设 → `--useConfig` → 其余命令行参数**。
  所以 `--preset gui-pyside6 --build app.py --out dist` 只覆盖脚本和输出目录。

## 环境前提

命令行**只负责打包，不负责装环境**。第一次使用请先用图形界面点一次「准备环境」，
或者用 `--check` 看缺什么：

```powershell
nuitka-rs.exe --check
```

退出码 0 表示可以直接打包。

## 快速上手

[快速上手](CLI详细上手说明.md)

## 命令

| 参数 | 说明 |
| --- | --- |
| `--scan` | 扫描 Python / Nuitka / MSVC / gcc，打印完整报告 |
| `--check` | 只判断环境是否就绪，结果看退出码 |
| `--strict` | 配合 `--check`：要求「编译自检通过」，否则退出码 14 |
| `--build <脚本.py>` | 打包这个脚本（也可以直接写 `nuitka-rs.exe app.py`） |
| `--preview` | 打印将执行的 Nuitka 命令，不真的打包 |
| `--useConfig <路径>` | 读取 JSON 配置，可以是文件，也可以是目录 |
| `--saveConfig <路径>` | 把当前生效配置保存成 JSON，可以是文件，也可以是目录 |
| `--help`, `-h` | 帮助 |
| `--version`, `-V` | 版本号 |

## 打包选项

不写就用配置文件里的值；配置里没有就用默认值。

| 参数 | 取值 | 默认 | 说明 |
| --- | --- | --- | --- |
| `--out <目录>` | 目录 | 脚本所在目录 | 产物输出位置 |
| `--name <名字>` | 文件名（不含扩展名） | 脚本名 | 产物名 |
| `--icon <图标.ico>` | `.ico` 文件 | 无 | 程序图标 |
| `--onefile` | — | ✓ | 单文件 exe |
| `--standalone` | — | | 单目录 |
| `--console` | — | | 显示控制台窗口 |
| `--windowed` / `--no-console` | — | ✓ | 隐藏控制台窗口 |
| `--python <python.exe>` | 解释器绝对路径 | 自动选择 | 用哪个 Python 来解释并打包 |
| `--compiler <值>` | `msvc`、`msvc:14.50`、`gcc`、`auto`，或安装路径 | 自动检测 | 指定编译器后端 |
| `--extra <参数>` | 字符串 | 空 | 原样追加给 Nuitka 的参数 |
| `--no-smoke` | — | 开启试运行 | 打包后不运行一次产物 |
| `--no-degrade` | — | 开启自动降级 | 内存不足时不自动关压缩、不压并行数 |
| `--no-download` | — | 允许 | Nuitka 不自动下载缺失组件 |
| `--timeout <秒>` | 1-604800 | 不限 | 整次打包（含重试）的总时长上限，到点连 Nuitka 的进程树一起结束；只对命令行生效 |

高级参数（可重复的项可以写多次；写进配置后会被记住）：

| 参数 | 说明 |
| --- | --- |
| `--plugin <名字>` | 启用 Nuitka 插件（`pyside6` / `pyqt6` / `tk-inter` …） |
| `--include-package <包>` | 强制包含某个包 |
| `--include-module <模块>` | 强制包含某个模块 |
| `--include-data-dir <源=目标>` | 把整个目录打进产物；相对源路径按脚本目录解析，只写名字（`UI`）等于 `UI=UI` |
| `--include-data-file <源=目标>` | 把单个文件打进产物；规则同上 |
| `--uac-admin` | 启动时请求管理员权限 |
| `--uac-uiaccess` | 请求 UI 辅助功能权限 |
| `--company <名称>` | 文件属性里的公司名 |
| `--product <名称>` | 文件属性里的产品名 |
| `--file-version <x.y.z.w>` | 文件版本 |
| `--product-version <x.y.z.w>` | 产品版本 |
| `--copyright <文本>` | 版权信息 |
| `--jobs <N>` | 并行编译线程数（1-128，默认按内存自动） |
| `--no-compression` | 单文件模式强制不压缩 |
| `--lto` / `--no-lto` | 链接时优化开关 |

这些都会写进 `--saveConfig` 生成的配置，`--useConfig` / `--preset` 读回来继续用。
图形界面表单只直接展示「附加数据」里的数据目录/文件，其余（插件、包、UAC、版本信息等）从配置/预设导入时会原样带给打包。

`--compiler` 里的路径（VS 安装根、winlibs 目录、`cl.exe`）会被翻译成实际要用的后端；
`msvc:14.50` 这种写法会原样传给 Nuitka 的 `--msvc=`，用来绕开「版本太新认不出」的问题。

## 输出

| 参数 | 说明 |
| --- | --- |
| `--json` | 结果只输出 JSON 到 stdout，进度改走 stderr，方便脚本解析 |
| `--quiet`, `-q` | 不打印进度（结果仍然输出） |
| `--out-file <文件>` | 同时把输出写进文件；UTF-8 带 BOM，PowerShell / 记事本直接可读 |

各命令的 `--json` 结果：

- `--scan --json`：`{ tool, schema, status, report, pythons, nuitka, msvc, gcc }`，`schema` 目前是 `1`。
- `--check --json`：环境状态对象（同 `status` 字段）。
- `--build --json`：`{ schema, ok, exit, kind, target, seconds, detail, notices, escaped_to, log, tail }`；
  `escaped_to` 是走了纯英文工作区时的路径（没走是空串），`log` 是完整日志路径，
  `tail` 是最后 20 行输出（每行截到 400 字）——结果本身就够判断，细节再去读 `log`。
- `--useConfig --json`：规范化后的配置（和配置文件同格式）。

## 配置文件

配置文件和图形界面的「导出配置 / 导入配置」是**同一份格式**，可以互导：

```json
{
  "tool": "Nuitka++",
  "version": 1,
  "saved_unix": "1795836295",
  "form": {
    "script": "D:\\project\\app.py",
    "out_dir": "D:\\project\\dist",
    "name": "",
    "icon": "",
    "mode": "onefile",
    "console": "disable",
    "progress": true,
    "download": true,
    "smoke": true,
    "python_hint": true,
    "degrade": true,
    "ascii_retry": false,
    "include_data_dirs": [],
    "include_data_files": [],
    "extra": ""
  },
  "python": "C:\\Users\\me\\AppData\\Local\\Nuitka++\\python\\3.12\\python.exe",
  "compiler": ""
}
```

| 字段 | 说明 |
| --- | --- |
| `tool` | 固定 `Nuitka++`，防止误用别人的 JSON |
| `version` | 配置格式版本，目前 `1`；比程序新会拒绝导入 |
| `form.script` | 入口脚本（绝对路径最稳） |
| `form.out_dir` | 输出目录；空表示脚本所在目录 |
| `form.mode` | `onefile` 或 `standalone` |
| `form.console` | `force`（显示控制台）或 `disable`（隐藏） |
| `form.smoke` / `degrade` / `download` | 对应三个 `--no-*` 开关，`true` 为开启 |
| `form.ascii_retry` | 中文路径失败后自动换纯英文工作区重试；默认 `false`，目前只能从配置/预设带进来，没有对应命令行开关 |
| `form.include_data_dirs` / `form.include_data_files` | 附加数据，每项一条 `源=目标`，对应 `--include-data-dir` / `--include-data-file` |
| `python` / `compiler` | 解释器和编译器的绝对路径；空表示自动检测 |

规则：

- 保存时，`python` 会写成当前实际使用的绝对路径；`compiler` 只在能确定路径时才写。
- 读取时，配置里落到本机不存在的路径**不会拦你**，会打印一条提示，打包前自己确认。
- `--useConfig` 给目录时：优先找 `nuitka-config.json`，其次找目录里唯一的 `.json`；
  有多个 JSON 会报错并列出名字。
- `--saveConfig` 给目录（或带尾部斜杠）时，文件名是 `<脚本名>-配置.json`；
  给不带扩展名的路径会自动补 `.json`。

优先级从低到高：**默认值 → 配置文件 → 命令行参数**。
所以批量时 `--useConfig 公共配置.json --build 这个脚本.py` 就能只换脚本。

## 退出码

| 退出码 | 含义 |
| --- | --- |
| 0 | 成功 / 环境就绪 |
| 2 | 参数写错了（未知参数、缺值、互相矛盾） |
| 3 | 配置读不了 / 不是 Nuitka++ 的配置 / 版本太新 |
| 10 | 没找到 Python |
| 11 | 没找到 Nuitka |
| 12 | 有 Python 和 Nuitka，但缺可用编译器 |
| 14 | 环境就绪但没通过编译自检（仅 `--check --strict`） |
| 20 | 打包失败（含环境不全、脚本报错、Nuitka 失败） |
| 21 | 打包被取消（Ctrl+C、界面取消按钮） |
| 22 | 超过 `--timeout`，已终止 |

退出码是**进程退出状态**，PowerShell / cmd 不会把它打印出来：脚本里用 `$LASTEXITCODE`
（cmd 是 `%ERRORLEVEL%`）取。非零时程序会在 stderr 补一行 `[退出码] N`，那是给人看的提示，
判断成败仍然看退出码本身。

## 给外部程序调用（CI / 插件）

- **并发**：命令行不抢图形界面的单实例锁，多个 CLI 进程可以同时打包，互不阻塞。
  唯一要自己保证的是「两次打包别写同一个输出目录」；退出码 34 只出现在同一个进程内
  （界面模式下重复点开始），命令行不会碰到。
- **取消**：Ctrl+C 会先杀掉 Nuitka 的整棵进程树，再按 21 正常退出；被打包进程拉起的
  `cl.exe` / `scons` 不会留在后台。外部程序硬杀 `nuitka-rs.exe` 时，子进程挂在
  Job 对象上，会跟着本进程一起结束——所以插件侧直接杀直接子进程就够，不用自己 `taskkill /T`。
- **不闪窗**：用 `CREATE_NO_WINDOW` 起进程最干净；用「新建控制台」的方式起也不会闪
  （控制台里只有它自己时，程序会把窗口藏掉）。
- **超时**：`--timeout <秒>` 是整次打包的总预算（含 MSVC 失败重试、纯英文工作区重试），
  到点返回 22。外层自己的超时要留得比它宽一点，否则看不到 22。

## CI 示例

```yaml
- name: 打包
  shell: pwsh
  run: |
    nuitka-rs.exe --version
    nuitka-rs.exe --check
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    nuitka-rs.exe --useConfig 打包配置.json --build app.py --json --out-file result.json --timeout 1800
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
```

`--check` 的退出码适合直接当门禁；`--json` 的结果适合给下一步脚本读。
`--preview` 可以在真正打包前把命令打出来贴进构建日志，出问题能直接复现。

`--json` 别接 `| Out-File`：管道里 PowerShell 会按控制台代码页（中文系统多半是 936）解码程序的
UTF-8 输出，JSON 里的中文会变乱码，`Out-File` 还会写成 UTF-16。`--out-file` 由程序自己写
UTF-8（带 BOM），同时照常打到屏幕。

## 限制

- 命令行不负责安装 Python / Nuitka / MSVC，也不跑「准备环境」；需要时先用图形界面。
- `Ctrl+C` 先收掉 Nuitka 的进程树再按 21 退出；本进程被外部强杀时，子进程靠 Job 对象跟着结束（脱离 Job 的子进程不在保证范围内）。GUI 里请用取消按钮。
- 中文路径、空格路径都支持参数原样传入，但 Nuitka 自身对中文路径的兼容性不在本程序的保证范围内。
- `--json` 的字段只保证 `schema: 1` 内的语义；升级时会加 `schema` 版本。
