// 用最小的假 Tauri 桥验证共享保存队列；真正写盘、修订号和原子替换由 Rust 测试覆盖。
import test from 'node:test';
import assert from 'node:assert/strict';
import { fileURLToPath, pathToFileURL } from 'node:url';
import path from 'node:path';

const modulePath = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  '../src/ui/web/js/project-store.js',
);
let moduleVersion = 0;
// core.js 在首次 import 时缓存桥对象，所以测试只换它背后的当前场景。
const tunnel = { current: null };
globalThis.window = {
  __TAURI__: {
    core: { invoke: (...args) => tunnel.current.invoke(...args) },
    event: {
      listen: (name, callback) => tunnel.current.listen(name, callback),
    },
  },
};

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((ok, fail) => {
    resolve = ok;
    reject = fail;
  });
  return { promise, resolve, reject };
}

function project(revision, script, order = ['onefile'], options = {}) {
  return {
    schema: 'nuitka-rs.project',
    version: options.version || 2,
    revision,
    saved_unix: 100 + revision,
    form: { script, name: '', mode: 'onefile' },
    graph: { order, blocks: options.blocks || [] },
  };
}

function loaded(projectValue, overrides = {}) {
  return {
    project: projectValue,
    state: projectValue ? 'loaded' : 'empty',
    notice: null,
    blocked: false,
    path: 'C:\\Users\\tester\\AppData\\Local\\Nuitka++\\recovery\\current-project.json',
    ...overrides,
  };
}

async function harness({ autoSave = true, loadResult = loaded(null), save = null } = {}) {
  const calls = [];
  const listeners = new Map();
  const invoke = async (command, args) => {
    calls.push({ command, args });
    if (command === 'read_config') {
      return { settings: { auto_save_last: autoSave }, form: null };
    }
    if (command === 'load_project') return loadResult;
    if (command === 'save_project') {
      if (save) return save(args, calls);
      return { revision: args.revision, saved_unix: 100 + args.revision };
    }
    if (command === 'confirm_close') return null;
    throw new Error('unexpected command: ' + command);
  };
  moduleVersion += 1;
  tunnel.current = {
    invoke,
    listen: async (name, callback) => {
      listeners.set(name, callback);
      return () => listeners.delete(name);
    },
  };
  const module = await import(pathToFileURL(modulePath).href + '?case=' + moduleVersion);
  return {
    store: module,
    calls,
    listeners,
    saves: () => calls.filter((entry) => entry.command === 'save_project').map((entry) => entry.args),
  };
}

test('restoring a valid snapshot does not write it back at startup', async () => {
  const loadedValue = loaded(project(7, 'restored.py', ['onefile', 'lto']));
  const { store, saves, calls } = await harness({ loadResult: loadedValue });
  const result = await store.initProjectStore();
  assert.equal(result.project.revision, 7);
  assert.equal(saves().length, 0);
  assert.equal(calls.filter((entry) => entry.command === 'load_project').length, 1);
  assert.deepEqual(store.getGraphOrder(), ['onefile', 'lto']);
  assert.equal(store.projectStatus().kind, 'saved');
});

test('graph-only blocks and their empty values are sent back intact and survive standard handoff', async () => {
  const blocks = [
    { id: 'icon', value: '' },
    { id: 'raw:--noinclude-dlls', value: '' },
    { id: 'uac-admin', value: true },
  ];
  const loadedValue = loaded(project(4, 'blocks.py', blocks.map((b) => b.id), { blocks }));
  const { store, saves } = await harness({ loadResult: loadedValue });
  await store.initProjectStore();
  assert.deepEqual(store.getGraphState().blocks, blocks);
  assert.equal(store.getGraphState().legacy, false);

  store.saveGraphProject({ script: 'blocks.py' }, { order: blocks.map((b) => b.id), blocks });
  await store.flushProject();
  assert.deepEqual(saves()[0].project.graph.blocks, blocks);
  assert.equal(saves()[0].project.graph.legacy, undefined);

  // 仅重新开启自动保存不是标准表单编辑，不应清掉图形专有状态。
  store.saveStandardProject({ script: 'blocks.py' }, { preserveGraph: true });
  await store.flushProject();
  assert.deepEqual(saves()[1].project.graph.blocks, blocks);

  // 标准模式真正改动后以表单为准，不再拿旧的图形专有积木覆盖表单。
  store.saveStandardProject({ script: 'changed-in-standard.py' });
  await store.flushProject();
  assert.deepEqual(saves()[2].project.graph.blocks, []);
  assert.deepEqual(saves()[2].project.graph.order, ['icon', 'raw:--noinclude-dlls', 'uac-admin']);
});

