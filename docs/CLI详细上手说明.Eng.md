# Nuitka++ command line quick start

**查看中文文档**：
[中文](CLI详细上手说明.md)

The same `nuitka-rs.exe`: no arguments opens the GUI, an argument starting with `-` runs the CLI.

The CLI is meant for batch builds, CI, and for other programs (a DSH plugin, for example) to call.

## 0. Check the environment first

On a clean machine, install everything in one command first (Python + Nuitka + compiler; already-installed components are skipped):

```
nuitka-rs.exe --install all --yes
```

Then self-check:

```
nuitka-rs.exe --check
```

Exit code 0 means you can build; anything else tells you what is missing. PowerShell / cmd never
print the exit code, and a non-zero run also writes a `[退出码] N` line to stderr, but scripts read
`$LASTEXITCODE` (or `%ERRORLEVEL%` in cmd):

| Exit code | Meaning |
| --- | --- |
| 0   | environment ready |
| 10  | Python not found |
| 11  | Nuitka not found |
| 12  | no usable compiler |
| 14  | not verified (`--check --strict`) |

> `--check` only reports environment problems; the complete build-stage table is in section 6.

Full diagnostics: `--scan --json`.

## 1. Smallest working example

Create a `hello.py` next to the tool's exe:

```
print("hello")
```

Build it into a single-file exe:

```
nuitka-rs.exe --build hello.py --onefile --console --out dist
```

The result is `dist\hello.exe`. To see the Nuitka command it would run without building, add
`--preview`:

```
nuitka-rs.exe --build hello.py --onefile --console --preview --out dist
```

For a machine-readable result (scripts and plugins), add `--json`: progress goes to stderr, the
result to stdout (which commands accept it and what it stacks with: see section 7):

```
nuitka-rs.exe --build hello.py --onefile --console --no-smoke --out dist --json
```

> If the script calls `input()`, opens dialogs or otherwise waits for the user, turn the smoke run
> off (it is on by default) with `--no-smoke`; a hung smoke run counts as a build failure.

## 2. Common build options

```
nuitka-rs.exe --build app.py --onefile --windowed --out dist --name MyApp --icon app.ico
```

| Flag | Meaning |
| --- | --- |
| `--onefile` / `--standalone` | single file / directory build |
| `--console` / `--windowed` | show / hide the console window |
| `--out <dir>` | output location |
| `--name <name>` | artifact name (without extension) |
| `--icon <file.ico>` | program icon |
| `--python <python.exe>` | interpreter to use |
| `--compiler <value>` | `msvc`, `msvc:14.50`, `gcc`, `auto`, or an install path |
| `--extra <args>` | any extra arguments passed to Nuitka verbatim |
| `--no-smoke` | do not run the artifact after building |
| `--jobs <N>` | parallel jobs (1-128, auto by memory when omitted) |
| `--timeout <seconds>` | total time budget for the build; kills the process tree when it expires (set one in CI) |

## 3. Presets

Six presets ship with the program; apply one with `--preset`, list them with `--listPresets`:

```
nuitka-rs.exe --listPresets
nuitka-rs.exe --preset gui-pyside6 --build app.py --out dist
```

