<p align="center">
  <img src="nuitka-rs/icons/icon.png" width="112" height="112" alt="Nuitka++">
</p>

<h1 align="center">Nuitka++</h1>

<p align="center">
  <b>查看中文文档</b>：<a href="README.md">中文</a>
</p>

<!-- Badge trapezoid: 2-3-2-1, wide on top, narrow at the bottom -->
<p align="center">
  <a href="https://www.microsoft.com/windows"><img src="https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011-0078D6.svg?logo=windows&style=flat-square&labelColor=555" alt="Windows 10 / 11"></a>&nbsp;&nbsp;<a href="https://nuitka.net/"><img src="https://img.shields.io/badge/Compiler-MSVC%20%7C%20MinGW-5C2D91.svg?style=flat-square&labelColor=555" alt="MSVC / MinGW"></a><br>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-1.75+-orange.svg?logo=rust&style=flat-square&labelColor=555" alt="Rust 1.75+"></a>&nbsp;&nbsp;<a href="https://tauri.app/"><img src="https://img.shields.io/badge/Tauri-2.0-24C8DB.svg?logo=tauri&style=flat-square&labelColor=555" alt="Tauri 2.0"></a>&nbsp;&nbsp;<a href="https://www.python.org/"><img src="https://img.shields.io/badge/Python-3.8%2B-3776AB.svg?logo=python&style=flat-square&labelColor=555" alt="Python 3.8+"></a><br>
  <a href="https://developer.microsoft.com/microsoft-edge/webview2/"><img src="https://img.shields.io/badge/Runtime-WebView2-24C8DB.svg?logo=microsoftedge&style=flat-square&labelColor=555" alt="WebView2"></a>&nbsp;&nbsp;<a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-blue.svg?style=flat-square&labelColor=555" alt="GPL-3.0"></a><br>
  <a href="https://github.com/Nuln-Studio/Nuitka_/pulls"><img src="https://img.shields.io/badge/PRs-welcome-brightgreen.svg?style=flat-square&labelColor=555" alt="PRs Welcome"></a>
</p>

***
**Build a Python EXE from scratch — even if you don't have Python installed, even if Nuitka isn't set up, even if no suitable C compiler is available. Nuitka++ handles it all in one click!**

