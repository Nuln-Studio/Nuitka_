import test from 'node:test';
import assert from 'node:assert/strict';
import {
  captureGraphModel, composeForm, createModel, restoreModelGraph, restoreModelOrder,
  applyFormToModel,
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
