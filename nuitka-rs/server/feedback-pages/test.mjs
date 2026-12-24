import assert from "node:assert/strict";
import test from "node:test";

import { onRequest } from "./functions/api/feedback.js";

class FakeKV {
  constructor() {
    this.map = new Map();
  }

  async put(key, value) {
    this.map.set(key, value);
  }

  async get(key, type) {
    const raw = this.map.get(key);
    if (!raw) {
      return null;
    }
    return type === "json" ? JSON.parse(raw) : raw;
  }

  async list({ prefix = "", limit = 1000 } = {}) {
    const keys = [...this.map.keys()]
      .filter((key) => key.startsWith(prefix))
      .sort()
      .slice(0, limit);
    return { keys: keys.map((name) => ({ name })) };
  }

  async delete(key) {
    this.map.delete(key);
  }
}

function makeEnv(extra = {}) {
  return { FEEDBACK_KV: new FakeKV(), ADMIN_TOKEN: "secret", ...extra };
}

function call(env, method, path, body, headers = {}) {
  const request = new Request(`https://www.nulnstudio.com/api/feedback${path}`, {
    method,
    headers: { "Content-Type": "application/json", ...headers },
    body,
  });
  return onRequest({ request, env });
}

function payload(overrides = {}) {
  return {
    app: "Nuitka++",
    version: "0.2.0",
    email: "a@b.com",
    content: "希望加个开关",
    environment: "系统 Windows 11",
    log: "INFO  开始打包",
    log_total: 3,
    log_kept: 2,
    risks: ["项目路径包含中文"],
    ...overrides,
  };
}

test("Pages Function 能入库并返回 id", async () => {
  const env = makeEnv();
  const response = await call(env, "POST", "", JSON.stringify(payload()));
  assert.equal(response.status, 200);
  const data = await response.json();
  assert.equal(data.ok, true);
  assert.match(data.id, /^[0-9a-f-]{36}$/);
  assert.equal(env.FEEDBACK_KV.map.size, 1);
});

test("Pages Function 拒绝空内容和坏邮箱", async () => {
  const env = makeEnv();
  const empty = await call(env, "POST", "", JSON.stringify(payload({ content: "" })));
  assert.equal(empty.status, 400);
  const bad = await call(env, "POST", "", JSON.stringify(payload({ email: "nope" })));
  assert.equal(bad.status, 400);
  assert.equal(env.FEEDBACK_KV.map.size, 0);
});

test("配置了 Email Sending 时向工坊邮箱发通知", async () => {
  const env = makeEnv({
    EMAIL_API_TOKEN: "token",
    EMAIL_ACCOUNT_ID: "acc-123",
    NOTIFY_EMAIL: "team@example.com",
    EMAIL_FROM: "feedback@nulnstudio.com",
  });
  const original = globalThis.fetch;
  let captured = null;
  globalThis.fetch = async (url, options) => {
    captured = { url, options };
    return new Response(JSON.stringify({ success: true }), { status: 200 });
  };
  try {
    const response = await call(env, "POST", "", JSON.stringify(payload()));
    assert.equal(response.status, 200);
    assert.equal((await response.json()).mail, "sent");
  } finally {
    globalThis.fetch = original;
  }

  assert.ok(captured);
  assert.match(captured.url, /accounts\/acc-123\/email\/sending\/send$/);
  const body = JSON.parse(captured.options.body);
  assert.equal(body.to, "team@example.com");
  assert.equal(body.from, "feedback@nulnstudio.com");
  assert.match(body.subject, /Nuitka\+\+ 反馈/);
  assert.match(body.text, /希望加个开关/);
});

test("邮件接口报错时反馈仍入库，并回传失败原因", async () => {
  const env = makeEnv({
    EMAIL_API_TOKEN: "token",
    EMAIL_ACCOUNT_ID: "acc-123",
    NOTIFY_EMAIL: "team@example.com",
  });
  const original = globalThis.fetch;
  globalThis.fetch = async () =>
    new Response(
      JSON.stringify({ success: false, errors: [{ code: 10102, message: "email.sending.error.authentication.forbidden" }] }),
      { status: 403 },
    );
  try {
    const response = await call(env, "POST", "", JSON.stringify(payload()));
    assert.equal(response.status, 200);
    const data = await response.json();
    assert.equal(data.ok, true);
    assert.match(data.mail, /^failed 403 email\.sending\.error\.authentication\.forbidden/);
  } finally {
    globalThis.fetch = original;
  }
  assert.equal(env.FEEDBACK_KV.map.size, 1);
});

