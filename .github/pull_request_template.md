## 这个 PR 做了什么

<!-- 一两句说清。改的是哪块：bootstrap / toolchain / scanmsvc / scangcc / settings / build / ui -->

## 相关 Issue

<!-- Closes #123。没有就写「无」 -->

## 验证方式

| 命令 | 跑了没 | 结果 |
| --- | --- | --- |
| `cargo build` | | |
| `cargo test --lib` | | |
| `cargo clippy --all-targets -- -D warnings` | | |
| 前端 JS 逐个 `node --check`（`src/ui/web/js/*.js`） | | |

> 动了前端才需要最后一行；命令见 `docs/CONTRIBUTING.md` 的质量门。clippy 现在要求**全绿**（`-D warnings`），CI 跑的是同一条。

## Checklist

- [ ] 我跑过测试了吗？（`cargo test --lib` 全过）
- [ ] 我更新文档了吗？（改了行为就要改 README，中英两份都得动）
- [ ] 改动接进真实链路了吗？（改界面不改 `toolchain::resolve()` 等于没改）
- [ ] 注释只解释「为什么」，没有复述「做了什么」的废话
- [ ] 没有提交 `target/`、`nuitka-rs.log`、`settings.json`、`.tmp-verify/`
- [ ] 界面改动附了前后截图（放在 `docs/screenshots/`）
- [ ] 没有把不相关的格式化混进来
- [ ] 这个 PR 不含任何 Claude 相关内容，也没有任何带 `Anthropic` 字样的工具链产物（见 `docs/CONTRIBUTING.md` 的「AI 提交政策」，不符合会直接关闭）

## 界面改动截图

<!-- 改之前 / 改之后，各一张。没改界面就删掉这一节 -->

## 破坏性改动 / 需要重启 / 需要额外安装

<!-- 比如：需要重装 Python、需要重启程序才能扫到新装的 MSVC、改了 settings.json 字段名要迁移。
     没有就写「无」 -->
