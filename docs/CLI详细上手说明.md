# Nuitka++ 命令行快速上手

**Read in English**:
[English](CLI详细上手说明.Eng.md)

同一个 `nuitka-rs.exe`：不带参数打开图形界面，带 `-` 开头的参数就是命令行。

命令行适合批量打包、放进 CI，也方便被别的程序（比如 DSH 插件）调用。

## 0. 先确认环境

干净机器先一条命令把环境装好（Python + Nuitka + 编译器一体，已装的自动跳过）：

```
./nuitka-rs.exe --install all --yes
```

再自检：

```
./nuitka-rs.exe --check
```

退出码 0 = 可以直接打包；不是 0 就看提示缺什么。PowerShell / cmd 不会把退出码打到屏幕上，
非零时程序会在 stderr 补一行 `[退出码] N`，但脚本里取值还是要用 `$LASTEXITCODE`（cmd 用 `%ERRORLEVEL%`）：



| 退出码 | 含义         |
| --- | ---------- |
| 0   | 环境就绪       |
| 10  | 没找到 Python |
| 11  | 没找到 Nuitka |
| 12  | 缺可用编译器     |
| 14  | 环境未验证（`--check --strict`） |

> `--check` 只报环境类问题；打包阶段的退出码见第 6 节完整码表。

想看完整诊断：`--scan --json`。

## 1. 最小可跑例子

新建一个 `hello.py`(文件要与工具exe所在目录的同级目录)：



```
print("hello")
```

一行打包成单文件 exe：



```
./nuitka-rs.exe --build hello.py --onefile --console --out dist
```

打完在 `dist\hello.exe`。想先看它会拼出什么 Nuitka 命令、不真打包，加 `--preview`：



```
./nuitka-rs.exe --build hello.py --onefile --console --preview --out dist
```

机器可读结果（给脚本 / 插件解析）加 `--json`，进度走 stderr，结果走 stdout（哪些命令支持它、能跟哪些参数叠，见第 7 节）：



```
./nuitka-rs.exe --build hello.py --onefile --console --no-smoke --out dist --json
```

> 脚本里如果有 
>
> `input()`
>
> 、弹窗、等待操作，别开试运行（默认开），加 
>
> `--no-smoke`
>
> ，否则试运行卡住会被判成打包失败。

## 2. 常用打包选项



```
./nuitka-rs.exe --build app.py --onefile --windowed --out dist --name MyApp --icon app.ico
```



| 参数                           | 说明                                     |
| ---------------------------- | -------------------------------------- |
| `--onefile` / `--standalone` | 单文件 / 单目录                              |
| `--console` / `--windowed`   | 显示 / 隐藏控制台                             |
| `--out <目录>`                 | 产物输出位置                                 |
| `--name <名字>`                | 产物文件名（不含扩展名）                           |
| `--icon <图标.ico>`            | 程序图标                                   |
| `--python <python.exe>`      | 指定解释器                                  |
| `--compiler <值>`             | `msvc`、`msvc:14.50`、`gcc`、`auto` 或安装路径 |
| `--extra <参数>`               | 原样追加给 Nuitka 的任何参数                     |
| `--no-smoke`                 | 打包后不试运行                                |
| `--jobs <N>`                 | 并行线程数（1-128，默认按内存自动）                   |
| `--timeout <秒>`              | 整次打包的总时长上限，到点连进程树一起结束（CI 里建议给一个） |

## 3. 预设

内置 6 份预设，`--preset` 套用，`--listPresets` 查看：



```
./nuitka-rs.exe --listPresets
./nuitka-rs.exe --preset gui-pyside6 --build app.py --out dist
```