A preset is plain JSON under `presets\` next to the exe. Edit it freely; delete one and it is
regenerated on the next start.

## 4. Config file: save once, reuse

Save the current build as a config:

```
nuitka-rs.exe --build app.py --onefile --saveConfig build.json --out dist
```

From then on only the script changes:

```
nuitka-rs.exe --useConfig build.json --build tool1.py --out dist
nuitka-rs.exe --useConfig build.json --build tool2.py --out dist
```

Precedence: defaults → config file → command line (the command line wins).

## 5. Editing the JSON directly

The config file is the same format the GUI uses for "export config", so hand-editing works. Here is
a complete example with the common fields:

```
{
  "tool": "Nuitka++",
  "version": 1,
  "saved_unix": "",
  "description": "Pygame game: single file, hidden console; assets/images go in via include_data_dirs",
  "name": "Pygame game",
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

Fields:

| Field | Value / meaning |
| --- | --- |
| `tool` | always `Nuitka++`; rejects someone else's JSON |
| `version` | config format version, currently `1`; anything newer is refused |
| `form.script` | entry script (absolute paths are safest) |
| `form.out_dir` | output directory; empty = script directory |
| `form.name` | artifact name; empty = script name |
| `form.icon` | `.ico` icon path |
| `form.mode` | `onefile` / `standalone` |
| `form.console` | `force` (show console) / `disable` (hide) |
| `form.progress` | print progress |
| `form.download` | let Nuitka download missing components |
| `form.smoke` | run the artifact once after building; set `false` for interactive scripts |
| `form.degrade` | drop compression / lower parallelism when memory is tight |
| `form.ascii_retry` | retry in an all-ASCII workspace after a CJK-path failure |
| `form.extra` | extra arguments passed to Nuitka verbatim (e.g. `--enable-plugin=pyside6`) |
| `form.plugins` | Nuitka plugin names (`pyside6` / `pyqt6` / `tk-inter` / `pygame` …) |
| `form.include_packages` | packages to force-include |
| `form.include_modules` | modules to force-include |
| `form.include_data_dirs` | `src=dest`, bundle a whole directory |
| `form.include_data_files` | `src=dest`, bundle a single file |
| `form.uac_admin` | request administrator rights on start |
| `form.uac_uiaccess` | UI accessibility rights |
| `form.company_name` / `product_name` | file properties |
| `form.file_version` / `product_version` | `x.y.z.w` |
| `form.copyright` | copyright text |
| `form.jobs` | parallel jobs; 0 = auto by memory |
| `form.no_compression` | no compression in single-file mode |
| `form.lto` | link-time optimization; `""` / `on` / `off` |
| `python` | absolute interpreter path; empty = auto-detect |
| `compiler` | absolute compiler path or `msvc:14.50`; empty = auto-detect |

Relative paths in data dirs/files resolve against the script directory; a bare name (`assets`)
equals `assets=assets`.

## 6. Using it in CI

On a clean machine, install the environment in one command first (Python + Nuitka + compiler; already-installed components are skipped), then gate with `--check`, then build:

```
nuitka-rs.exe --install all --python-ver 3.12 --yes
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }   # environment not installed: fail the job

nuitka-rs.exe --version
nuitka-rs.exe --check
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }   # environment not ready: fail the job

nuitka-rs.exe --useConfig build.json --build app.py --json --out-file result.json --timeout 1800
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }   # gate on the exit code (22 = timeout)
```

`--install` targets and options:

| Command | Meaning |
| --- | --- |
| `--install all --yes` | Install Python + Nuitka + compiler together; skip what is already present |
| `--install msvc --yes` | Install the MSVC C++ build tools alone (one UAC prompt) |
| `--install-dir <dir>` | Install root; point CI at a temp dir so the default private dir stays clean |
| `--python-ver <ver>` | Python minor version: 3.11 / 3.12 / 3.13 / 3.14; pass it explicitly in CI, don't rely on the default |
| `--yes` / `-y` | Non-interactive: fail on missing permission instead of waiting for confirmation |

An `--install` failure exits 35; a bad target (anything but `all`/`msvc`) or an unsupported Python version exits 2, sharing the same exit-code table as the build.

Extra data (the GUI's "data dirs / data files") goes straight into the config JSON, so `--useConfig`
carries it everywhere and CI needs no flag soup.

Export the config from the GUI, or save it with `--saveConfig build.json`, then reference it in CI:

The key parts of `build.json` (resource dirs and plugin args live here):

```
"extra": "--enable-plugin=pyside6",
"include_data_dirs": ["assets=assets"],
"include_data_files": ["config.ini=config.ini"]
```

`include_data_dirs` bundles a whole directory; relative paths resolve against the script directory,
and a bare name (`assets`) equals `assets=assets`. The `--check` exit code works as a gate directly;
`--json` is meant for the next step; `--preview` prints the command into the build log so a failure
can be reproduced.

> **The exit code never shows up by itself.** The program returns it as a process exit status and
> PowerShell / cmd do not print it; on a non-zero exit it also writes a `[退出码] N` line to stderr
> for humans, but the gate is `$LASTEXITCODE` (or `%ERRORLEVEL%` in cmd). And once you pipe into
> `| Out-File`, even `$?` no longer reflects the program — it reflects the last command in the pipe.

> **Do not pipe `--json` into `| Out-File`.** PowerShell decodes the program's UTF-8 output with the
> console code page (often 936 on Chinese Windows), so Chinese text in the JSON turns into garbage
> like `鎵句笉鍒伴厤缃...`, and `Out-File` writes UTF-16 by default. Use `--out-file result.json`: the
> program writes UTF-8 (with BOM) itself and still prints to the screen.

### Exit codes (what CI gates on)

Every command ends with a definite exit code, and different failures get different codes, so a
script can branch on the number instead of parsing Chinese messages.

| Exit code | Meaning | Typical case |
| --- | --- | --- |
| 0 | success | build finished, artifact usable |
| 2 | usage error | no script, misspelled flag |
| 3 | config error | config not found / bad JSON / too new / not a Nuitka++ config |
| 10 | missing Python | no interpreter found |
| 11 | missing Nuitka | Nuitka not installed |
| 12 | missing compiler | no usable C compiler |
| 13 | entry script missing | the `.py` given to `--build` does not exist |
| 14 | environment not verified | `--check --strict` failed the self-test |
| 20 | compile failed | Nuitka exited non-zero (script error, syntax error, link error…) |
| 21 | cancelled | the task was cancelled (Ctrl+C kills the tree first, then exits with this) |
| 22 | timeout | `--timeout` expired, Nuitka's process tree was terminated |
| 30 | requested Python missing | the path in `--python` or the config does not exist |
| 31 | icon missing | the `--icon` file does not exist |
| 32 | icon is not `.ico` | wrong extension |
| 33 | output directory not creatable | `--out` / `out_dir` could not be created |
| 34 | a task is already running | single-instance lock (GUI mode only; the CLI never hits it) |
| 35 | environment incompatibility / process cannot start | Python 3.13 with gcc, Nuitka cannot start, artifact cannot start or be read; `--install` download / install failed |
| 36 | artifact self-check failed | compiled, but missing packages or crashes on start |
| 37 | compiled but no artifact | Nuitka exited 0 but no exe was found |

The `--json` output carries both `exit` (the code) and `kind` (a finer category), so CI can branch
precisely:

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

`kind` values: `success` / `cancelled` / `timeout` / `compile_failed` / `smoke_missing` /
`smoke_crashed` / `no_product`.
`tail` holds only the last 20 lines (400 characters each); read the file `log` points at for the
full output.

## 7. What `--json` can be combined with

In one sentence: `--json` is an **output-format switch, not a command**, and it does not care about
position — putting it first or last gives the same result. It only changes what the result *looks
like*; it never changes behavior or exit codes.

### 7.1 Which commands accept it

| Command | Supported | Top-level fields in the output |
| --- | --- | --- |
| `--help` | yes | `commands` / `options` / `groups` / `examples` / `exit_codes` / `features` |
| `--version` | yes | `tool` / `version` / `os` / `arch` / `schema` / `features` |
| `--scan` | yes | `status` (readiness, Python, Nuitka, compiler) |
| `--check` | yes | `ready` / `verified` / `level` / `missing[]` / `hint` |
| `--listPresets` | yes | `count` / `dir` / `presets[]` |
| `--preview` (with `--build`) | yes | `command` (the fully assembled command line) |
| `--build` | yes | `ok` / `exit` / `kind` / `target` / `seconds` / `detail` / `log` / `tail[]` / `escaped_to` / `notices[]` |
| `--useConfig` / `--saveConfig` | yes | same as `--build` (they only change where arguments come from) |
| `--path add\|remove\|status` | yes | `kind:"path"` / `action` / `dir` / `registered` / `changed` / `expand` / `entries` / `length` |
| `--install` | yes | same shape as `--build`; the success path is not exercised in this doc (it really downloads hundreds of MB), but failures and usage errors still emit JSON |

Bottom line: **in 0.4.0-2 every command that produces output accepts `--json`**, so you do not have to
remember which ones do.

### 7.2 Flags it stacks with

- Build flags are free to pile up; `--json` only handles the final serialization:
  `./nuitka-rs.exe --build app.py --onefile --windowed --icon app.ico --out dist --json`
- `--preview` + `--json`: no artifact, just the assembled command line — good for looking before you leap
- `--useConfig` + `--json`: arguments come from JSON, the result is still JSON
- `--timeout` / `--no-smoke` / `--jobs` / `--extra` / `--name` / `--out` are unaffected by `--json`
- `--quiet` + `--json`: `--quiet` only silences progress on stderr, the JSON is byte-for-byte the same
- `--out-file result.json` + `--json`: the screen still gets the output, and the program writes its own
  copy (indented JSON, UTF-8 with BOM)

### 7.3 Three easy mistakes

1. **`--json` on its own is an error** (exit code 2): it is not a command, so pair it with a real one.
   The good news is that even this emits JSON — `{"ok":false,"error":"没有指定命令",...}` — so scripts
   can still parse it.
2. **Usage errors emit JSON too.** A misspelled flag (`--hlep`) or a bad `--install` value still comes
   back structured when `--json` is present. So a script can always pass `--json` and skip the
   "does this command support it?" check.
3. **stdout is pure JSON, so put nothing else there.** Nuitka's own log and progress always go to
   stderr; to save results use `--out-file`, not `| Out-File` — the pipe decodes UTF-8 with the
   console code page (often 936 on Chinese Windows), so Chinese turns into garbage, and it writes
   UTF-16 by default. Note that stdout is multi-line indented JSON, not one compressed line.

### 7.4 A snippet you can copy

```powershell
# Gate: install the environment if it does not pass, then re-check
./nuitka-rs.exe --check --json --out-file check.json
if ($LASTEXITCODE -ne 0) { ./nuitka-rs.exe --install all --yes --json }

# Look at what will run, then run it for real
./nuitka-rs.exe --preview --build hello.py --onefile --json
./nuitka-rs.exe --build hello.py --onefile --no-smoke --out dist --json --out-file build.json

# Is the command-line entry on PATH?
./nuitka-rs.exe --path status --json
```