<!-- Download: shown after the usage note so people know what they are getting -->
> [!TIP]
> **Current version: 0.5.6-21 (Beta)** · Graph programming mode and Extreme mode are live
>
> Grab the newest `.exe` from [GitHub Releases](https://github.com/Nuln-Studio/Nuitka_/releases) — it installs directly. If GitHub is unreachable, switch to the [Gitee mirror](https://gitee.com/nuln-studio/Nuitka_) (releases are not mirrored there yet, so you would have to build it yourself).
>
> [![Nuitka website](https://img.shields.io/badge/Nuitka-website-F5A623.svg?style=flat-square&labelColor=555)](https://nuitka.net/) [![Nuitka repository](https://img.shields.io/badge/Nuitka-repository-181717.svg?logo=github&logoColor=white&style=flat-square&labelColor=555)](https://github.com/Nuitka/Nuitka)<br>[![Download latest](https://img.shields.io/badge/Download-Nuitka%2B%2B%20latest-2ea44f.svg?style=for-the-badge&logo=github&logoColor=white)](https://github.com/Nuln-Studio/Nuitka_/releases)&emsp;[![Gitee mirror](https://img.shields.io/badge/Gitee-code%20mirror-C71D23.svg?style=for-the-badge&logo=gitee&logoColor=white)](https://gitee.com/nuln-studio/Nuitka_)
>
> `Once the app is downloaded, if your environment is incomplete, click "Prepare Environment" or "Prepare Now", then pick the Python version or C compiler you need (Python 3.13 and above: MSVC only. 3.12 and below: either works — MSVC is the pick on 3.12, winlibs on 3.11 and below), confirm, and the app will configure everything automatically.`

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
- **Graph programming mode (RC.2)**: Nuitka flags become blocks you can search, drag, reorder, drag back to the library, or drop into the trash (required blocks cannot be deleted); conflicts grey out automatically; right-click for parameter details; refresh and copy the command from the right panel
- **Extreme mode (RC.1)**: scroll the risk agreement to the bottom, drag the slider all the way right, then click the red confirm button — only then can the switch be turned on; every build then asks what this run is for (smaller size / faster start / balanced) and applies measure / prune / disable / delete / compress to the product, with four gates per profile and a full rollback if any gate fails
- **Two-way mode sync**: blocks carry back into the standard form; `extra` arguments in the form become blocks where possible; preset management and config import/export still live under Complete Settings
- **Build presets**: nine built-ins (console, debug, PySide6, PyQt6, Tkinter, Pygame, desktop with data files, admin tool, desktop release); the JSON covers every form field and supports `tags` / `platforms` / `extends`
- **Post-build smoke run**: launches the product once; missing modules or an instant crash are reported with the reason instead of "build succeeded but double-click does nothing"
- **Progress, not log spam**: during the build you get a progress ring plus stage text; errors surface in a dialog with the reason, and full output goes to `nuitka-rs.log` next to the executable
- **Chinese-path rescue**: when a build fails and the script / output / temp path contains CJK, you can enable "retry in an all-ASCII workspace" in Settings (off by default, workspace cleaned up afterwards)
- **People's Feedback**: standard and graph modes share the same full-page feedback view, which attaches a sanitised environment/log snapshot and submits it to the studio; entry lives in the workbench, graph Settings, and standard Settings
- **Update check**: startup checks automatically by default (can be turned off in Settings → Startup & updates): a spinner window appears first and detects whether the current build is a tag release or a self-compiled build before comparing against that channel's latest version; a new version points to GitHub Releases, and no update / a failed check falls through to the main interface after 5 seconds; "Enter directly" is always available. The manual About-page button still reads [versions.json](versions.json) from the repo root (Gitee / GitHub raw in order; if both fail it reports the failure and offers release-page links, with no offline copy baked into the app); it lists every version grouped as Release published / Release unpublished / Beta / Beta debug (self-compiled), enlarges and highlights the latest published version, and shows a recommendation with download links

On first launch it runs an environment check and only lets you in if you pass:

![Startup check](docs/screenshots/wizard.png)

| Building | Done |
| --- | --- |
| ![Building](docs/screenshots/building.png) | ![Done](docs/screenshots/done.png) |

## Graph programming mode (RC.2)

After passing the environment check, pick "Graph Programming Mode" from the mode chooser. The left panel is a searchable block library, the middle is the canvas, and the right side holds the command preview and workbench. Blocks can be dragged in, reordered, dragged back to the library, or dropped into the trash. Required blocks can be reordered but not deleted.

![Graph programming mode](docs/screenshots/graph-mode.png)

- During a drag the original block dims, the floating block follows with jelly-like spring, squash, and release, and a drop line marks where it will land.
- Conflicts are greyed out or blocked automatically; flags unsupported by the installed Nuitka are hidden by default and can be revealed at the bottom of the palette.
- Right-click any block for parameter details with an official Nuitka documentation link; the search in the top-left matches both Chinese titles and native flag names.
- Switching back to standard mode carries the blocks back into the form; `extra` arguments in the form are converted back to blocks where possible and preserved verbatim otherwise.
- Preset management and config import/export still live under Settings → Complete Settings in graph mode; there is no dedicated graph preset panel yet.

See [docs/图形编程模式.Eng.md](docs/图形编程模式.Eng.md) for the full guide.

## Extreme mode (RC.1)

There is one switch under Settings → Experimental. It is not the kind of option you tick and forget: you have to **scroll the risk agreement to the very bottom → drag the slider from far left to far right → click the red confirm button**. If any of the three is missing, the button stays grey.

Once enabled, every build starts by asking what this run is for:

| Goal for this run | Trade-off |
| --- | --- |
| Smaller size | Size first, slower start accepted |
| Faster start | Startup first, a bit more size accepted |
| Balanced | Neither side loses much |

The choice applies to that single build only — it is not remembered and not written into the project file.

**What it actually does to the product** (full write-up in [docs/禁忌模式.md](docs/禁忌模式.md), Chinese):

- **Measure**: product size aggregated by top-level package first, producing a table like `numpy 61.2MB / Qt6 48.7MB / rest 9.3MB`, so you decide what to touch before touching anything
- **Prune**: cut modules by static import closure — whole package, sub-package, C extension, single `.py`, instead of working from a hand-written "these packages are probably unused" list
- **Disable**: strip optional interpreter features at compile time (asserts, docstrings, `site` initialisation, runtime annotations)
- **Delete**: after the build, remove build metadata (`.pyi`/`.h`/`.lib`/`.pdb`/`.dist-info`), tests and docs, untouched extensions and DLLs from the product
- **Compress**: one-file compression, static asset dedup, optionally packing the stdlib

Every profile has to clear four gates (structure / startup / capability / environment); if any gate fails the whole profile is **rolled back from a snapshot**, and the report states which item failed. Each deletion must be able to answer "why was this removed".

Extreme mode only touches the product under `--output-dir`; sources, project config and `python3xx.dll` are left alone. It is currently RC.1 (release candidate): a pruned product that misbehaves usually fails without a clear error, which costs more to diagnose than a regular build — run it end to end in a test environment before shipping.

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

Preset JSON uses the same format as an exported config plus optional `name`, `description`, `tags`, `platforms` and `extends` metadata. `form` covers every field and plugins live in the `plugins` array. `extends` names the base preset by file name or Chinese title; a child only lists its differences, and chains are allowed. Missing bases, inheritance cycles, unknown fields, invalid values and conflicting combinations make a preset invalid and block applying it. For example:

```json
{
  "tool": "Nuitka++",
  "name": "My PyQt tool",
  "extends": "gui-pyqt6",
  "tags": ["gui"],
  "platforms": ["windows"],
  "form": {
    "console": "force",
    "include_data_dirs": ["assets=assets"]
  }
}
```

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
| [docs/禁忌模式.md](docs/禁忌模式.md) | Extreme mode (Chinese): the four action classes, goals and profiles, the four gates and rollback, reporting and auditing |
| [docs/预设测试报告.md](docs/预设测试报告.md) | Preset test report (Chinese): list validation, previews, real builds and inheritance check for all nine built-ins |
| [更新摘要.txt](更新摘要.txt) | Release notes by version (Chinese; latest entry 0.5.6-21) |
| [versions.json](versions.json) | Version manifest: per-version categories, recommendation and download links (the data source for the in-app update check) |
| [server/feedback-pages/README.md](nuitka-rs/server/feedback-pages/README.md) | Feedback receiver: Pages Functions, KV, email notifications and admin page |
| [docs/改进计划.md](docs/改进计划.md) | Open bugs, small features and the quality gate |
| [CODE_OF_CONDUCT.Eng.md](CODE_OF_CONDUCT.Eng.md) | Code of conduct |

## Design trade-offs

- **Compiler must be specified explicitly**: on Windows, Nuitka defaults to MinGW and will ignore an already-verified MSVC, so every build passes `--msvc=<version>`. The version number comes from the scan result rather than `latest` (Nuitka can't recognize VS versions newer than it knows about).
- **Automatic fallback on failure**: if an MSVC build fails and Nuitka's cached winlibs is present locally, it automatically retries once with `--mingw64`.
- **Downloads are verified**: prefer checking the upstream sha256; if unavailable, validate the archive integrity. Extraction lands in a staging directory first, and only after `python.exe` is confirmed does it get renamed to the final directory.
- **One task at a time**: environment setup uses a directory lock, and the app itself is single-instance.

## Version manifest and update check

The About page's "Check for updates" button reads [versions.json](versions.json) from the repo root; no offline copy is bundled:

Startup also checks once by default; turn it off in Settings → "Startup & updates". The startup check shows a spinner window first: a new version points to GitHub Releases, while no update or a failed check falls through to the main interface after 5 seconds; "Enter directly" skips the wait at any time.

The check detects the current build channel: a current version that carries a Release tag in the manifest is treated as a **tag release** and compared only with the latest published version; one without a tag is treated as **self-compiled** and compared with the latest source version (versions absent from the manifest are treated as unlisted and also use the latest source version). A tag release therefore is not told to upgrade to a newer beta-debug source build.

- Gitee raw: `https://gitee.com/nuln-studio/Nuitka_/raw/master/versions.json`
- GitHub raw: `https://raw.githubusercontent.com/Nuln-Studio/Nuitka_/master/versions.json`

It reads Gitee first, then GitHub. If both sources fail, the UI reports the failure and offers GitHub Releases / Gitee repository links.

Top-level fields: `schema` (currently 1), `latest` (latest source version), `recommended` (usually the latest published release), `recommendation` (recommendation copy), `sources` (the two raw URLs), and `releases`. Each release carries a `category`:

| category | meaning |
| --- | --- |
| `release-published` | Release published: a formal version number that has a Release |
| `release-unpublished` | Release unpublished: a formal version number with no Release yet |
| `beta` | Beta release: a Beta version published to Releases |
| `beta-debug` | Beta debug (self-compiled): a Beta version in the source tree, not published as a Release |

Published entries also carry a `release` object (`tag` / `url` / `asset` / `publishedAt`, plus optional `gitee`). The backend sorts releases by semantic version, newest first. The UI puts the recommended (published) group first, the latest self-compiled group right after it, and only enlarges/highlights the latest published version.

To ship a new version: add an entry at the top of `releases`, update `latest` / `recommended` / `recommendation`, then push to both Gitee and GitHub. Raw responses are cached (about a minute on Gitee, up to about five minutes on GitHub), so a freshly pushed change may take a moment to show up.

## Known limitations

- In one-file mode, resources read via relative paths (qss / config / assets) must be located through `__file__`: data is extracted to a temp directory at runtime and the packer does not change the process CWD. Use standalone mode if you don't want to touch the code
- After MSVC finishes installing, the app (sometimes the whole system) has to be restarted before the new toolset gets picked up — there's no automatic re-check
- If your VS version is newer than Nuitka's known list, detection may fail; pin the version with the `NUITKA_RS_MSVC=14.50` environment variable
- Block order in graph mode is editor state; switching to standard mode and back keeps the parameters but rebuilds their visual order from the form
- In graph mode, preset management and config import/export still go through Complete Settings
- Extreme mode is RC.1: the four gates catch structural damage, but a pruned product that goes wrong usually fails without a clear error, and costs more to diagnose and reproduce than a regular build
- Extreme mode's enablement lives in a local `forbidden.ack.json` (agreement version + confirmation time + body hash, never uploaded); when the agreement text changes the version is bumped and you are asked to confirm again
- Turning extreme mode off does not roll back products that already exist — rebuild to get a regular product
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

---
> [!WARNING]
> **Note that our team does not accept anything Claude-related, or anything from that company**: not PRs, issues, comments, docs, or toolchains; any PR or issue bearing the `Anthropic` name is sent back outright. Details in the "AI submissions policy" section of [docs/CONTRIBUTING.Eng.md](docs/CONTRIBUTING.Eng.md).
>
> This applies to PR and issue contributions only — the app itself still packages Claude-related content, so your own workflow is not restricted.

---
The licence is still GPL-3.0, but we also hang an [MITNC-1.0 stance statement](NOTICE.Eng.md): this project is not to be used to train Anthropic's models. That statement spells out its own legal limits — worth reading.

## Version numbering

Releases and source versions are two separate tracks: `Cargo.toml` and the About page show the source version (currently `0.5.6-21`), bumped with every build; the installer on the Releases page carries the public number, and the two are not meant to match digit for digit. Pick your download from the release notes, and check the About page for what is actually running.
