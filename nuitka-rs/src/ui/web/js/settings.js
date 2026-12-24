// 共享设置面板的壳：标准模式和图形模式都从这里进。
//
// 设计要点：面板只有一份 DOM（views/settings.html），字段的读写仍然交给
// js/standard.js —— 那里本来就有从 settings.json / 工程恢复槽读写的完整逻辑。
// 这里只做「打开、切页、把当前模式的值灌进去、关掉后把改动送回去」。
import { bridge, $, qsa, showLayer } from './core.js';
import { initForbidden, refreshForbiddenState, forbiddenEnabled } from './forbidden.js';

const TABS = ['general', 'env', 'behavior', 'files', 'lab', 'about'];

let origin = 'standard';
let opened = false;

function standardApi() {
  return window.__nuitkaStandard || null;
}

function graphApi() {
  return window.NuitkaGraph || null;
}

/* ---------------- 打开 / 关闭 ---------------- */

/**
 * @param {string} tab     打开时落在哪一页
 * @param {string} from    'standard' 或 'graph'，决定关掉后把改动送回谁
 * @param {object} [form]  图形模式传进来的当前参数快照
 */
export async function open(tab = 'general', from = 'standard', form = null) {
  origin = from === 'graph' ? 'graph' : 'standard';
  const api = standardApi();
  if (api && typeof api.prepareForSettings === 'function') {
    await api.prepareForSettings(form);
  } else if (form && api && typeof api.applyForm === 'function') {
    api.applyForm(form);
  }

  setTab(tab);
  paintModeRow();
  fillRawExtra(form);
  showLayer($('settingsLayer'), true);
  opened = true;
  loadEnvironment();
  refreshForbiddenState();
  if ($('settingsClose')) $('settingsClose').focus();
}

export function close() {
  if (!opened) {
    showLayer($('settingsLayer'), false);
    return;
  }
  opened = false;
  showLayer($('settingsLayer'), false);
  if (origin !== 'graph') return;

  // 图形模式的参数在 panel 里被改过：把标准模式那份状态搬回积木模型。
  const api = standardApi();
  const graph = graphApi();
  if (api && graph) {
    if (typeof graph.applyFormSnapshot === 'function') {
      graph.applyFormSnapshot(api.snapshot().form);
    }
    if (typeof graph.refreshPrefs === 'function') {
      graph.refreshPrefs();
    }
  }
}

export function isOpen() {
  return opened;
}

/* ---------------- 分页 ---------------- */

function setTab(tab) {
  const wanted = TABS.includes(tab) ? tab : 'general';
  qsa('#settingsTabs button').forEach((button) => {
    button.classList.toggle('on', button.dataset.tab === wanted);
  });
  qsa('#settingsLayer .graph-center-pane').forEach((pane) => {
    pane.classList.toggle('hidden', pane.dataset.pane !== wanted);
  });
  if (wanted === 'env') loadEnvironment();
}

/* ---------------- 常规 ---------------- */

function paintModeRow() {
  const now = $('settingsModeNow');
  const toGraph = $('openGraphMode');
  const toStandard = $('settingsToStandard');
  const graph = origin === 'graph';
  if (now) now.textContent = graph ? '当前：图形编程模式' : '当前：标准模式';
  if (toGraph) toGraph.classList.toggle('hidden', graph);
  if (toStandard) toStandard.classList.toggle('hidden', !graph);
}

function fillRawExtra(form) {
  const box = $('settingsRawExtra');
  if (!box) return;
  const extra = form && typeof form.extra === 'string'
    ? form.extra
    : (standardApi() && standardApi().getState ? standardApi().getState().extra || '' : '');
  if (document.activeElement !== box) box.value = extra || '';
  if ($('settingsRawState')) $('settingsRawState').textContent = '';
}

function saveRawExtra() {
  const box = $('settingsRawExtra');
  if (!box) return;
  const text = box.value.trim();
  if (origin === 'graph') {
    const graph = graphApi();
    if (graph && typeof graph.setExtra === 'function') graph.setExtra(text);
  }
  const api = standardApi();
  if (api && typeof api.setExtra === 'function') api.setExtra(text);
  if ($('settingsRawState')) {
    $('settingsRawState').textContent = origin === 'graph'
      ? '已写入积木参数'
      : '已写入项目配置';
  }
}

