# Nuitka++

**查看中文文档**：
[中文](README.md)

**Current version: 0.4.0-2 (Beta)** · Graph programming mode is live

<!-- Tech stack -->
[![Rust](https://img.shields.io/badge/Rust-1.75+-orange.svg?logo=rust&style=flat-square&labelColor=555)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-2.0-24C8DB.svg?logo=tauri&style=flat-square&labelColor=555)](https://tauri.app/)
[![Nuitka](https://img.shields.io/badge/Nuitka-4.3.5+-F5A623.svg?style=flat-square&labelColor=555)](https://nuitka.net/)

<!-- Target environment -->
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011-0078D6.svg?logo=windows&style=flat-square&labelColor=555)](https://www.microsoft.com/windows)
[![Python](https://img.shields.io/badge/Python-3.8%2B-3776AB.svg?logo=python&style=flat-square&labelColor=555)](https://www.python.org/)
[![Compiler](https://img.shields.io/badge/Compiler-MSVC%20%7C%20MinGW-5C2D91.svg?style=flat-square&labelColor=555)](https://nuitka.net/)
[![WebView2](https://img.shields.io/badge/Runtime-WebView2-24C8DB.svg?logo=microsoftedge&style=flat-square&labelColor=555)](https://developer.microsoft.com/microsoft-edge/webview2/)

<!-- Project info -->
[![License](https://img.shields.io/badge/License-GPL--3.0-blue.svg?style=flat-square&labelColor=555)](LICENSE)
[![PRs Welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg?style=flat-square&labelColor=555)](https://github.com/Nuln-Studio/Nuitka_/pulls)

<!-- Download: right after the badges, before the body copy -->
[![Download latest](https://img.shields.io/badge/Download-Nuitka%2B%2B%20latest-2ea44f.svg?style=for-the-badge&logo=github&logoColor=white)](https://github.com/Nuln-Studio/Nuitka_/releases)
[![Gitee mirror](https://img.shields.io/badge/Gitee-code%20mirror-C71D23.svg?style=for-the-badge&logo=gitee&logoColor=white)](https://gitee.com/nuln-studio/Nuitka_)

> **Where to get it**: grab the newest `.zip` from [GitHub Releases](https://github.com/Nuln-Studio/Nuitka_/releases), unzip it, and double-click `nuitka-rs.exe`. No installer needed.
> If GitHub is unreachable, the [Gitee repository](https://gitee.com/nuln-studio/Nuitka_) is a synced code mirror; releases are not mirrored there yet, so you would have to build it yourself.
***
**Build a Python EXE from scratch — even if you don't have Python installed, even if Nuitka isn't set up, even if no suitable C compiler is available. Nuitka++ handles it all in one click!**

`Once the app is downloaded, if your environment is incomplete, click "Prepare Environment" or "Prepare Now", then pick the Python version or C compiler you need (Python 3.13 and above: MSVC only. 3.12 and below: either works — MSVC is the pick on 3.12, winlibs on 3.11 and below), confirm, and the app will configure everything automatically.`
| Your environment is decent | Your environment is a mess |
| -- | -- |
| ![Decent](docs/screenshots/haibucuo.png) | ![Mess](docs/screenshots/buzadi.png) |
***


The core is [Nuitka](https://nuitka.net/); the shell is Tauri 2 + Rust.

After the environment check, choose Standard Mode or Graph Programming Mode. If you don't want to memorize flags, use graph mode: drag blocks onto the canvas and copy the generated command from the right-hand panel; the standard form stays available.

![Config page](docs/screenshots/config.png)

## What it does

- **Environment self-check**: detects Python / Nuitka / MSVC / winlibs gcc and fills in whatever is missing (downloads portable Python, installs Nuitka from a mirror, triggers a winlibs download, or performs an unattended MSVC install)
- **Real compile verification**: after setup, it actually compiles and runs a hello program. Only a successful run counts as "Excellent"; a version check alone is at best "Pending verification"
- **One-click build**: single-file exe or standalone directory, with custom icon, console-window toggle, extra arguments, and data files/directories (qss / config / asset folders)
- **Graph programming mode (0.4.0-2 Beta)**: Nuitka flags become blocks you can search, drag, reorder, drag back to the library, or drop into the trash (required blocks cannot be deleted); conflicts grey out automatically; right-click for parameter details; refresh and copy the command from the right panel
- **Two-way mode sync**: blocks carry back into the standard form; `extra` arguments in the form become blocks where possible; preset management and config import/export still live under Complete Settings
- **Build presets**: console / PySide6 / PyQt6 / Tkinter / Pygame / debug builds, stored as JSON next to the exe — editable and resettable
- **Post-build smoke run**: launches the product once; missing modules or an instant crash are reported with the reason instead of "build succeeded but double-click does nothing"
- **Progress, not log spam**: during the build you get a progress ring plus stage text; errors surface in a dialog with the reason, and full output goes to `nuitka-rs.log` next to the executable
- **Chinese-path rescue**: when a build fails and the script / output / temp path contains CJK, you can enable "retry in an all-ASCII workspace" in Settings (off by default, workspace cleaned up afterwards)
- **People's Feedback**: a built-in feedback page that attaches a sanitised environment/log snapshot and submits it to the studio; entry lives in the workbench, graph Settings, and standard Settings

On first launch it runs an environment check and only lets you in if you pass:

![Startup check](docs/screenshots/wizard.png)

| Building | Done |
| --- | --- |
| ![Building](docs/screenshots/building.png) | ![Done](docs/screenshots/done.png) |

## Graph programming mode (0.4.0-2 Beta)

After passing the environment check, pick "Graph Programming Mode" from the mode chooser. The left panel is a searchable block library, the middle is the canvas, and the right side holds the command preview and workbench. Blocks can be dragged in, reordered, dragged back to the library, or dropped into the trash. Required blocks can be reordered but not deleted.

![Graph programming mode](docs/screenshots/graph-mode.png)

- During a drag the original block dims, the floating block follows with jelly-like spring, squash, and release, and a drop line marks where it will land.
- Conflicts are greyed out or blocked automatically; flags unsupported by the installed Nuitka are hidden by default and can be revealed at the bottom of the palette.
- Right-click any block for parameter details with an official Nuitka documentation link; the search in the top-left matches both Chinese titles and native flag names.
- Switching back to standard mode carries the blocks back into the form; `extra` arguments in the form are converted back to blocks where possible and preserved verbatim otherwise.
- Preset management and config import/export still live under Settings → Complete Settings in graph mode; there is no dedicated graph preset panel yet.

See [docs/图形编程模式.Eng.md](docs/图形编程模式.Eng.md) for the full guide.

## Command line (batch builds)

Still one exe: double-click with no arguments for the window, pass flags for the command line.
Store the form as a JSON config (`--saveConfig`), then batch runs only swap the script
(`--useConfig`).

```powershell
nuitka-rs.exe --build app.py --onefile --windowed --out dist
nuitka-rs.exe --preset gui-pyside6 --build app.py --out dist
nuitka-rs.exe --saveConfig dist\build.json --build app.py --onefile
Get-ChildItem tools\*.py | ForEach-Object {
    nuitka-rs.exe --useConfig dist\build.json --build $_.FullName --out dist
}
nuitka-rs.exe --check
```

PowerShell never prints the exit code (read `$LASTEXITCODE`); in a batch loop add
`if ($LASTEXITCODE -ne 0) { throw }` after each run, or an early failure gets masked by the
next successful one.

The CLI branch dispatches before any GUI setup: no Tauri init, no single-instance lock, no
dialogs. Flags, config fields, exit codes and batch examples are in [docs/CLI.Eng.md](docs/CLI.Eng.md).

Presets sit at the bottom of the project page and can be switched off in Settings; the
"Settings → 预设 JSON" row opens the folder or imports an external config. Applying a preset asks
for company / product / file version / product version (copyright optional) and shows the command
that will run.

## Requirements

| Item | Requirement |
| --- | --- |
| OS | Windows 10 / 11 x64 |
| Python | 3.8+, 3.11+ recommended (installable by the app) |
| Compiler | MSVC or Nuitka's bundled winlibs — pick one (installable by the app) |
| Runtime | WebView2 Runtime (ships with Win10/Win11) |

## Build

```bash
cd nuitka-rs
cargo build          # or: cargo run
cargo test --lib     # unit tests
```

The build output directory is set to `D:/cargo-target/nuitka-rs` in [`nuitka-rs/.cargo/config.toml`](nuitka-rs/.cargo/config.toml). Remember to change that line on a new machine, or set `CARGO_TARGET_DIR` in your IDE.

Besides unit tests, there are a few tests that actually compile an exe. They are skipped by default and require a fully set-up local environment (they're slow and will really invoke MSVC):

```bash
cargo test -- --ignored --nocapture
```

## Layout

```
nuitka-rs/
├── src/nuitka/       # core: component set + environment setup + build execution
├── src/ui/           # shell: Tauri commands and frontend
│   └── web/          # index.html / style.css / js / views / styles / contrib
├── icons/            # app icons (self-drawn placeholders, referenced by tauri.conf.json)
├── presets/          # built-in build presets (JSON)
├── server/           # feedback receiver: Cloudflare Pages Functions / Worker
└── capabilities/     # window permissions
```

See [项目结构.md](项目结构.md) for the full directory tree and design conventions.

## Documentation

| Doc | Contents |
| --- | --- |
| [项目结构.md](项目结构.md) | Directory tree, layering conventions, mind map |
| [Nuitka++项目规划（新修订）.md](Nuitka++项目规划（新修订）.md) | Product principles and phase planning |
| [python_discovery.md](nuitka-rs/src/nuitka/python_discovery/python_discovery.md) | Python discovery: registry / PATH / common dirs |
| [scannuitka.md](nuitka-rs/src/nuitka/scannuitka/scannuitka.md) | Nuitka discovery and version matrix |
| [scanmsvc.md](nuitka-rs/src/nuitka/scanmsvc/scanmsvc.md) | MSVC discovery and version requirements |
| [scangcc.md](nuitka-rs/src/nuitka/scangcc/scangcc.md) | gcc / winlibs discovery and PATH conflict detection |
| [docs/CONTRIBUTING.Eng.md](docs/CONTRIBUTING.Eng.md) | Contributing guide: branch names, commits, quality gates, code conventions |
| [docs/CLI.Eng.md](docs/CLI.Eng.md) | CLI flags, config format, exit codes, batch examples |
| [docs/CLI详细上手说明.Eng.md](docs/CLI详细上手说明.Eng.md) | CLI from zero: environment check, first build, config file, CI and exit codes |
| [docs/图形编程模式.Eng.md](docs/图形编程模式.Eng.md) | Graph mode: entry, drag and trash, parameter docs, sync with standard mode |
| [更新摘要.txt](更新摘要.txt) | Release notes by version (Chinese; current version 0.4.0-2 Beta) |
| [server/feedback-pages/README.md](nuitka-rs/server/feedback-pages/README.md) | Feedback receiver: Pages Functions, KV, email notifications and admin page |
| [docs/改进计划.md](docs/改进计划.md) | Open bugs, small features and the quality gate |
| [CODE_OF_CONDUCT.Eng.md](CODE_OF_CONDUCT.Eng.md) | Code of conduct |

## Design trade-offs

- **Compiler must be specified explicitly**: on Windows, Nuitka defaults to MinGW and will ignore an already-verified MSVC, so every build passes `--msvc=<version>`. The version number comes from the scan result rather than `latest` (Nuitka can't recognize VS versions newer than it knows about).
- **Automatic fallback on failure**: if an MSVC build fails and Nuitka's cached winlibs is present locally, it automatically retries once with `--mingw64`.
- **Downloads are verified**: prefer checking the upstream sha256; if unavailable, validate the archive integrity. Extraction lands in a staging directory first, and only after `python.exe` is confirmed does it get renamed to the final directory.
- **One task at a time**: environment setup uses a directory lock, and the app itself is single-instance.

## Known limitations

- In one-file mode, resources read via relative paths (qss / config / assets) must be located through `__file__`: data is extracted to a temp directory at runtime and the packer does not change the process CWD. Use standalone mode if you don't want to touch the code
- After MSVC finishes installing, the app (sometimes the whole system) has to be restarted before the new toolset gets picked up — there's no automatic re-check
- If your VS version is newer than Nuitka's known list, detection may fail; pin the version with the `NUITKA_RS_MSVC=14.50` environment variable
- Block order in graph mode is editor state; switching to standard mode and back keeps the parameters but rebuilds their visual order from the form
- In graph mode, preset management and config import/export still go through Complete Settings; the update-check button is a placeholder in both modes
- No dark/light theme toggle yet — light only (maybe someday)

## Contributing

PRs are welcome. Code isn't the only thing that counts: a reproducible issue, a stretch of log, a screenshot, a fix to one clumsy sentence in the docs — all of it is contribution. The project is GPL-3.0, so submitting means you're fine with shipping under the same licence.

Before you start, these are worth reading:

| Doc | Read it when |
| --- | --- |
| [docs/CONTRIBUTING.Eng.md](docs/CONTRIBUTING.Eng.md) | Before your first PR. Branch names, commit conventions, quality gates, code conventions — all of it is in there |
| [CODE_OF_CONDUCT.Eng.md](CODE_OF_CONDUCT.Eng.md) | Argue hard about the code, never about the person. The specifics live here |
| [.github/pull_request_template.md](.github/pull_request_template.md) | Comes up automatically when you open a PR; just tick the boxes |
| [.github/ISSUE_TEMPLATE/bug_report.yml](.github/ISSUE_TEMPLATE/bug_report.yml) | Bug reports will ask for `nuitka-rs.log` plus your Python and compiler versions |

Run the quality gates at least once before you open that PR:

```bash
cd nuitka-rs
cargo build && cargo test --lib
```

Docs-only changes are fine too. This repo is Chinese-first with `.Eng.md` siblings (`README.Eng.md`, `docs/CONTRIBUTING.Eng.md`) — change one, change the other.