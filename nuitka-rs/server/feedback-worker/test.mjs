import assert from "node:assert/strict";
import test from "node:test";

import worker from "./src/index.js";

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
}

function makeEnv(extra = {}) {
  return { FEEDBACK_KV: new FakeKV(), ADMIN_TOKEN: "secret", ...extra };
}

function request(method, path, body, headers = {}) {
  return new Request(`https://feedback.test${path}`, {
    method,
    headers: { "Content-Type": "application/json", ...headers },
    body,
  });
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

test("POST 校验通过后写入 KV 并返回 id", async () => {
  const env = makeEnv();
  const response = await worker.fetch(
    request("POST", "/api/feedback", JSON.stringify(payload())),
    env,
  );
  assert.equal(response.status, 200);
  const data = await response.json();
  assert.equal(data.ok, true);
  assert.match(data.id, /^[0-9a-f-]{36}$/);
  assert.equal(env.FEEDBACK_KV.map.size, 1);

  const stored = JSON.parse([...env.FEEDBACK_KV.map.values()][0]);
  assert.equal(stored.email, "a@b.com");
  assert.equal(stored.content, "希望加个开关");
  assert.equal(stored.at.length > 10, true);
});

test("空内容或坏邮箱返回 400", async () => {
  const env = makeEnv();
  const empty = await worker.fetch(
    request("POST", "/api/feedback", JSON.stringify(payload({ content: "  " }))),
    env,
  );
  assert.equal(empty.status, 400);

  const badEmail = await worker.fetch(
    request("POST", "/api/feedback", JSON.stringify(payload({ email: "not-an-email" }))),
    env,
  );
  assert.equal(badEmail.status, 400);
  assert.equal(env.FEEDBACK_KV.map.size, 0);
});

test("GET 没 token 返回 401，有 token 按时间倒序返回", async () => {
  const env = makeEnv();
  await worker.fetch(
    request("POST", "/api/feedback", JSON.stringify(payload({ content: "第一条" }))),
    env,
  );
  await new Promise((resolve) => setTimeout(resolve, 2));
  await worker.fetch(
    request("POST", "/api/feedback", JSON.stringify(payload({ content: "第二条" }))),
    env,
  );

  const denied = await worker.fetch(request("GET", "/api/feedback"), env);
  assert.equal(denied.status, 401);

  const allowed = await worker.fetch(
    request("GET", "/api/feedback", undefined, { Authorization: "Bearer secret" }),
    env,
  );
  assert.equal(allowed.status, 200);
  const data = await allowed.json();
  assert.equal(data.ok, true);
  assert.equal(data.count, 2);
  assert.equal(data.items[0].content, "第二条");
  assert.equal(data.items[1].content, "第一条");
});

test("浏览器带 token 打开时渲染 HTML", async () => {
  const env = makeEnv();
  await worker.fetch(
    request("POST", "/api/feedback", JSON.stringify(payload())),
    env,
  );
  const response = await worker.fetch(
    request("GET", "/api/feedback?token=secret", undefined, { Accept: "text/html" }),
    env,
  );
  assert.equal(response.status, 200);
  assert.match(response.headers.get("content-type"), /text\/html/);
  const html = await response.text();
  assert.match(html, /Nuitka\+\+ 反馈/);
  assert.match(html, /a@b\.com/);
});

test("OPTIONS 与未知路径", async () => {
  const env = makeEnv();
  const options = await worker.fetch(request("OPTIONS", "/api/feedback"), env);
  assert.equal(options.status, 204);
  const missing = await worker.fetch(request("GET", "/other"), env);
  assert.equal(missing.status, 404);
});
