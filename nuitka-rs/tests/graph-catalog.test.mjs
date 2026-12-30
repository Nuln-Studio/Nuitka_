import test from 'node:test';
import assert from 'node:assert/strict';
import { parseHelp, buildCatalog, isOptionSearchMatch } from '../src/ui/web/js/graph-catalog.js';

const pad = ' '.repeat(24);

test('parseHelp handles metavars, wrapped descriptions and blank lines inside a description', () => {
  const help = [
    'Usage: python -m nuitka [options] main.py',
    '',
    'Options:',
    '  --onefile             build a single file',
    '  --python-flag=FLAG    Python flags to use. This description wraps',
    `${pad}onto a second line.`,
    '',
    `${pad}And continues after a blank line.`,
    '  --include-package=PACKAGE',
    `${pad}include the whole package; can be given multiple times`,
    '',
    '  Windows specific controls:',
    '  --windows-console-mode={force,disable}',
    `${pad}choose the console mode`,
  ].join('\n');

  const entries = parseHelp(help);
  assert.deepEqual(
    entries.map((entry) => [entry.flag, entry.metavar]),
    [
      ['--onefile', ''],
      ['--python-flag', 'FLAG'],
      ['--include-package', 'PACKAGE'],
      ['--windows-console-mode', '{force,disable}'],
    ],
  );
  const flag = entries.find((entry) => entry.flag === '--python-flag');
  assert.equal(
    flag.desc,
    'Python flags to use. This description wraps onto a second line. And continues after a blank line.',
  );
  assert.equal(
    entries.find((entry) => entry.flag === '--windows-console-mode').category,
    'Windows specific controls',
  );
});

test('buildCatalog marks unsupported built-ins unavailable and turns help-only flags into extra blocks', () => {
  const source = {
    options: [
      { id: 'onefile', flag: '--onefile', bindKind: 'mode', valueKind: 'none', fixedValue: 'onefile', group: 'mode', always: true },
      { id: 'console-force', flag: '--windows-console-mode=force', helpFlag: '--windows-console-mode', bindKind: 'form', valueKind: 'none', fixedValue: 'force', field: 'console', group: 'console' },
      { id: 'old-option', flag: '--old-option', bindKind: 'extra', valueKind: 'switch' },
    ],
  };
  const help = [
    'Options:',
    '  --onefile             build a single file',
    '  --windows-console-mode={force,disable}',
    `${pad}choose the console mode`,
    '  --include-package=PACKAGE',
    `${pad}include the whole package; can be given multiple times`,
    '  --new-switch          a brand new switch',
  ].join('\n');

  const catalog = buildCatalog(source, help);
  const byId = catalog.byId;
  assert.equal(byId.get('onefile').available, true);
  assert.equal(byId.get('console-force').available, true);
  assert.equal(byId.get('old-option').available, false);

  const extra = catalog.options.filter((option) => option.source === 'help');
  assert.deepEqual(
    extra.map((option) => [option.flag, option.valueKind, option.bindKind]).sort(),
    [
      ['--include-package', 'list', 'extra'],
      ['--new-switch', 'switch', 'extra'],
    ],
  );
  assert.equal(catalog.byFlag.get('--windows-console-mode').length, 1);
  assert.equal(catalog.byFlag.get('--include-package').length, 1);
});

test('buildCatalog keeps every built-in selectable when help output is empty', () => {
  const source = {
    options: [
      { id: 'onefile', flag: '--onefile', bindKind: 'mode', valueKind: 'none', fixedValue: 'onefile', group: 'mode' },
      { id: 'plain-switch', flag: '--plain-switch', bindKind: 'extra', valueKind: 'switch' },
    ],
  };
  const catalog = buildCatalog(source, '');
  assert.equal(catalog.helpAvailable, false);
  assert.ok(catalog.options.every((option) => option.available === true));
  assert.equal(isOptionSearchMatch(catalog.byId.get('plain-switch'), 'plain'), true);
  assert.equal(isOptionSearchMatch(catalog.byId.get('plain-switch'), '不存在'), false);
});
