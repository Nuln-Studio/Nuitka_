# Nuitka++ command line

**查看中文文档**：
[中文](CLI.md)

The GUI is for one-off packaging. The command line is for **package once, build many times**,
and for CI.

It is not a second implementation: it drives the same core (environment probing, compiler
selection, Nuitka arguments, logs). The GUI checkboxes become flags; "the last form" becomes a
JSON config file.

## One exe, two modes

There is no second program: **`nuitka-rs.exe` opens the GUI with no arguments and runs the CLI
with a `-` flag.**

| How it starts | What happens |
| --- | --- |
| double-click / no arguments | GUI opens (the console window is closed right after startup) |
| `nuitka-rs.exe --check` etc. | CLI; no Tauri init, no single-instance lock, no dialogs |

The binary is a **console-subsystem** program so scripts can wait for it, read its exit code and
capture stdout. The trade-off: double-clicking flashes a console window for a moment before it is
closed. The alternative is no flash (GUI subsystem), but PowerShell/cmd then do not wait and
`$LASTEXITCODE` is unavailable, which breaks batch scripts.

`--out-file <file>` still writes a copy of any command's output to a file.

> **Extreme mode is not on the command line.** Measure / prune / disable / delete / compress are driven only by the GUI's per-build goal prompt, and CLI build requests are always treated as regular builds — open the GUI when you want extreme mode.

## Presets

On first run the program writes a set of built-in presets to **`presets\` next to the exe**
(plain JSON, same format as "export config"). `--preset` applies one; `--listPresets` lists them.

```powershell
nuitka-rs.exe --listPresets
nuitka-rs.exe --preset gui-pyside6 --build app.py --out dist
nuitka-rs.exe --saveConfig presets\my-preset.json --build app.py --onefile
```

Built-in presets (the Chinese name is what the UI shows; the file name is in parentheses;
`--preset` accepts either):

| Preset | Purpose |
| --- | --- |
| 控制台程序 (`console-tool`) | one file, console window kept |
| PySide6 图形界面 (`gui-pyside6`) | one file, no console, `--enable-plugin=pyside6` |
| PyQt6 图形界面 (`gui-pyqt6`) | one file, no console, `--enable-plugin=pyqt6` |
| Tkinter 桌面工具 (`gui-tkinter`) | one file, no console, `--enable-plugin=tk-inter` |
| Pygame 游戏 (`pygame-game`) | one file, no console (add `--include-data-dir` for assets) |
| 调试构建 (`debug-standalone`) | directory, console kept, no smoke run |

- Presets are ordinary files: **edit them freely**; delete one and it is regenerated on the next start.
- A preset JSON may carry advanced fields: `company_name` / `product_name` / `file_version` /
  `product_version` / `copyright`, plus plugins and data includes (see "Advanced options").
- **Applying a preset in the GUI forces a dialog to complete file metadata**: company, product,
  file version and product version are required; copyright may stay empty. Apply stays disabled
  until they are valid. The preset section shows the command that will run.
- The CLI `--preset` never prompts (batch use): pass `--company` / `--file-version` etc. or bake
  them into the JSON.
- Add your own by dropping an exported config JSON into `presets\`; the GUI's
  "Settings → 预设 JSON" has open-folder and import buttons.
- The GUI toggle "Settings → 行为开关 → 启用预设" is on by default; turning it off only hides the
  preset section in the project page, the CLI is unaffected.
- Precedence: **defaults → preset → `--useConfig` → other flags**.

## Prerequisite

The CLI **builds; it does not install**. Run the GUI's "prepare environment" once, or check with:

```powershell
nuitka-rs.exe --check
```

Exit code 0 means you can build.

## Quick start

New to the CLI? The step-by-step walkthrough — environment check, first build, config file, CI and
the full exit-code table — is in [CLI详细上手说明.Eng.md](CLI详细上手说明.Eng.md).

```powershell
# single-file build with no console window
nuitka-rs.exe --build app.py --onefile --windowed --out dist

# save a reusable config
nuitka-rs.exe --build app.py --out dist --onefile --saveConfig build.json

# batch: same config, different scripts
foreach ($tool in Get-ChildItem tools\*.py) {
    nuitka-rs.exe --useConfig build.json --build $tool.FullName --out dist
}