test("没有 Email Sending 配置时只入库，不调邮件接口", async () => {
  const env = makeEnv();
  const original = globalThis.fetch;
  let called = false;
  globalThis.fetch = async () => {
    called = true;
    return new Response("{}", { status: 200 });
  };
  try {
    await call(env, "POST", "", JSON.stringify(payload()));
  } finally {
    globalThis.fetch = original;
  }
  assert.equal(called, false);
});

test("Pages Function 管理页需要 token 并按时间倒序", async () => {
  const env = makeEnv();
  await call(env, "POST", "", JSON.stringify(payload({ content: "第一条" })));
  await new Promise((resolve) => setTimeout(resolve, 2));
  await call(env, "POST", "", JSON.stringify(payload({ content: "第二条" })));

  assert.equal((await call(env, "GET", "")).status, 401);

  const response = await call(env, "GET", "", undefined, {
    Authorization: "Bearer secret",
  });
  assert.equal(response.status, 200);
  const data = await response.json();
  assert.equal(data.count, 2);
  assert.equal(data.items[0].content, "第二条");
  assert.equal(data.items[1].content, "第一条");
});

test("Pages Function 浏览器打开渲染 HTML", async () => {
  const env = makeEnv();
  await call(env, "POST", "", JSON.stringify(payload()));
  const response = await call(env, "GET", "?token=secret", undefined, {
    Accept: "text/html",
  });
  assert.match(response.headers.get("content-type"), /text\/html/);
  const html = await response.text();
  assert.match(html, /人民的意见/);
  assert.match(html, /class="layout"/);
  assert.match(html, /id="data"/);
  assert.match(html, /id="rows"/);
  assert.match(html, /id="drawer"/);
  assert.match(html, /a@b\.com/);
});

test("管理页把反馈内容当数据注入，不拼进 HTML", async () => {  const env = makeEnv();
  const injected = '</script><img src=x onerror="alert(1)">';
  await call(env, "POST", "", JSON.stringify(payload({ content: injected })));
  const html = await (await call(env, "GET", "?token=secret", undefined, {
    Accept: "text/html",
  })).text();
  assert.equal(html.includes("<img src=x"), false);
  assert.match(html, /\\u003c\/script/);
});

test("管理页删除反馈需要 token", async () => {
  const env = makeEnv();
  await call(env, "POST", "", JSON.stringify(payload()));
  const id = (await (await call(env, "GET", "?token=secret")).json()).items[0].id;

  assert.equal((await call(env, "DELETE", `?id=${id}`)).status, 401);
  assert.equal(
    (await call(env, "DELETE", `?id=${id}`, undefined, { Authorization: "Bearer wrong" })).status,
    401,
  );
  assert.equal(env.FEEDBACK_KV.map.size, 1);
});

test("管理页能删掉一条反馈", async () => {
  const env = makeEnv();
  await call(env, "POST", "", JSON.stringify(payload({ content: "保留" })));
  await new Promise((resolve) => setTimeout(resolve, 2));
  await call(env, "POST", "", JSON.stringify(payload({ content: "删掉" })));
  const listed = await (await call(env, "GET", "?token=secret")).json();
  const target = listed.items.find((item) => item.content === "删掉");

  const removed = await call(env, "DELETE", `?id=${target.id}&token=secret`);
  assert.equal(removed.status, 200);
  assert.equal((await removed.json()).ok, true);
  assert.equal(env.FEEDBACK_KV.map.size, 1);

  const rest = await (await call(env, "GET", "?token=secret")).json();
  assert.equal(rest.count, 1);
  assert.equal(rest.items[0].content, "保留");

  assert.equal((await call(env, "DELETE", `?id=${target.id}&token=secret`)).status, 404);
  assert.equal((await call(env, "DELETE", "?id=nope&token=secret")).status, 400);
});

test("管理页内联脚本语法有效", async () => {
  const env = makeEnv();
  await call(env, "POST", "", JSON.stringify(payload()));
  const html = await (await call(env, "GET", "?token=secret", undefined, {
    Accept: "text/html",
  })).text();
  const data = /<script id="data" type="application\/json">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(data, "找不到数据脚本");
  assert.equal(JSON.parse(data[1]).length, 1);
  const inline = /<script>([\s\S]*?)<\/script>/.exec(html.slice(html.indexOf('id="data"')));
  assert.ok(inline, "找不到内联脚本");
  assert.doesNotThrow(() => new Function(inline[1]));
});