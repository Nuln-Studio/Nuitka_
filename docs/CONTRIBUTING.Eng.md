# Contributing

**查看中文文档**：
[中文](CONTRIBUTING.md)

PRs are welcome here, but this isn't a repo where "opened" means "merged". Whether a change lands comes down to two things: it passes the quality gates, and it follows the conventions below.

## Getting started

1. Fork, then branch off `master`. **Don't open a PR straight against `master`** — `master` is protected and the PR has to pass checks before it merges.
2. Run the quality gates below.
3. Open the PR and tick off every box in the template.

Name branches by the kind of change. `patch-1` tells nobody anything:

| Kind | Branch |
| --- | --- |
| New feature | `feature/xxx` |
| Bug fix | `fix/xxx` |
| Docs only | `docs/xxx` |
| Refactor, same behaviour | `refactor/xxx` |

## Quality gates

Same source as the "Build" section in the README. All of these must pass before you submit:

| Command | Where | Requirement |
| --- | --- | --- |
| `cargo build` | `nuitka-rs/` | No errors, no new warnings |
| `cargo test --lib` | `nuitka-rs/` | All green (192 as of now) |
| `cargo clippy --all-targets -- -D warnings` | `nuitka-rs/` | Must be clean (CI runs the same) |
| Frontend JS syntax check | `nuitka-rs/` | Required if you touched the frontend; see below |

For frontend changes, check every JS file:

```powershell
Get-ChildItem src/ui/web/js -Filter *.js | ForEach-Object { node --check $_.FullName }
```

Tests that actually compile an exe are skipped by default. Run them once your local environment is complete:

```bash
cargo test -- --ignored --nocapture
```

## Commit conventions

Conventional Commits — `type(scope): what it does`. Use the module name as scope so it's obvious what moved.

| type | Use |
| --- | --- |
| `feat` | New feature |
| `fix` | Bug fix |
| `refactor` | Refactor, behaviour unchanged |
| `docs` | Documentation |
| `style` | UI / styling, no logic change (usually `feat` does the job — keep `style` for PRs that touch nothing but CSS) |
| `test` | Tests |
| `chore` | Housekeeping: dependencies, build, config |

```
fix(bootstrap): 3.13 自由线程版没有二进制 wheel，换成标准版
feat(settings): Python 与编译器改成绝对路径输入框 + 浏览按钮
```

Common scopes: `bootstrap`, `toolchain`, `scanmsvc`, `scangcc`, `scannuitka`, `python_discovery`, `settings`, `build`, `ui`.

One commit, one thing. Reformatting ten files while smuggling in a feature means ten commits, not one.

## Code conventions

- **Comments explain "why", never "what".** Delete `// clear the list`; keep `// 3.13 起只认 MSVC，所以这里要拦`.
- **Wire the change into the real path.** Editing the UI without touching `toolchain::resolve()` changes nothing — that's what actually decides the toolchain, not the string on screen.
- **Paths are absolute and go through `settings`.** No hardcoded drive letters or usernames.
- **Never put "please install Visual Studio" in the UI.** That's a product red line (planning doc, line 7): when something's missing, offer the installer in-app instead of sending people off to install things.
- **Two compilers only: MSVC or Nuitka's bundled winlibs.** No third route (planning doc, line 8).
- **Chinese first, English as `.Eng.md` siblings** (`README.Eng.md`, `CONTRIBUTING.Eng.md`). The two files link to each other at the top; changing one means changing the other.
- **Version numbers and the manifest**: when bumping the source version, update `nuitka-rs/Cargo.toml`, `Cargo.lock`, `tauri.conf.json`, the About page / wizard footer, `README*`, `更新摘要.txt`, and the repo-root `versions.json`; field and category documentation lives in README's "Version manifest and update check" section.
- **UI changes cover the whole `src/ui/web` set** (`index.html`, `style.css`, `js/`, `views/`, `styles/`, `contrib/`), with before/after screenshots dropped into `docs/screenshots/`.

## Don't commit these

`target/`, `nuitka-rs.log`, `settings.json`, `last-form.json`, `.tmp-verify/`, `nuitka-crash-report.xml`, `debug.log`. Those are local run artifacts.

## What to include

| Change | Attach |
| --- | --- |
| Bug fix | Reproduction steps + the matching stretch of `nuitka-rs.log` from the program directory |
| UI change | Before / after screenshots |
| Environment issue | Python version and path, Nuitka version, compiler (MSVC toolset number or winlibs version), OS build |

## AI submissions policy

**Anything Claude-related is not accepted here. Anything.**

All of the following are sent back:

| Category | Sent back |
| --- | --- |
| The PR itself | Changes generated, written, or submitted on your behalf by Claude (Anthropic's model — Claude Code and the Sonnet / Opus / Haiku versions alike), whether or not the code is correct |
| Attribution traces | `Co-Authored-By: Claude` or `Generated with Claude Code` trailers, a PR description stating the work was done by Claude, generation markers left in code comments or file headers |
| Toolchain | Any artifact bearing the `Anthropic` name: dependencies, scripts, CI config, lockfiles, environment variables, API endpoints, directories and files such as `.claude/` or `CLAUDE.md` |
| Issues and comments | Bodies ghost-written by Claude, posts carrying Claude generation markers, Claude transcripts pasted in as-is |
| Docs and screenshots | Documentation changes bearing the Claude name; screenshots with a Claude / Claude Code interface exposed in them |

Three additions:

1. **"Delete those lines and resubmit" doesn't work.** The same change from the same submitter, re-opened with a clean diff, is still closed under this section.
2. **"Let the AI write it, then retype it yourself" is not accepted either.** If you cannot explain, line by line, why the code you submitted is written that way, it isn't ready for this repository.
3. **Being sent back comes without an explanation.** To discuss how a piece of code should be done, open an issue — don't probe with a PR.

Why the line sits here, and what it legally does and does not do under GPL-3.0, is in the [MITNC-1.0 stance statement](../NOTICE.Eng.md).

## Licence

Opening a PR means agreeing your contribution ships under **GPL-3.0** (full text in the repo root [LICENSE](../LICENSE)). That is the repo's primary licence — it has not changed, and the stance statement above does not change it.

## What gets sent back

- Formatting or renames with no gain in behaviour or readability
- A new third-party dependency with no explanation of what it buys and what it replaces
- Half a feature, half its tests, "will finish later"
- Unrelated old lints and old names swept up in the same PR
- A PR that never actually ran the quality gates (CI will say so itself)

## On "copy first, merge later"

For larger changes the author keeps a duplicate copy of the project, verifies there, and only then merges back into `nuitka-rs`. You don't have to work that way — but say where you verified and what you verified in the PR.

## Contact

Just open an issue. For security matters, don't use a public issue — email the address on the maintainer's profile.
