import test from 'node:test';
import assert from 'node:assert/strict';
import {
  STARTUP_UPDATE_AUTO_ENTER_SECONDS,
  startupUpdateCountdownMessage,
  startupUpdateErrorCountdownMessage,
  startupUpdateOutcome,
} from '../src/ui/web/js/startup-update-model.js';

test('startup update prompt for a new version points at GitHub Releases without auto entering', () => {
  const outcome = startupUpdateOutcome({
    current_version: '0.5.1-19-beta',
    latest_version: '0.6.0',
    update_available: true,
  }, null);
  assert.equal(STARTUP_UPDATE_AUTO_ENTER_SECONDS, 5);
  assert.equal(outcome.kind, 'update');
  assert.equal(outcome.title, '发现新版本');
  assert.equal(outcome.autoEnter, false);
  assert.equal(outcome.releases, true);
  assert.match(outcome.message, /0\.6\.0/);
  assert.match(outcome.message, /GitHub Releases/);
  assert.match(outcome.detail, /当前版本 v0\.5\.1-19-beta/);
});

test('startup update prompt counts down only when there is nothing to install', () => {
  const outcome = startupUpdateOutcome({
    current_version: '0.5.1-19-beta',
    latest_version: '0.5.1-19-beta',
    update_available: false,
  }, null);
  assert.equal(outcome.kind, 'none');
  assert.equal(outcome.title, '未发现新版本');
  assert.equal(outcome.autoEnter, true);
  assert.equal(outcome.releases, false);
  assert.equal(outcome.message, '未发现新版本，将于 5 秒后自动进入主界面。');
});

test('a local build newer than the manifest still counts as no update available', () => {
  const outcome = startupUpdateOutcome({
    current_version: '0.6.1',
    latest_version: '0.6.0',
    update_available: false,
  }, null);
  assert.equal(outcome.kind, 'none');
  assert.match(outcome.detail, /开发版/);
  assert.equal(outcome.autoEnter, true);
});

test('a failed startup update check shows the reason and still falls through after five seconds', () => {
  const outcome = startupUpdateOutcome(null, new Error('两个来源都读取失败'));
  assert.equal(outcome.kind, 'error');
  assert.equal(outcome.title, '检查更新失败');
  assert.equal(outcome.autoEnter, true);
  assert.equal(outcome.releases, false);
  assert.equal(outcome.detail, '两个来源都读取失败');
  assert.match(outcome.message, /5 秒后自动进入主界面/);
});

test('startup countdown messages cover both no-update and failure states', () => {
  assert.equal(startupUpdateCountdownMessage(5), '未发现新版本，将于 5 秒后自动进入主界面。');
  assert.equal(startupUpdateCountdownMessage(0), '未发现新版本，将于 0 秒后自动进入主界面。');
  assert.equal(startupUpdateErrorCountdownMessage(3), '检查更新失败，将于 3 秒后自动进入主界面。');
});
