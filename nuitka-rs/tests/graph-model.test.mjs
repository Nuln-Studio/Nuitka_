import test from 'node:test';
import assert from 'node:assert/strict';
import {
  captureGraphModel, composeForm, createModel, restoreModelGraph, restoreModelOrder,
  applyFormToModel, applyExtraText, applyFormChanges, activateOption, removeOption,
  normalizeNumberValue, validateModel,
} from '../src/ui/web/js/graph-model.js';

test('saved graph order restores known blocks and ignores stale or duplicate ids', () => {
  const model = { order: ['onefile', 'include-pkg', 'lto', 'windows-icon'] };
  restoreModelOrder(model, ['lto', 'removed-old-option', 'onefile', 'lto', '', null]);
  assert.deepEqual(model.order, ['lto', 'onefile', 'include-pkg', 'windows-icon']);
});

test('blocks added by a newer catalog remain after the restored prefix', () => {
  const model = { order: ['onefile', 'new-option', 'lto', 'another-new'] };
  restoreModelOrder(model, ['lto', 'onefile']);
  assert.deepEqual(model.order, ['lto', 'onefile', 'new-option', 'another-new']);
  restoreModelOrder(model, []);
  assert.deepEqual(model.order, ['lto', 'onefile', 'new-option', 'another-new']);
});

function replayCatalog() {
  const options = [
    { id: 'onefile', flag: '--onefile', bindKind: 'mode', valueKind: 'none', fixedValue: 'onefile', group: 'mode', always: true, available: true },
    { id: 'console-force', flag: '--windows-console-mode=force', bindKind: 'form', valueKind: 'none', fixedValue: 'force', field: 'console', group: 'console', available: true },
    { id: 'uac-admin', flag: '--windows-uac-admin', bindKind: 'form', valueKind: 'switch', field: 'uac_admin', available: true },
    { id: 'icon', flag: '--windows-icon-from-ico', bindKind: 'form', valueKind: 'path', field: 'icon', available: true },
    { id: 'copyright', flag: '--copyright', bindKind: 'form', valueKind: 'text', field: 'copyright', available: true },
    { id: 'raw:--follow-stdlib', flag: '--follow-stdlib', bindKind: 'extra', valueKind: 'switch', available: true },
    { id: 'raw:--noinclude-dlls', flag: '--noinclude-dlls', bindKind: 'extra', valueKind: 'text', available: true },
  ];
  const byId = new Map(options.map((option) => [option.id, option]));
  const byFlag = new Map();
  for (const option of options) {
    const list = byFlag.get(option.flag) || [];
    list.push(option);
    byFlag.set(option.flag, list);
  }
  return { options, byId, byFlag };
}

test('v2 graph blocks restore empty paths, empty extra values and graphic-only switches', () => {
  const catalog = replayCatalog();
  const original = createModel({});
  original.order = ['onefile', 'console-force', 'uac-admin', 'icon', 'raw:--follow-stdlib', 'raw:--noinclude-dlls', 'copyright'];
  original.selected = new Map([
    ['onefile', true],
    ['console-force', true],
    ['uac-admin', true],
    ['icon', ''],
    ['raw:--follow-stdlib', true],
    ['raw:--noinclude-dlls', ''],
    ['copyright', ''],
  ]);
  const saved = captureGraphModel(original);
  assert.equal(saved.blocks.length, 7);
  assert.equal(saved.blocks.find((block) => block.id === 'icon').value, '');
  assert.equal(saved.blocks.find((block) => block.id === 'raw:--noinclude-dlls').value, '');

  // 模拟退出后只剩 Form 和 v2 blocks：仅靠 Form 重建只有 3 块，完整块数组必须恢复 7 块。
  const form = JSON.parse(JSON.stringify(composeForm(original, catalog)));
  const rebuilt = createModel(form);
  applyFormToModel(rebuilt, form, catalog);
  assert.equal(rebuilt.order.length, 4, '仅靠表单会丢掉空路径、空原始参数、空文本这三块');
  assert.deepEqual(
    saved.blocks.map((block) => block.id).filter((id) => !rebuilt.selected.has(id)),
    ['icon', 'raw:--noinclude-dlls', 'copyright'],
  );
  restoreModelGraph(rebuilt, catalog, JSON.parse(JSON.stringify(saved)));
  assert.deepEqual(captureGraphModel(rebuilt), saved);
  assert.equal(rebuilt.selected.get('raw:--follow-stdlib'), true);
  assert.equal(rebuilt.selected.get('raw:--noinclude-dlls'), '');
  assert.equal(rebuilt.selected.get('icon'), '');
});