test('a v1 snapshot is marked as order-only so the model can restore missing selected blocks', async () => {
  const loadedValue = loaded(project(5, 'old.py', ['icon', 'raw:--follow-stdlib'], {
    version: 1,
    blocks: [],
  }));
  const { store, saves } = await harness({ loadResult: loadedValue });
  await store.initProjectStore();
  assert.equal(store.getGraphState().legacy, true);
  assert.deepEqual(store.getGraphState().blocks, []);
  assert.equal(saves().length, 0, '升级格式只在用户下一次修改时写入');
});

test('close listener is ready before initialization and edits cannot slip in before restore', async () => {
  const { store, saves, listeners } = await harness();
  assert.equal(typeof listeners.get('project:flush-before-close'), 'function');
  assert.equal(store.saveStandardProject({ script: 'too-early.py' }), false);
  assert.equal(saves().length, 0);
  await store.initProjectStore();
  assert.equal(store.saveStandardProject({ script: 'after-restore.py' }), true);
  await store.flushProject();
  assert.equal(saves().length, 1);
  assert.equal(saves()[0].project.form.script, 'after-restore.py');
});

test('an in-flight write coalesces newer edits to the newest revision and preserves graph order', async () => {
  const first = deferred();
  const second = deferred();
  const pendingSaves = [first, second];
  const { store, saves } = await harness({
    save: (args) => pendingSaves.shift().promise,
  });
  await store.initProjectStore();
  const seenStatuses = [];
  store.onProjectStatus((status) => seenStatuses.push(status.kind));
  store.saveStandardProject({ script: 'one.py' });
  store.saveGraphProject({ script: 'two.py' }, ['include-pkg', 'onefile']);
  store.saveStandardProject({ script: 'three.py' });
  assert.equal(saves().length, 1);
  assert.equal(saves()[0].revision, 1);
  first.resolve({ revision: 1, saved_unix: 101 });
  await Promise.resolve();
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(saves().length, 2);
  assert.equal(saves()[1].revision, 3);
  assert.equal(saves()[1].project.form.script, 'three.py');
  assert.deepEqual(saves()[1].project.graph.order, ['include-pkg', 'onefile']);
  second.resolve({ revision: 3, saved_unix: 103 });
  await store.flushProject();
  assert.equal(store.projectStatus().kind, 'saved');
  assert.equal(store.projectStatus().revision, 3);
  assert.equal(saves().length, 2, '中间修订号不得单独再写一次');
  assert.ok(seenStatuses.includes('saved'), '最后一次确认后即使写循环尚未收尾，也要通知界面已保存');
});

test('a failed write is retried immediately by flush with the same revision', async () => {
  let attempts = 0;
  const { store, saves } = await harness({
    save: async (args) => {
      attempts += 1;
      if (attempts === 1) throw new Error('模拟磁盘写入失败');
      return { revision: args.revision, saved_unix: 202 };
    },
  });
  await store.initProjectStore();
  store.saveStandardProject({ script: 'retry.py' });
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(store.projectStatus().kind, 'error');
  assert.match(store.projectStatus().detail, /模拟磁盘写入失败/);
  assert.equal(saves().length, 1);

  await store.flushProject();
  assert.equal(saves().length, 2);
  assert.equal(saves()[1].revision, saves()[0].revision);
  assert.equal(store.projectStatus().kind, 'saved');
  assert.equal(store.projectStatus().revision, 1);
  // 出错时安排的自动重试定时器应在 flush 重试前被取消。
  store.setAutoSaveEnabled(false);
});