预设就是普通 JSON，放在 exe 同目录 `presets\` 下，可以直接改，改坏了删掉会重新生成。

## 4. 配置文件：保存一份，反复用

打包时存一份配置：



```
./nuitka-rs.exe --build app.py --onefile --saveConfig build.json --out dist
```

之后只换脚本就能复用：



```
./nuitka-rs.exe --useConfig build.json --build tool1.py --out dist
./nuitka-rs.exe --useConfig build.json --build tool2.py --out dist
```

优先级：默认值 → 配置文件 → 命令行参数（命令行盖过配置）。

## 5. 直接改 JSON

配置文件和图形界面「导出配置」是同一份格式，手改也行。下面是一份带齐常用字段的完整示例：



```
{
  "tool": "Nuitka++",
  "version": 1,
  "saved_unix": "",
  "description": "Pygame 游戏：单文件、隐藏控制台；图片/音效等资源用 include_data_dirs 带上",
  "name": "Pygame 游戏",
  "form": {
    "script": "D:\\game\\main.py",
    "out_dir": "D:\\game\\dist",
    "name": "MyGame",
    "icon": "D:\\game\\assets\\icon.ico",
    "mode": "onefile",
    "console": "disable",
    "progress": true,
    "download": true,
    "smoke": false,
    "python_hint": true,
    "degrade": true,
    "ascii_retry": false,
    "extra": "",
    "plugins": [],
    "include_packages": [],
    "include_modules": [],
    "include_data_dirs": ["assets=assets"],
    "include_data_files": ["config.ini=config.ini"],
    "uac_admin": false,
    "uac_uiaccess": false,
    "company_name": "Nuln Studio",
    "product_name": "MyGame",
    "file_version": "1.0.0.0",
    "product_version": "1.0.0.0",
    "copyright": "",
    "jobs": 0,
    "no_compression": false,
    "lto": ""
  },
  "python": "",
  "compiler": ""
}
```

字段说明：



| 字段                                      | 取值 / 说明                                                     |
| --------------------------------------- | ----------------------------------------------------------- |
| `tool`                                  | 固定 `Nuitka++`，防止误用别人的 JSON                                  |
| `version`                               | 配置格式版本，目前 `1`；比程序新会被拒绝                                      |
| `form.script`                           | 入口脚本（绝对路径最稳）                                                |
| `form.out_dir`                          | 输出目录；空 = 脚本所在目录                                             |
| `form.name`                             | 产物文件名；空 = 脚本名                                               |
| `form.icon`                             | 图标 `.ico` 路径                                                |
| `form.mode`                             | `onefile` / `standalone`                                    |
| `form.console`                          | `force`（显示控制台）/ `disable`（隐藏）                               |
| `form.progress`                         | 打印进度                                                        |
| `form.download`                         | 允许 Nuitka 自动下载缺失组件                                          |
| `form.smoke`                            | 打包后试运行一次；脚本有交互就设 `false`                                    |
| `form.degrade`                          | 内存不足时自动关压缩、降并行                                              |
| `form.ascii_retry`                      | 中文路径失败后自动换纯英文工作区重试                                          |
| `form.extra`                            | 原样追加给 Nuitka 的参数（如 `--enable-plugin=pyside6`）               |
| `form.plugins`                          | Nuitka 插件名数组（`pyside6` / `pyqt6` / `tk-inter` / `pygame` …） |
| `form.include_packages`                 | 强制包含的包                                                      |
| `form.include_modules`                  | 强制包含的模块                                                     |
| `form.include_data_dirs`                | `源=目标`，整个目录打进产物                                             |
| `form.include_data_files`               | `源=目标`，单个文件打进产物                                             |
| `form.uac_admin`                        | 启动请求管理员权限                                                   |
| `form.uac_uiaccess`                     | UI 辅助功能权限                                                   |
| `form.company_name` / `product_name`    | 文件属性信息                                                      |
| `form.file_version` / `product_version` | `x.y.z.w`                                                   |
| `form.copyright`                        | 版权文本                                                        |
| `form.jobs`                             | 并行线程数；0 = 按内存自动                                             |
| `form.no_compression`                   | 单文件不压缩                                                      |
| `form.lto`                              | 链接时优化；`""` / `on` / `off`                                   |
| `python`                                | 解释器绝对路径；空 = 自动检测                                            |
| `compiler`                              | 编译器绝对路径或 `msvc:14.50`；空 = 自动检测                              |

数据目录 / 文件的相对路径按脚本目录解析，只写名字（`assets`）等于 `assets=assets`。

## 6. CI 里用

干净机器先一条命令把环境装好（Python + Nuitka + 编译器一体，已装的自动跳过），再 `--check` 门禁、再打包：



```
    ./nuitka-rs.exe --install all --python-ver 3.12 --yes
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }   # 环境没装好，直接让 CI 失败

    ./nuitka-rs.exe --version
    ./nuitka-rs.exe --check
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }   # 环境没就绪，直接让 CI 失败

    ./nuitka-rs.exe --useConfig build.json --build app.py --json --out-file result.json --timeout 1800
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }   # 按退出码判定成败（22 = 超时）
```

`--install` 的目标和选项：

| 命令 | 说明 |
| --- | --- |
| `--install all --yes` | 一体装 Python + Nuitka + 编译器，已有组件自动跳过 |
| `--install msvc --yes` | 单独装 MSVC C++ 生成工具（会弹一次 UAC 权限确认） |
| `--install-dir <目录>` | 安装根目录；CI 指临时目录，不污染默认私有目录 |
| `--python-ver <版本>` | 指定 Python 小版本：3.11 / 3.12 / 3.13 / 3.14，CI 建议显式带，别靠默认 |
| `--yes` / `-y` | 非交互：缺权限直接失败，不等人点确认 |

`--install` 失败退 35，目标写错（`all`/`msvc` 以外）或 Python 版本不支持退 2，和打包共用同一套退出码表。

附加数据（界面上的「数据目录 / 数据文件」）直接写进配置 JSON，`--useConfig` 一把带走，CI 里不用堆参数。

界面填好后导出配置，或命令行 `--saveConfig build.json`，CI 里只引用：

`build.json` 里的关键部分（资源目录、插件参数全在这）：



```
"extra": "--enable-plugin=pyside6",
"include_data_dirs": ["assets=assets"],
"include_data_files": ["config.ini=config.ini"]
```

`include_data_dirs` 把整个目录打进产物；相对路径按脚本目录解析，只写名字（`assets`）等于 `assets=assets`。`--check` 的退出码直接当门禁；`--json` 的结果给下一步读；`--preview` 可以先把命令打进日志，出问题能直接复现。

> **退出码不会自己出现。** 程序只是把它作为进程退出状态返回，PowerShell / cmd 都不打印；非零时程序会在 stderr 多打一行 `[退出码] N` 供人眼确认，判断请用 `$LASTEXITCODE`（cmd 是 `%ERRORLEVEL%`）。另外 `| Out-File` 之后连 `$?` 也不代表程序成败了——管道看的是最后一个命令。

> **`--json` 别接 `| Out-File`。** 管道里 PowerShell 按控制台当前代码页（中文系统多半是 936）解码程序的 UTF-8 输出，JSON 里的中文会变成 `鎵句笉鍒伴厤缃...` 这种乱码，`Out-File` 默认还写成 UTF-16。用 `--out-file result.json`：由程序自己写 UTF-8（带 BOM），屏幕上也照常输出。

### 退出码表（CI 靠它判定成败）

每条命令结束都有明确退出码，不同失败互不相同，脚本直接按码判断，不用解析中文报错。

| 退出码 | 含义 | 典型场景 |
| --- | --- | --- |
| 0 | 成功 | 打包完成，产物可用 |
| 2 | 用法错误 | 没给脚本、参数拼错 |
| 3 | 配置错误 | 配置文件找不到 / 坏 JSON / 版本过高 / 非本工具配置 |
| 10 | 缺 Python | 环境里没找到解释器 |
| 11 | 缺 Nuitka | 没装 Nuitka |
| 12 | 缺编译器 | 没找到可用 C 编译器 |
| 13 | 入口脚本不存在 | `--build` 给的 `.py` 找不到 |
| 14 | 环境未验证 | `--check --strict` 下环境没通过校验 |
| 20 | 编译失败 | Nuitka 子进程非零退出（脚本错、语法错、链接错等） |
| 21 | 已取消 | 任务被中途取消（Ctrl+C 也会先收掉进程树再退这个码） |
| 22 | 超时 | `--timeout` 到点，Nuitka 进程树被终止 |
| 30 | 指定 Python 不存在 | `--python` 或配置里写的解释器路径找不到 |
| 31 | 图标不存在 | `--icon` 给的文件找不到 |
| 32 | 图标非 `.ico` | 图标扩展名不是 ico |
| 33 | 输出目录创建失败 | `--out` / `out_dir` 建不出来 |
| 34 | 已有任务在跑 | 单实例锁占用（只在界面模式出现，命令行不会碰到） |
| 35 | 环境不兼容 / 进程起不来 | 3.13 用 gcc、无法启动 Nuitka 进程、无法启动或读取产物；`--install` 下载 / 安装失败 |
| 36 | 产物自检失败 | 编译通过但启动缺包，或一启动就崩溃 |
| 37 | 编译成功但无产物 | Nuitka 退出 0 却没找到 exe |

`--json` 输出里同时带 `exit`（退出码）和 `kind`（细分类别），方便 CI 精确分支：

```
{
  "schema": 1,
  "ok": false,
  "exit": 13,
  "kind": "script_missing",
  "target": "",
  "seconds": 0,
  "detail": "入口脚本不存在：D:\\game\\main.py",
  "notices": [],
  "escaped_to": "",
  "log": "D:\\cargo-target\\nuitka-rs\\release\\nuitka-rs.log",
  "tail": []
}
```

`kind` 取值：`success` / `cancelled` / `timeout` / `compile_failed` / `smoke_missing` / `smoke_crashed` / `no_product`。
`tail` 只带最后 20 行（每行截到 400 字），要看完整输出读 `log` 指向的文件。

## 7. `--json` 能跟谁拼

一句话：`--json` 是**输出格式开关，不是命令**，也不挑位置——放最前面和放最后面效果一样。它只改「结果长什么样」，不改程序行为、不改退出码。

### 7.1 哪些命令吃它

| 命令 | 支持 | 输出的顶层字段 |
| --- | --- | --- |
| `--help` | 是 | `commands` / `options` / `groups` / `examples` / `exit_codes` / `features` |
| `--version` | 是 | `tool` / `version` / `os` / `arch` / `schema` / `features` |
| `--scan` | 是 | `status`（就绪度、Python、Nuitka、编译器） |
| `--check` | 是 | `ready` / `verified` / `level` / `missing[]` / `hint` |
| `--listPresets` | 是 | `count` / `dir` / `presets[]` |
| `--preview`（配 `--build`） | 是 | `command`（拼好的完整命令行） |
| `--build` | 是 | `ok` / `exit` / `kind` / `target` / `seconds` / `detail` / `log` / `tail[]` / `escaped_to` / `notices[]` |
| `--useConfig` / `--saveConfig` | 是 | 同 `--build`（这俩只是换了参数来源，最后照样执行） |
| `--path add\|remove\|status` | 是 | `kind:"path"` / `action` / `dir` / `registered` / `changed` / `expand` / `entries` / `length` |
| `--install` | 是 | 形状同 `--build`；成功路径没在文档里实测（会真下载几百 MB），失败/用法错误一样吐 JSON |

结论：**0.4.0-1 里所有带输出的命令都吃 `--json`**，不用记「哪条能用哪条不能用」。

### 7.2 能叠的参数

- 打包参数随便叠，`--json` 只负责最后那一下序列化：
  `./nuitka-rs.exe --build app.py --onefile --windowed --icon app.ico --out dist --json`
- `--preview` + `--json`：不出产物，只回拼好的命令行，适合先看再跑
- `--useConfig` + `--json`：参数从 JSON 读，结果照样是 JSON
- `--timeout` / `--no-smoke` / `--jobs` / `--extra` / `--name` / `--out` 与 `--json` 互不干扰
- `--quiet` + `--json`：`--quiet` 只压 stderr 上的过程信息，JSON 内容一个字不变
- `--out-file result.json` + `--json`：屏幕照常输出，同时由程序自己写一份（缩进 JSON、UTF-8 带 BOM）

### 7.3 三条容易踩的

1. **`--json` 单独出现会报错**（退出码 2）：它不是命令，得跟一条真命令。好在这时候吐的也是 JSON——`{"ok":false,"error":"没有指定命令",...}`，脚本照样能解析。
2. **用法错误也吐 JSON**。参数拼错（`--hlep`）、`--install` 给了非法值，带 `--json` 后拿到的仍是结构化结果。所以脚本里可以一律加 `--json`，不必先判断「这条支不支持」。
3. **stdout 里全是 JSON，别往里塞别的**。Nuitka 自己的日志和进度一律走 stderr；要存文件用 `--out-file`，别用 `| Out-File`——管道按控制台代码页（中文系统多半 936）解码 UTF-8，中文会成乱码，而且默认写成 UTF-16。注意 stdout 是缩进多行的 JSON，不是压成一行。

### 7.4 一段能直接抄的

```powershell
# 门禁：不通过就装环境，装完再验一次
./nuitka-rs.exe --check --json --out-file check.json
if ($LASTEXITCODE -ne 0) { ./nuitka-rs.exe --install all --yes --json }

# 先看要执行什么，再真跑
./nuitka-rs.exe --preview --build hello.py --onefile --json
./nuitka-rs.exe --build hello.py --onefile --no-smoke --out dist --json --out-file build.json

# 查环境变量里那条命令行入口在不在
./nuitka-rs.exe --path status --json
```