test('v1 order-only snapshot recovers known selected blocks that never made it into the form', () => {
  const catalog = replayCatalog();
  const form = { mode: 'onefile', console: 'force', uac_admin: false, icon: '', copyright: '', extra: '--follow-stdlib' };
  const model = createModel(form);
  applyFormToModel(model, form, catalog);
  assert.deepEqual(model.order, ['onefile', 'console-force', 'raw:--follow-stdlib']);
  const savedOrder = ['onefile', 'console-force', 'icon', 'raw:--follow-stdlib', 'raw:--noinclude-dlls', 'copyright'];
  restoreModelGraph(model, catalog, { order: savedOrder, blocks: [], legacy: true });
  assert.deepEqual(model.order, savedOrder);
  assert.equal(model.selected.get('icon'), '');
  assert.equal(model.selected.get('raw:--noinclude-dlls'), '');
  assert.equal(model.selected.get('copyright'), '');
});

test('a v2 standard-mode save with no blocks does not resurrect removed graph-only blocks', () => {
  const catalog = replayCatalog();
  const form = { mode: 'onefile', console: 'force', icon: '', copyright: '' };
  const model = createModel(form);
  applyFormToModel(model, form, catalog);
  restoreModelGraph(model, catalog, { order: ['onefile', 'console-force', 'icon', 'raw:--noinclude-dlls'], blocks: [], legacy: false });
  assert.deepEqual(model.order, ['onefile', 'console-force']);
  assert.equal(model.selected.has('raw:--noinclude-dlls'), false);
});

test('applyExtraText removes extra blocks that disappeared from the text', () => {
  const catalog = replayCatalog();
  const model = createModel({});
  applyExtraText(model, catalog, '--follow-stdlib --noinclude-dlls=pkg/mod');
  assert.equal(model.selected.has('raw:--follow-stdlib'), true);
  assert.equal(model.selected.has('raw:--noinclude-dlls'), true);

  applyExtraText(model, catalog, '--follow-stdlib');
  assert.equal(model.selected.has('raw:--follow-stdlib'), true);
  assert.equal(model.selected.has('raw:--noinclude-dlls'), false);
  assert.equal(model.order.includes('raw:--noinclude-dlls'), false);
});

function formCatalog() {
  const options = [
    { id: 'onefile', flag: '--onefile', bindKind: 'mode', valueKind: 'none', fixedValue: 'onefile', group: 'mode', always: true, available: true },
    { id: 'icon', flag: '--windows-icon-from-ico', bindKind: 'form', valueKind: 'path', field: 'icon', available: true },
    { id: 'download', flag: '--assume-yes-for-downloads', bindKind: 'form', valueKind: 'switch', field: 'download', available: true },
    { id: 'jobs', flag: '--jobs', bindKind: 'form', valueKind: 'number', field: 'jobs', available: true },
    { id: 'progress', flag: '--show-progress', bindKind: 'form', valueKind: 'switch', field: 'progress', available: true },
    { id: 'raw:--quiet', flag: '--quiet', bindKind: 'extra', valueKind: 'switch', available: true },
  ];
  const byId = new Map(options.map((option) => [option.id, option]));
  const byFlag = new Map();
  for (const option of options) {
    const list = byFlag.get(option.flag) || [];
    list.push(option);
    byFlag.set(option.flag, list);
  }
  return { options, byId, byFlag };
}

test('closing settings only applies changed fields and keeps graph-only blocks and order', () => {
  const catalog = formCatalog();
  const model = createModel({});
  applyFormToModel(model, { mode: 'onefile', icon: '', download: false, progress: false, extra: '--quiet' }, catalog);
  // 图形模式里新建了一个还没填路径的图标积木；标准表单表达不了这个空值。
  model.selected.set('icon', '');
  model.order = ['icon', 'onefile', 'raw:--quiet'];

  assert.deepEqual(
    applyFormChanges(model, { mode: 'onefile', icon: '', download: false, progress: true, extra: '--quiet' }, catalog),
    ['progress'],
  );
  assert.equal(model.selected.get('icon'), '');
  assert.equal(model.selected.get('progress'), true);
  assert.deepEqual(model.order.slice(0, 3), ['icon', 'onefile', 'raw:--quiet']);

  applyFormChanges(model, { mode: 'onefile', icon: 'app.ico', download: false, progress: true, extra: '' }, catalog);
  assert.equal(model.selected.get('icon'), 'app.ico');
  assert.equal(model.selected.has('raw:--quiet'), false);
  assert.equal(model.selected.has('progress'), true);
  assert.equal(model.selected.has('icon'), true);
});

