# 贡献指南

**Read in English**:

[English](CONTRIBUTING.Eng.md)

这个项目欢迎 PR，但它不是「提了就会合」的仓库。改动合不合，只看两件事：能不能过质量门，以及符不符合下面的约定。

## 上手



1. Fork，从 `master` 切一个分支。**不要直接往 `master` 提 PR** —— `master` 是保护分支，必须过检查才能合。

2. 按下面的质量门跑一遍。

3. 提 PR，把模板里的 Checklist 逐条打勾。

分支名按改动类型起，别用 `patch-1` 这种：



| 类型      | 分支名            |
| ------- | -------------- |
| 新功能     | `feature/xxx`  |
| 修 Bug   | `fix/xxx`      |
| 只改文档    | `docs/xxx`     |
| 重构、行为不变 | `refactor/xxx` |

## 质量门

和 README 的「构建」一节同源，提交前全部要过：



| 命令                               | 在哪跑          | 要求                                               |
| -------------------------------- | ------------ | ------------------------------------------------ |
| `cargo build`                    | `nuitka-rs/` | 无 error，不新增 warning                              |
| `cargo test --lib`               | `nuitka-rs/` | 全过（当前 192 个）                                     |
| `cargo clippy --all-targets -- -D warnings` | `nuitka-rs/` | 必须全绿（CI 也跑这一条） |
| 前端 JS 语法检查 | `nuitka-rs/` | 动了前端就必须跑，命令见下方 |

前端改动时逐个检查 JS 语法：

```powershell
Get-ChildItem src/ui/web/js -Filter *.js | ForEach-Object { node --check $_.FullName }
```

要真编出 exe 的测试默认跳过，本机环境齐全时再跑：



```
cargo test -- --ignored --nocapture
```

## 提交规范

Conventional Commits，`type(scope): 做了什么`。scope 用模块名，方便一眼看出改了哪块。



| type       | 用途                                    |
| ---------- | ------------------------------------- |
| `feat`     | 新功能                                   |
| `fix`      | 修 Bug                                 |
| `refactor` | 重构，行为不变                               |
| `docs`     | 文档                                    |
| `style`    | 界面 / 样式，不动逻辑(一般可以用feat替代，除非只修改了css文件) |
| `test`     | 测试                                    |
| `chore`    | 杂活：依赖、构建、配置                           |



```
fix(bootstrap): 3.13 自由线程版没有二进制 wheel，换成标准版
feat(settings): Python 与编译器改成绝对路径输入框 + 浏览按钮
```

scope 常用值：`bootstrap`、`toolchain`、`scanmsvc`、`scangcc`、`scannuitka`、`python_discovery`、`settings`、`build`、`ui`。

一条提交只做一件事。顺手把十个文件的格式全改了、又夹带一个功能，请拆开。

## 代码约定



* **注释只解释「为什么」**，不复述「做了什么」。`// 先清空列表` 这种删掉；`// 3.13 起只认 MSVC，所以这里要拦` 这种留着。

* **改动要接进真实链路**。改界面不改 `toolchain::resolve()`，等于没改 —— 真正生效的工具链来自那里，不是界面上那个字符串。

* **路径一律绝对路径**，并且走 `settings`，不要在代码里硬编码盘符或用户名。

* **界面不出现「请先安装 Visual Studio」这类话**。这是产品红线（见规划第 7 行）：缺什么就在界面里给补装入口，不要把用户推去装。

* **编译器只有 MSVC 或 Nuitka 自带的 winlibs**，不引入第三条路线（规划第 8 行）。

* **中文为主，英文同名加 `.Eng.md`**（`README.Eng.md`、`CONTRIBUTING.Eng.md`）。两个文件顶部要互相链接，改一个必须改另一个。

* **版本号与版本清单**：升源码版本时同步 `nuitka-rs/Cargo.toml`、`Cargo.lock`、`tauri.conf.json`、关于页 / 向导页脚、`README*`、`更新摘要.txt` 和仓库根目录的 `versions.json`；版本清单的字段与分类见 README「版本清单与检查更新」。

* 界面改动请同时改 `src/ui/web` 那一套（`index.html`、`style.css`、`js/`、`views/`、`styles/`、`contrib/`），并附前后截图到 `docs/screenshots/`。

## 不要提交的文件

`target/`、`nuitka-rs.log`、`settings.json`、`last-form.json`、`.tmp-verify/`、`nuitka-crash-report.xml`、`debug.log`。这些是本机运行产物。

## 提交什么材料



| 类型     | 附带                                                     |
| ------ | ------------------------------------------------------ |
| 修 Bug  | 复现步骤 + 程序目录 `nuitka-rs.log` 里对应的那几十行                   |
| 界面改动   | 改之前 / 改之后的截图                                           |
| 环境相关问题 | Python 版本与路径、Nuitka 版本、编译器（MSVC 工具集号或 winlibs 版本）、系统版本 |

## AI 提交政策

**本项目拒绝接受 Claude 相关的任何内容**

以下直接退回：

| 类别 | 退回的东西 |
| --- | --- |
| PR 本身 | Claude（Anthropic 的模型，含 Claude Code 及 Sonnet / Opus / Haiku 各版本）生成、代写、代提的改动，不管代码对不对 |
| 署名痕迹 | commit 里的 `Co-Authored-By: Claude`、`Generated with Claude Code`，PR 描述自述由 Claude 完成，代码注释或文件头留下的生成标记 |
| 工具链 | 任何带 `Anthropic` 字样的产物：依赖项、脚本、CI 配置、锁文件、环境变量、API 地址、`.claude/` 与 `CLAUDE.md` 这类目录和文件名 |
| Issue 与评论 | 由 Claude 代写的正文、带 Claude 生成标记的贴文、直接粘贴上来的 Claude 对话输出 |
| 文档与截图 | 带 Claude 字样的文档改动；截图里裸露 Claude / Claude Code 界面的 |

三条补充：

1. **不是「删掉那几行再提」就行** 同一份改动、同一个提交者，换一份干净 diff 重新提交，仍然按本节关闭。
2. **「让 AI 写完人再抄一遍」仍然不接受** 逐行解释不清自己交上来的代码为什么这么写，这份改动就还没到能进这个仓库的程度。
3. **退回不附解释** 想讨论某段代码该怎么做，开 Issue，不要用 PR 试探。

为什么定成这样，以及这条线在 GPL-3.0 下的法律边界，写在 [MITNC-1.0 立场声明](../NOTICE.md) 里。

## 许可证

提交 PR 即视为同意你的贡献以 **GPL-3.0** 发布（全文见仓库根目录 [LICENSE](../LICENSE)）。这是本仓库的主协议，没有变过，也不会因为上面那份立场声明而改变。

## 什么时候会被挡回来



* 只做了格式化、重命名，没有行为或可读性上的收益

* 引入新的第三方依赖却没说为什么、换不掉什么

* 一半功能、一半测试，靠「以后再补」

* 把不相关的旧 lint、旧命名顺手全改，混在一个 PR 里

* 实际上没跑过质量门（CI 会直接告诉你）

## 关于「先副本后合并」

作者本人做较大改动时，会先复制一份副本目录验证，跑通了才并回 `nuitka-rs`。你不需要照做，但 PR 里请说明你在哪验证过、验证了什么。

## 联系方式

开 Issue 就行。安全问题不要发公开 Issue，走维护者主页上的邮箱。