# print the exact Nuitka command without building
nuitka-rs.exe --useConfig build.json --preview
```

## Commands

| Flag | Meaning |
| --- | --- |
| `--scan` | probe Python / Nuitka / MSVC / gcc and print the report |
| `--check` | readiness only; result is the exit code |
| `--strict` | with `--check`: also require the compile self-test, else exit 14 |
| `--build <script.py>` | build this script (a bare path works too) |
| `--preview` | print the Nuitka command line, do not build |
| `--useConfig <path>` | load a JSON config (file or directory) |
| `--saveConfig <path>` | write the effective config as JSON (file or directory) |
| `--help`, `-h` | help |
| `--version`, `-V` | version |

## Build options

Values come from the config file when omitted, then from defaults.

| Flag | Value | Default | Meaning |
| --- | --- | --- | --- |
| `--out <dir>` | directory | script directory | output location |
| `--name <name>` | file stem | script stem | artifact name |
| `--icon <file.ico>` | `.ico` file | none | executable icon |
| `--onefile` | — | ✓ | single exe |
| `--standalone` | — | | directory build |
| `--console` | — | | show console window |
| `--windowed` / `--no-console` | — | ✓ | hide console window |
| `--python <python.exe>` | absolute path | auto | interpreter to build with |
| `--compiler <value>` | `msvc`, `msvc:14.50`, `gcc`, `auto`, or a path | auto | compiler backend |
| `--extra <args>` | string | empty | raw extra Nuitka arguments |
| `--no-smoke` | — | smoke on | do not run the artifact once |
| `--no-degrade` | — | degrade on | keep compression/jobs even on low memory |
| `--no-download` | — | allowed | do not let Nuitka download missing parts |

Advanced options (repeatable ones can be given multiple times; saved into config):

| Flag | Meaning |
| --- | --- |
| `--plugin <name>` | enable a Nuitka plugin (`pyside6` / `pyqt6` / `tk-inter` …) |
| `--include-package <name>` | force-include a package |
| `--include-module <name>` | force-include a module |
| `--include-data-dir <src=dest>` | bundle a directory; a relative source is resolved against the script folder, and a bare name (`UI`) means `UI=UI` |
| `--include-data-file <src=dest>` | bundle a single file; same resolution rules |
| `--uac-admin` | request administrator privileges |
| `--uac-uiaccess` | request UI accessibility privileges |
| `--company <name>` | company name in file properties |
| `--product <name>` | product name in file properties |
| `--file-version <x.y.z.w>` | file version |
| `--product-version <x.y.z.w>` | product version |
| `--copyright <text>` | copyright notice |
| `--jobs <N>` | parallel compile jobs (1-128, auto by memory when omitted) |
| `--no-compression` | force no compression in onefile mode |
| `--lto` / `--no-lto` | link-time optimization switch |
| `--timeout <seconds>` | total budget for the whole build (including retries); kills the Nuitka process tree when it runs out (1-604800, default unlimited, CLI only) |

All of them are stored by `--saveConfig` and read back by `--useConfig` / `--preset`.
The GUI form only exposes data directories/files (the "附加数据" group); everything else (plugins, packages, UAC, version info) passes through when imported from a config or preset.

A path passed to `--compiler` (VS root, winlibs directory, `cl.exe`) is translated into the
actual backend; `msvc:14.50` is forwarded to Nuitka's `--msvc=` verbatim, which works around
"this VS is too new to recognize".

## Output

| Flag | Meaning |
| --- | --- |
| `--json` | results go to stdout as JSON only; progress goes to stderr |
| `--quiet`, `-q` | no progress output (results still print) |
| `--out-file <file>` | also write output to a UTF-8 (BOM) file, readable by PowerShell/Notepad |

JSON shapes:

- `--scan --json`: `{ tool, schema, status, report, pythons, nuitka, msvc, gcc }`, `schema` is `1`.
- `--check --json`: the environment status object.
- `--build --json`: `{ schema, ok, exit, kind, target, seconds, detail, notices, escaped_to, log, tail }`;
  `escaped_to` is the ASCII-retry workspace (empty when unused), `log` is the full log path, and
  `tail` is the last 20 output lines (400 characters each) — enough to judge the result, with `log`
  for details.
- `--useConfig --json`: the effective config in the same shape as the file.

## Config file

It is the **same format** the GUI uses for "export / import", so the two are interchangeable:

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

| Field | Meaning |
| --- | --- |
| `tool` | fixed `Nuitka++`, rejects foreign JSON |
| `version` | config schema version, currently `1`; newer is refused |
| `form.script` / `form.out_dir` | entry script / output directory (empty = script dir) |
| `form.mode` | `onefile` or `standalone` |
| `form.console` | `force` (visible) or `disable` (hidden) |
| `form.smoke` / `degrade` / `download` | the three `--no-*` switches |
| `form.ascii_retry` | retry in an all-ASCII workspace after a CJK-path failure; `false` by default, config/preset only (no CLI flag yet) |
| `form.include_data_dirs` / `form.include_data_files` | data to bundle, one `src=dest` per entry (maps to `--include-data-dir` / `--include-data-file`) |
| `python` / `compiler` | absolute paths; empty means auto-detect |

Rules:

- Saving writes the absolute Python path actually used; `compiler` is written only when a path is known.
- Loading does **not** reject paths missing on this machine: it prints a warning; confirm before building.
- `--useConfig <dir>`: prefer `nuitka-config.json`, else the only `.json` in it; several JSONs is an error.
- `--saveConfig <dir>` (or a trailing slash): writes `<script stem>-配置.json`;
  a path without an extension gets `.json`.

Precedence, lowest to highest: **defaults → config file → command line**.
So a batch run can be `--useConfig shared.json --build this.py`.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | success / environment ready |
| 2 | usage error (unknown flag, missing value, contradiction) |
| 3 | config unreadable / foreign / too new |
| 10 | Python not found |
| 11 | Nuitka not found |
| 12 | Python and Nuitka present, no usable compiler |
| 14 | ready but the compile self-test has not passed (only `--check --strict`) |
| 20 | build failed (missing environment, script error, Nuitka failure) |
| 21 | build cancelled (Ctrl+C, GUI cancel button) |
| 22 | `--timeout` expired, terminated |

The exit code is a **process exit status**; PowerShell / cmd never print it. Read it with
`$LASTEXITCODE` (or `%ERRORLEVEL%` in cmd). On a non-zero exit the program also writes
a `[退出码] N` line to stderr for humans — that line is a hint, not the gate.

## Calling it from another program (CI / plugins)

- **Concurrency:** the CLI does not take the GUI single-instance lock; several CLI processes may
  build at the same time. The only rule is not to point two builds at the same output directory.
  Exit code 34 only happens inside one process (GUI start clicked twice), never in the CLI.
- **Cancellation:** Ctrl+C kills the Nuitka process tree first and then exits 21; `cl.exe` and
  `scons` do not keep compiling in the background. If an external program kills `nuitka-rs.exe`
  outright, the child sits in a Job object and dies with it — so a plugin only needs to kill its
  direct child, not `taskkill /T`.
- **No console flash:** `CREATE_NO_WINDOW` is the cleanest way to spawn; a freshly created console
  is hidden too (only when the process is its sole owner).
- **Timeouts:** `--timeout <seconds>` is the total budget for the whole build (including the MSVC
  fallback and ASCII-workspace retries) and returns 22 when it expires. Give your own outer timeout
  some headroom, or you will never see the 22.

## CI example

```yaml
- name: package
  shell: pwsh
  run: |
    nuitka-rs.exe --version
    nuitka-rs.exe --check
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    nuitka-rs.exe --useConfig build.json --build app.py --json --out-file result.json --timeout 1800
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
```

`--check` works as a gate directly; `--json` is meant for the next script.
`--preview` prints the exact command into the build log so failures are reproducible.

Do not pipe `--json` into `| Out-File`: PowerShell decodes the program's UTF-8 output with
the console code page (936 on Chinese Windows), which garbles the JSON, and `Out-File`
writes UTF-16 by default. `--out-file` lets the program write UTF-8 (with BOM) itself while
still printing to the screen.

## Limitations

- The CLI does not install Python / Nuitka / MSVC and does not run "prepare environment"; use the GUI first.
- `Ctrl+C` kills the Nuitka process tree first and exits 21; if this process is killed outright, children die with the Job object (processes that break away from the job are out of scope). Use the cancel button in the GUI.
- Chinese and space-containing paths are passed through; Nuitka's own tolerance for them is out of scope.
- JSON fields are only guaranteed within `schema: 1`; the version is bumped on breaking changes.
