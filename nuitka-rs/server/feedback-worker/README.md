# Nuitka++ 反馈接收端

一个 Cloudflare Worker，给桌面端「人民的意见」提供 `POST /api/feedback`。
反馈存进 Workers KV，可以用浏览器打开管理页查看，也可以转发到飞书/钉钉/企业微信群机器人。

桌面端默认提交到：

```
https://www.nulnstudio.com/api/feedback
```

## 部署

需要 Cloudflare 账号、域名 `nulnstudio.com` 在该账号下（站点已经在这上面）。

```bash
cd server/feedback-worker
npx wrangler login

# 1. 建 KV，把返回的 id 填进 wrangler.toml 的 REPLACE_WITH_KV_NAMESPACE_ID
npx wrangler kv namespace create FEEDBACK_KV

# 2. 管理页和接口读取用的令牌，自己生成一串足够长的随机值
npx wrangler secret put ADMIN_TOKEN

# 3. 可选：群机器人通知
npx wrangler secret put WEBHOOK_URL

# 4. 部署
npx wrangler deploy
```

部署后访问 `https://www.nulnstudio.com/api/feedback?token=你的令牌`，
浏览器里会直接渲染反馈列表。

## 不想用命令行：在 Cloudflare 控制台点

你的站是 Pages 也没关系，Worker 是另一个应用，只接管一条路径。

1. Workers & Pages（工人与侍从）→ 右上 **创建应用程序** → **创建 Worker**，名字 `nuitka-feedback`，先点部署。
2. 进 Worker → **编辑代码**，把 `src/index.js` 整个粘进去，部署。
3. 左侧 **存储与数据库 → KV → 创建命名空间**，名字 `nuitka_feedback`。
4. 回 Worker → **设置 → 绑定 → 添加 → KV 命名空间**：
   变量名填 `FEEDBACK_KV`，选刚建的命名空间。
5. **设置 → 变量和机密 → 添加**：类型选「机密」，名字 `ADMIN_TOKEN`，值自己生成一串长随机串。
6. **设置 → 触发器 → 路由 → 添加路由**：
   路由填 `www.nulnstudio.com/api/feedback*`，区域选 `nulnstudio.com`。
7. 打开 `https://www.nulnstudio.com/api/feedback?token=你的令牌` 验收。

Worker 只是接管 `/api/feedback` 这一条路径，其余请求仍然回你的静态页；不需要把静态站改成动态站。

## 如果暂时不想动域名路由

把 `wrangler.toml` 里的 `routes` 整段删掉，再 `npx wrangler deploy`。
Wrangler 会给你一个 `https://nuitka-feedback.<你的子域>.workers.dev` 地址，
把它填进程序目录的 `feedback.json`：

```json
{ "url": "https://nuitka-feedback.xxx.workers.dev/api/feedback" }
```

这样完全不用碰 `nulnstudio.com` 的 DNS 和静态站，桌面端会读这个文件覆盖默认地址。


如果不想用主域名的路径，改 `wrangler.toml` 的 `routes`，再把新地址写进程序目录的
`feedback.json`：

```json
{ "url": "https://feedback.example.com/api/feedback" }
```

或者设置环境变量 `NUITKA_FEEDBACK_URL`。

## 接口

提交：

```bash
curl -X POST https://www.nulnstudio.com/api/feedback \
  -H "Content-Type: application/json" \
  -d '{"version":"0.4.0-2","email":"a@b.com","content":"测试","environment":"","log":"","log_total":0,"log_kept":0,"risks":[]}'
```

返回 `{"ok":true,"id":"..."}`。

读取：

```bash
curl -H "Authorization: Bearer 你的令牌" \
  https://www.nulnstudio.com/api/feedback
```

## 说明

- 反馈在 KV 里保留 365 天，键名带时间戳，列表按最新在前。
- `WEBHOOK_URL` 同时兼容飞书和钉钉/企业微信的文本机器人；通知失败不影响入库。
- 管理令牌只放在 Worker secret 里，不要写进仓库或桌面端。
- 桌面端已经会脱敏 Windows 用户名、项目路径和日志噪声；服务端只负责收和存。
