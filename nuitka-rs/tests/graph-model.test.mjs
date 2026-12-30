import test from 'node:test';
import assert from 'node:assert/strict';
import {
  captureGraphModel, composeForm, createModel, restoreModelGraph, restoreModelOrder,
  applyFormToModel, applyExtraText, applyFormChanges, activateOption, removeOption,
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
  applyFormToModel(model, { mode: 'onefile', icon: '', progress: false, extra: '--quiet' }, catalog);
  // 图形模式里新建了一个还没填路径的图标积木；标准表单表达不了这个空值。
  model.selected.set('icon', '');
  model.order = ['icon', 'onefile', 'raw:--quiet'];

  assert.deepEqual(
    applyFormChanges(model, { mode: 'onefile', icon: '', progress: true, extra: '--quiet' }, catalog),
    ['progress'],
  );
  assert.equal(model.selected.get('icon'), '');
  assert.equal(model.selected.get('progress'), true);
  assert.deepEqual(model.order.slice(0, 3), ['icon', 'onefile', 'raw:--quiet']);

  applyFormChanges(model, { mode: 'onefile', icon: 'app.ico', progress: true, extra: '' }, catalog);
  assert.equal(model.selected.get('icon'), 'app.ico');
  assert.equal(model.selected.has('raw:--quiet'), false);
  assert.equal(model.selected.has('progress'), true);
  assert.equal(model.selected.has('icon'), true);
});

function dependencyCatalog() {
  const options = [
    { id: 'onefile', flag: '--onefile', bindKind: 'mode', valueKind: 'none', fixedValue: 'onefile', group: 'mode', always: true, available: true, conflicts: ['standalone'] },
    { id: 'standalone', flag: '--standalone', bindKind: 'mode', valueKind: 'none', fixedValue: 'standalone', group: 'mode', available: true, conflicts: ['onefile'] },
    { id: 'console-force', flag: '--windows-console-mode=force', bindKind: 'form', valueKind: 'none', fixedValue: 'force', field: 'console', group: 'console', available: true, conflicts: ['console-disable'] },
    { id: 'console-disable', flag: '--windows-console-mode=disable', bindKind: 'form', valueKind: 'none', fixedValue: 'disable', field: 'console', group: 'console', available: true, conflicts: ['console-force'] },
    { id: 'needs-force', flag: '--needs-force', bindKind: 'extra', valueKind: 'switch', available: true, requires: ['console-force'] },
    { id: 'needs-chain', flag: '--needs-chain', bindKind: 'extra', valueKind: 'switch', available: true, requires: ['needs-force'] },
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