function dependencyCatalog() {
  const options = [
    { id: 'onefile', flag: '--onefile', bindKind: 'mode', valueKind: 'none', fixedValue: 'onefile', group: 'mode', always: true, available: true, conflicts: ['standalone'] },
    { id: 'standalone', flag: '--standalone', bindKind: 'mode', valueKind: 'none', fixedValue: 'standalone', group: 'mode', available: true, conflicts: ['onefile'] },
    { id: 'console-force', flag: '--windows-console-mode=force', helpFlag: '--windows-console-mode', bindKind: 'form', valueKind: 'none', fixedValue: 'force', field: 'console', group: 'console', available: true, conflicts: ['console-disable'] },
    { id: 'console-disable', flag: '--windows-console-mode=disable', helpFlag: '--windows-console-mode', bindKind: 'form', valueKind: 'none', fixedValue: 'disable', field: 'console', group: 'console', available: true, conflicts: ['console-force'] },
    { id: 'needs-force', flag: '--needs-force', bindKind: 'extra', valueKind: 'switch', available: true, requires: ['console-force'] },
    { id: 'needs-chain', flag: '--needs-chain', bindKind: 'extra', valueKind: 'switch', available: true, requires: ['needs-force'] },
    { id: 'onefile-only', flag: '--onefile-only', bindKind: 'extra', valueKind: 'switch', available: true, requiresMode: 'onefile' },
    { id: 'needs-onefile-only', flag: '--needs-onefile-only', bindKind: 'extra', valueKind: 'switch', available: true, requires: ['onefile-only'] },
    { id: 'alpha', flag: '--alpha', bindKind: 'extra', valueKind: 'switch', available: true, conflicts: ['beta'] },
    { id: 'beta', flag: '--beta', bindKind: 'extra', valueKind: 'switch', available: true },
  ];
  const byId = new Map(options.map((option) => [option.id, option]));
  const byFlag = new Map();
  for (const option of options) {
    const keys = new Set([
      option.flag,
      option.helpFlag,
      String(option.flag || '').split('=')[0],
    ].filter(Boolean));
    for (const key of keys) {
      const list = byFlag.get(key) || [];
      if (!list.includes(option)) list.push(option);
      byFlag.set(key, list);
    }
  }
  return { options, byId, byFlag };
}

test('switching a group removes dependent blocks transitively', () => {
  const catalog = dependencyCatalog();
  const model = createModel({});
  applyFormToModel(model, { mode: 'onefile', console: 'force' }, catalog);
  assert.equal(activateOption(model, catalog, 'needs-force').ok, true);
  assert.equal(activateOption(model, catalog, 'needs-chain').ok, true);

  const switched = activateOption(model, catalog, 'console-disable');
  assert.equal(switched.ok, true);
  assert.equal(model.selected.has('console-disable'), true);
  assert.equal(model.selected.has('console-force'), false);
  assert.equal(model.selected.has('needs-force'), false);
  assert.equal(model.selected.has('needs-chain'), false);
  assert.ok(switched.removed.includes('needs-chain'));
});

test('removing a base block removes a whole dependency chain', () => {
  const catalog = dependencyCatalog();
  const model = createModel({});
  applyFormToModel(model, { mode: 'onefile', console: 'force' }, catalog);
  assert.equal(activateOption(model, catalog, 'needs-force').ok, true);
  assert.equal(activateOption(model, catalog, 'needs-chain').ok, true);

  const removed = removeOption(model, catalog, 'console-force');
  assert.equal(removed.ok, true);
  assert.equal(model.selected.has('needs-force'), false);
  assert.equal(model.selected.has('needs-chain'), false);
});

test('a no-change settings round trip uses the current composed form as its baseline', () => {
  const catalog = formCatalog();
  const model = createModel({});
  applyFormToModel(model, { mode: 'onefile', progress: false, extra: '--quiet --jobs 4' }, catalog);
  const before = captureGraphModel(model);
  assert.equal(model.selected.get('jobs'), 4);
  assert.equal(model.rawExtraTokens.length, 0);

  const snapshot = composeForm(model, catalog);
  assert.equal(snapshot.extra, '--quiet');
  assert.equal(snapshot.jobs, 4);
  assert.deepEqual(applyFormChanges(model, snapshot, catalog), []);
  assert.deepEqual(captureGraphModel(model), before);
});