test('editing during a failed write moves straight to the newer snapshot', async () => {
  const first = deferred();
  const second = deferred();
  const attempts = [first, second];
  const { store, saves } = await harness({ save: () => attempts.shift().promise });
  await store.initProjectStore();
  store.saveStandardProject({ script: 'old.py' });
  store.saveStandardProject({ script: 'new.py' });
  first.reject(new Error('旧快照写入失败'));
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(saves().length, 2);
  assert.equal(saves()[1].revision, 2);
  assert.equal(saves()[1].project.form.script, 'new.py');
  second.resolve({ revision: 2, saved_unix: 302 });
  await store.flushProject();
  assert.equal(store.projectStatus().kind, 'saved');
  assert.equal(store.projectStatus().revision, 2);
});

test('turning autosave off drops pending work and ignores later edits until re-enabled', async () => {
  const inFlight = deferred();
  const { store, saves } = await harness({ save: () => inFlight.promise });
  await store.initProjectStore();
  store.saveStandardProject({ script: 'already-writing.py' });
  store.saveStandardProject({ script: 'pending-not-written.py' });
  store.setAutoSaveEnabled(false);
  assert.equal(store.projectStatus().kind, 'off');
  store.saveStandardProject({ script: 'while-off.py' });
  inFlight.resolve({ revision: 1, saved_unix: 401 });
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(saves().length, 1);
  assert.equal(saves()[0].project.form.script, 'already-writing.py');

  store.setAutoSaveEnabled(true);
  store.saveStandardProject({ script: 'enabled-again.py' });
  await store.flushProject();
  assert.equal(saves().length, 2);
  assert.equal(saves()[1].revision, 3);
  assert.equal(saves()[1].project.form.script, 'enabled-again.py');
});

test('native close waits for the final commit before confirming', async () => {
  const finalWrite = deferred();
  const { store, saves, listeners, calls } = await harness({ save: () => finalWrite.promise });
  await store.initProjectStore();
  const listener = listeners.get('project:flush-before-close');
  assert.equal(typeof listener, 'function');
  store.saveStandardProject({ script: 'last-edit.py' });
  let closed = false;
  const closing = listener().then(() => {
    closed = true;
  });
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(closed, false, '写入返回前不得确认关闭');
  assert.equal(calls.some((entry) => entry.command === 'confirm_close'), false);
  finalWrite.resolve({ revision: 1, saved_unix: 501 });
  await closing;
  assert.equal(saves().length, 1);
  assert.equal(saves()[0].project.form.script, 'last-edit.py');
  assert.equal(store.projectStatus().kind, 'saved');
  assert.equal(calls.filter((entry) => entry.command === 'confirm_close').length, 1);
});

test('legacy snapshot migrates only after it was loaded and autosave is on', async () => {
  const legacy = loaded(project(0, 'legacy.py', []), { state: 'legacy' });
  const enabled = await harness({ loadResult: legacy });
  const result = await enabled.store.initProjectStore();
  assert.equal(result.migrated, true);
  await enabled.store.flushProject();
  assert.equal(enabled.saves().length, 1);
  assert.equal(enabled.saves()[0].revision, 1);
  assert.equal(enabled.saves()[0].project.form.script, 'legacy.py');

  const disabled = await harness({ autoSave: false, loadResult: legacy });
  const ignored = await disabled.store.initProjectStore();
  assert.equal(ignored.project, null);
  assert.equal(disabled.saves().length, 0);
  assert.equal(disabled.store.projectStatus().kind, 'off');
});

test('blocked snapshots never send save_project and report a persistent error state', async () => {
  const { store, saves } = await harness({
    loadResult: loaded(null, {
      state: 'blocked',
      blocked: true,
      notice: '工程快照来自更新版本，自动保存已暂停。',
    }),
  });
  const result = await store.initProjectStore();
  assert.equal(result.blocked, true);
  assert.equal(store.saveStandardProject({ script: 'must-not-write.py' }), false);
  assert.equal(saves().length, 0);
  assert.equal(store.projectStatus().kind, 'blocked');
  assert.match(store.projectStatus().detail, /更新版本/);
});
