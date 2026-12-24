import test from 'node:test';
import assert from 'node:assert/strict';

// core.js 在模块加载时会读取 window.__TAURI__；纯函数测试不需要真实 Tauri。
globalThis.window = { __TAURI__: null };
const { normalizeCopySyntax, copySyntaxName } = await import('../src/ui/web/js/copy-syntax.js');

test('copy syntax accepts plus and falls back to native for old or invalid settings', () => {
  assert.equal(normalizeCopySyntax('plus'), 'plus');
  assert.equal(normalizeCopySyntax('native'), 'native');
  assert.equal(normalizeCopySyntax(undefined), 'native');
  assert.equal(normalizeCopySyntax('Nuitka++'), 'native');
});

test('copy syntax labels distinguish native Nuitka from Nuitka++', () => {
  assert.equal(copySyntaxName('native'), 'Nuitka 原生');
  assert.equal(copySyntaxName('plus'), 'Nuitka++');
  assert.equal(copySyntaxName(''), 'Nuitka 原生');
});