test('clearing a field in graph mode survives opening and closing settings unchanged', () => {
  const catalog = formCatalog();
  const form = { mode: 'onefile', icon: 'old.ico', progress: false, extra: '' };
  const model = createModel(form);
  applyFormToModel(model, form, catalog);
  model.selected.set('icon', '');
  const before = captureGraphModel(model);

  assert.equal(composeForm(model, catalog).icon, '');
  assert.deepEqual(applyFormChanges(model, composeForm(model, catalog), catalog), []);
  assert.equal(model.selected.get('icon'), '');
  assert.deepEqual(captureGraphModel(model), before);
});

test('removing the automatic download block turns download off', () => {
  const catalog = formCatalog();
  const model = createModel({});
  applyFormToModel(model, { download: true }, catalog);
  assert.equal(model.selected.has('download'), true);
  assert.equal(composeForm(model, catalog).download, true);

  assert.equal(removeOption(model, catalog, 'download').ok, true);
  assert.equal(model.selected.has('download'), false);
  assert.equal(composeForm(model, catalog).download, false);
  const before = captureGraphModel(model);
  assert.deepEqual(applyFormChanges(model, composeForm(model, catalog), catalog), []);
  assert.deepEqual(captureGraphModel(model), before);
});

test('numeric blocks preserve an explicit empty value and normalize their range', () => {
  const catalog = formCatalog();
  const model = createModel({});
  applyFormToModel(model, { jobs: 2 }, catalog);
  assert.equal(model.selected.get('jobs'), 2);

  model.selected.set('jobs', '');
  const saved = captureGraphModel(model);
  assert.equal(saved.blocks.find((block) => block.id === 'jobs').value, '');
  assert.equal(composeForm(model, catalog).jobs, 0);

  const form = composeForm(model, catalog);
  const rebuilt = createModel(form);
  applyFormToModel(rebuilt, form, catalog);
  restoreModelGraph(rebuilt, catalog, JSON.parse(JSON.stringify(saved)));
  assert.equal(rebuilt.selected.get('jobs'), '');
  assert.deepEqual(captureGraphModel(rebuilt), saved);

  assert.equal(normalizeNumberValue(999), 128);
  assert.equal(normalizeNumberValue('2.9'), 2);
  assert.equal(normalizeNumberValue('abc'), '');
  assert.equal(normalizeNumberValue(''), '');

  const parsed = createModel({});
  applyExtraText(parsed, catalog, '--jobs 999');
  assert.equal(parsed.selected.get('jobs'), 128);
});

test('parsed fixed-value blocks store canonical booleans and survive a v2 restore', () => {
  const catalog = dependencyCatalog();
  const model = createModel({});
  applyFormToModel(model, { mode: 'onefile', console: 'force' }, catalog);
  applyExtraText(model, catalog, '--windows-console-mode=disable');
  assert.equal(model.selected.has('console-force'), false);
  assert.equal(model.selected.get('console-disable'), true);
  assert.equal(composeForm(model, catalog).console, 'disable');

  const saved = captureGraphModel(model);
  const form = composeForm(model, catalog);
  const rebuilt = createModel(form);
  applyFormToModel(rebuilt, form, catalog);
  restoreModelGraph(rebuilt, catalog, JSON.parse(JSON.stringify(saved)));
  assert.deepEqual(captureGraphModel(rebuilt), saved);
});

test('a one-sided conflict blocks selection in both orders', () => {
  const catalog = dependencyCatalog();
  const model = createModel({});
  applyFormToModel(model, { mode: 'onefile', console: 'force' }, catalog);

  assert.equal(activateOption(model, catalog, 'alpha').ok, true);
  assert.equal(activateOption(model, catalog, 'beta').ok, false);
  assert.equal(model.selected.has('beta'), false);

  removeOption(model, catalog, 'alpha');
  assert.equal(activateOption(model, catalog, 'beta').ok, true);
  assert.equal(activateOption(model, catalog, 'alpha').ok, false);
  assert.equal(model.selected.has('alpha'), false);
});

test('switching mode from settings also removes dependents of mode-incompatible blocks', () => {
  const catalog = dependencyCatalog();
  const model = createModel({});
  applyFormToModel(model, { mode: 'onefile', console: 'force' }, catalog);
  assert.equal(activateOption(model, catalog, 'onefile-only').ok, true);
  assert.equal(activateOption(model, catalog, 'needs-onefile-only').ok, true);

  const form = composeForm(model, catalog);
  form.mode = 'standalone';
  assert.ok(applyFormChanges(model, form, catalog).includes('mode'));
  assert.equal(model.selected.has('onefile-only'), false);
  assert.equal(model.selected.has('needs-onefile-only'), false);
  assert.equal(model.selected.has('standalone'), true);
  assert.deepEqual(validateModel(model, catalog), []);
});
