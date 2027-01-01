// 启动自动检查更新：先显示转圈窗口，结果出来后决定提示更新还是倒计时进入。
import { bridge, $, showLayer } from './core.js';
import {
  STARTUP_UPDATE_AUTO_ENTER_SECONDS,
  startupUpdateCountdownMessage,
  startupUpdateErrorCountdownMessage,
  startupUpdateOutcome,
} from './startup-update-model.js';

const RELEASES_URL = 'https://github.com/Nuln-Studio/Nuitka_/releases';
const ENTER_LABEL = '直接进入';

let countdownTimer = 0;
let closed = false;

function layer() {
  return $('startupUpdateLayer');
}

function detailNode() {
  return $('startupUpdateDetail');
}

function enterNode() {
  return $('startupUpdateEnter');
}

function releasesNode() {
  return $('startupUpdateReleases');
}

function clearCountdown() {
  if (countdownTimer) clearInterval(countdownTimer);
  countdownTimer = 0;
}

function setDetail(text) {
  const detail = detailNode();
  if (!detail) return;
  detail.textContent = text || '';
  detail.classList.toggle('hidden', !text);
}

function setEnterStyle(primary) {
  const enter = enterNode();
  if (enter) enter.className = 'btn ' + (primary ? 'primary' : 'secondary');
}

function stopAndEnter() {
  if (closed) return;
  closed = true;
  clearCountdown();
  showLayer(layer(), false);
  const api = window.__nuitkaStandard;
  if (api && typeof api.enterFromStartupUpdate === 'function') {
    // 标准模式控制器会等待环境检查结束；环境未就绪时只关闭提示，让向导继续准备。
    Promise.resolve(api.enterFromStartupUpdate()).catch(() => {});
  }
}

function showChecking() {
  const box = layer();
  if (!box) return;
  showLayer(box, true);
  box.dataset.state = 'checking';
  if ($('startupUpdateSpinner')) $('startupUpdateSpinner').classList.remove('hidden');
  if ($('startupUpdateTitle')) $('startupUpdateTitle').textContent = '正在检查更新';
  if ($('startupUpdateBody')) $('startupUpdateBody').textContent = '正在读取版本清单，请稍候…';
  setDetail('');
  if (releasesNode()) releasesNode().classList.add('hidden');
  setEnterStyle(false);
}

function renderOutcome(result, error) {
  if (closed) return;
  const outcome = startupUpdateOutcome(result, error);
  const box = layer();
  if (!box) return;
  box.dataset.state = outcome.kind;
  if ($('startupUpdateSpinner')) $('startupUpdateSpinner').classList.add('hidden');
  if ($('startupUpdateTitle')) $('startupUpdateTitle').textContent = outcome.title;
  if ($('startupUpdateBody')) $('startupUpdateBody').textContent = outcome.message;
  setDetail(outcome.detail);

  const releases = releasesNode();
  if (releases) {
    releases.classList.toggle('hidden', !outcome.releases);
    releases.className = 'btn ' + (outcome.releases ? 'primary' : 'secondary');
  }
  const enter = enterNode();
  if (enter) {
    enter.textContent = ENTER_LABEL;
    enter.className = 'btn ' + (outcome.releases ? 'secondary' : 'primary');
  }

  clearCountdown();
  if (!outcome.autoEnter) return;
  let remaining = STARTUP_UPDATE_AUTO_ENTER_SECONDS;
  const paint = () => {
    if ($('startupUpdateBody')) {
      $('startupUpdateBody').textContent = outcome.kind === 'error'
        ? startupUpdateErrorCountdownMessage(remaining)
        : startupUpdateCountdownMessage(remaining);
    }
  };
  paint();
  countdownTimer = window.setInterval(() => {
    if (closed) {
      clearCountdown();
      return;
    }
    remaining -= 1;
    if (remaining <= 0) {
      clearCountdown();
      stopAndEnter();
      return;
    }
    paint();
  }, 1000);
}

async function openReleases() {
  try {
    await bridge.invoke('open_url', { url: RELEASES_URL });
  } catch (error) {
    setDetail('打不开 GitHub Releases：' + String(error && error.message ? error.message : error));
  }
}

function bind() {
  const enter = enterNode();
  if (enter) enter.addEventListener('click', stopAndEnter);
  const releases = releasesNode();
  if (releases) releases.addEventListener('click', openReleases);
}

async function start() {
  const box = layer();
  if (!bridge || !box) return;
  let settings = {};
  try {
    const config = await bridge.invoke('read_config');
    settings = (config && config.settings) || {};
  } catch (error) {
    // 读不到设置时沿用默认值 true，不让更新检查本身变成启动障碍。
  }
  if (settings.auto_check_update === false) return;

  closed = false;
  bind();
  showChecking();
  try {
    const result = await bridge.invoke('check_updates');
    renderOutcome(result, null);
  } catch (error) {
    renderOutcome(null, error);
  }
}

void start();
