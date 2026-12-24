# Nuitka++ 反馈接收端（Pages Functions 版）

适合站点已经在 Cloudflare Pages 上的情况（比如 `nuln-home-page`）。
不用新建 Worker，不用加路由、改 DNS：把函数文件放进站点仓库，跟静态页一起部署。

## 放文件

把本目录的 `functions/api/feedback.js` 复制到站点仓库**根目录**的同一路径：

```
你的站点仓库/
├── index.html
├── ...
└── functions/
    └── api/
        └── feedback.js
```

Pages 会自动把 `functions/api/feedback.js` 映射到 `https://www.nulnstudio.com/api/feedback`。
原有静态文件不动。

## 建 KV 并绑定

1. Cloudflare → **存储与数据库 → KV → 创建命名空间**，名字填 `FEEDBACK_KV`（跟函数里读的绑定名一致，少记一个名字）。
2. 打开 Pages 项目 `nuln-home-page` → **设置 → 函数 → KV 命名空间绑定**：
   - 变量名：`FEEDBACK_KV`
   - 命名空间：选刚建的 `FEEDBACK_KV`
3. 同一个设置页 → **环境变量**，添加：
   - `ADMIN_TOKEN`：自己生成一串长随机值，点「加密」
   - 可选 `WEBHOOK_URL`：飞书/钉钉/企业微信群机器人地址

## 部署

提交并推送站点仓库，Pages 会自动构建。部署完成后打开：

```
https://www.nulnstudio.com/api/feedback?token=你的ADMIN_TOKEN
```

浏览器里能看到反馈列表就成功了。

## 验收

```bash
curl -X POST https://www.nulnstudio.com/api/feedback \
  -H "Content-Type: application/json" \
  -d '{"version":"0.4.0-2","email":"a@b.com","content":"测试","environment":"","log":"","log_total":0,"log_kept":0,"risks":[]}'
```

应返回 `{"ok":true,"id":"..."}`。

## 让反馈直接进邮箱（Cloudflare Email Sending）

默认只入库，不发邮件。配好下面几项后，每提交一条就会发一封到工坊邮箱。

1. Cloudflare → **计算 → 电子邮件服务 → Email Sending → Onboard Domain**，选 `nulnstudio.com`，Done。
   Cloudflare 会自动加 `cf-bounce` 的 MX/SPF/DKIM 记录，等 5–15 分钟生效。
2. **电子邮件服务 → Email Routing → 目标地址**，添加 `nuln_studio0707@163.com`，
   去这个邮箱里点验证链接。
   Free 计划只能发给账号里已验证的收件地址。
3. 右上头像 → **My Profile → API Tokens → Create Token → Custom token**：
   - 权限：Account → Email Sending → Edit
   - 账户资源：选你的账户
   复制生成的 token。
4. Pages 项目 → **设置 → 变量与秘密**，添加：

   | 名称 | 类型 | 值 |
   | --- | --- | --- |
   | `EMAIL_API_TOKEN` | 机密 | 上一步的 token |
   | `EMAIL_ACCOUNT_ID` | 文本 | Cloudflare 账户 ID |
   | `EMAIL_FROM` | 文本 | `feedback@nulnstudio.com`（必须是已接入的域名） |
   | `NOTIFY_EMAIL` | 文本 | `nuln_studio0707@163.com` |

5. 重新部署一次（变量改动下次部署才生效），提交一条测试反馈，邮箱里应收到邮件。

没配 `EMAIL_API_TOKEN` 时函数会跳过发信，只入库，不影响提交。
邮件发送失败只会写日志，不会让用户的反馈丢失。

## 说明

- 桌面端默认就提交到 `https://www.nulnstudio.com/api/feedback`，不用改配置。
- 反馈在 KV 保留 365 天，管理页按最新在前。
- Pages Functions 的请求额度跟 Pages 走；KV 免费额度够这个小工具用。
- 如果站点构建后函数没生效，确认 `functions/` 在 Pages 项目的根目录（不是构建输出目录）。

## 管理页

浏览器打开 `https://www.nulnstudio.com/api/feedback?token=你的ADMIN_TOKEN`（带 `Accept: text/html` 时返回内置页面）：

- 左侧导航 + 顶部面包屑的后台布局，四张统计卡（全部 / 今日 / 近 7 天 / 附带日志）
- 列表：时间、回信邮箱、版本、内容摘要、日志行数、操作
- 搜索框（邮箱 / 内容 / 环境 / 日志）、版本筛选、导出当前结果为 JSON
- 点任意一行从右侧打开详情抽屉，看环境、日志、路径提醒；Esc 或点遮罩关闭
- 每行和抽屉里都有「删除」，确认后调 `DELETE /api/feedback?id=...`
- 分页每页 10 条；窄屏自动隐藏侧栏

页面样式和交互全在函数的 `renderHtml()` 里（CSS + 一段内联 JS），改它就能改样子，不用动别的地方。

接口行为：

| 方法 | 作用 | 鉴权 |
| --- | --- | --- |
| `POST /api/feedback` | 提交反馈，入库 + 发邮件 | 无 |
| `GET /api/feedback` | 列表（`Accept: text/html` 返回管理页） | `ADMIN_TOKEN` |
| `DELETE /api/feedback?id=...` | 删一条 | `ADMIN_TOKEN` |

`POST` 的返回里多了个 `mail` 字段，方便排查邮件通道：

- `sent`：Cloudflare 已接收
- `skipped`：没配 `EMAIL_API_TOKEN` / `EMAIL_ACCOUNT_ID`
- `failed 403 email.sending.error....`：token 权限、域名或收件地址的问题，原因写在后面