/* ---------------- 编译环境 ---------------- */

async function loadEnvironment() {
  const line = $('settingsEnvLine');
  if (!line || !bridge) return;
  line.textContent = '正在读取…';
  try {
    const status = await bridge.invoke('env_status');
    const bits = [
      'Python  ' + (status.python || '未找到'),
      'Nuitka  ' + (status.nuitka || '未找到'),
      '编译器  ' + (status.compiler || '未找到'),
    ];
    if (status.level) bits.push('状态  ' + status.level);
    if (status.hint) bits.push('提示  ' + status.hint);
    line.textContent = bits.join('\n');
  } catch (error) {
    line.textContent = '读不到环境状态，详细信息见 nuitka-rs.log';
  }
}

async function toggleEnvironmentReport() {
  const box = $('settingsEnvReport');
  if (!box || !bridge) return;
  if (!box.classList.contains('hidden')) {
    box.classList.add('hidden');
    return;
  }
  box.classList.remove('hidden');
  box.textContent = '正在扫描…';
  try {
    const data = await bridge.invoke('scan');
    box.textContent = [
      'Python   ' + (data.python || '—'),
      'Nuitka   ' + (data.nuitka || '—'),
      '编译器   ' + (data.compilers || '—'),
      '依赖组件 ' + (data.components || '—'),
      '编译缓存 ' + (data.cache || '—'),
      '编译自检 ' + (data.selfcheck || '—'),
      '推荐     ' + (data.recommendation || '—'),
    ].join('\n\n');
  } catch (error) {
    box.textContent = '扫描失败，详细信息见 nuitka-rs.log';
  }
}

async function exportDiagnostics() {
  if (!bridge) return;
  const state = $('settingsFootState');
  try {
    const path = await bridge.invoke('export_diagnostics');
    if (state) state.textContent = '诊断快照已保存：' + path;
  } catch (error) {
    if (state) state.textContent = '导出诊断失败，详细信息见 nuitka-rs.log';
  }
}

/* ---------------- 事件 ---------------- */

function bind() {
  const tabs = $('settingsTabs');
  if (tabs) {
    tabs.addEventListener('click', (event) => {
      const button = event.target.closest('button[data-tab]');
      if (!button) return;
      setTab(button.dataset.tab);
    });
  }

  if ($('settingsClose')) $('settingsClose').addEventListener('click', close);
  if ($('settingsLayer')) {
    $('settingsLayer').addEventListener('click', (event) => {
      if (event.target === $('settingsLayer')) close();
    });
  }

  // 切模式之前先把面板收起来，免得模态挡在新界面上
  if ($('openGraphMode')) {
    $('openGraphMode').addEventListener('click', () => close(), true);
  }
  if ($('settingsToStandard')) {
    $('settingsToStandard').addEventListener('click', () => {
      close();
      const graph = graphApi();
      if (graph && typeof graph.switchToStandard === 'function') graph.switchToStandard();
    });
  }

  if ($('settingsRawSave')) $('settingsRawSave').addEventListener('click', saveRawExtra);

  if ($('settingsEnvRescan')) {
    $('settingsEnvRescan').addEventListener('click', async () => {
      await loadEnvironment();
      const api = standardApi();
      if (api && typeof api.refreshEnv === 'function') api.refreshEnv();
    });
  }
  if ($('settingsEnvDetail')) $('settingsEnvDetail').addEventListener('click', toggleEnvironmentReport);
  if ($('settingsEnvDiag')) $('settingsEnvDiag').addEventListener('click', exportDiagnostics);

  document.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape' || !opened) return;
    if ($('forbiddenLayer') && !$('forbiddenLayer').classList.contains('hidden')) return;
    event.preventDefault();
    close();
  });
}

bind();
initForbidden();

window.NuitkaSettings = {
  open,
  close,
  isOpen,
  forbiddenEnabled,
};
