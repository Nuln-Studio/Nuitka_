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
  if (origin !== 'graph') {
    const api = standardApi();
    if (api && typeof api.endGraphSettings === 'function') api.endGraphSettings();
    return;
  }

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
  const apiAfter = standardApi();
  if (apiAfter && typeof apiAfter.endGraphSettings === 'function') apiAfter.endGraphSettings();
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
  // 图形模式下这次保存已经由 graph.setExtra 交过完整积木快照了。
  // 标准控制器只是同步内存里的 extra 和设置面板输入框，不能再用“标准表单保存”
  // 把工程里的图形专有积木（空路径、空附加参数等）清空，否则此时关闭窗口会丢块。
  if (api && typeof api.setExtra === 'function') {
    api.setExtra(text, origin === 'graph' ? { preserveGraph: true } : undefined);
  }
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

/* ---------------- 关于：检查更新 ---------------- */

// 版本分类：已发布/未发布的 Release、已发布 Beta，以及源码里的 Beta 调试版（自编译）。
const UPDATE_CATEGORIES = {
  'release-published': {
    label: 'Release 已发布',
    hint: '已有正式版本号，且已经发布过 Release',
    tag: '已发布',
    tone: 'published',
  },
  'release-unpublished': {
    label: 'Release 未发布',
    hint: '已有正式版本号，但还没有发布 Release',
    tag: '未发布',
    tone: 'unpublished',
  },
  beta: {
    label: 'Beta 版',
    hint: '已经发布到 Releases 的 Beta 版本',
    tag: '已发布',
    tone: 'published',
  },
  'beta-debug': {
    label: 'Beta 调试版（自编译）',
    hint: '源码里的 Beta 版本，没有发布 Release，需要自行编译',
    tag: '自编译',
    tone: 'debug',
  },
};

function releaseCategory(release) {
  const raw = String(release.category || '');
  if (UPDATE_CATEGORIES[raw]) return raw;
  // 旧清单没有 category 时按版本号和 Release 信息推断。
  const isBeta = String(release.channel || '').toLowerCase() === 'beta'
    || /-beta$/i.test(String(release.version || ''));
  const info = release.release || {};
  const published = !!(info.url || info.tag);
  if (isBeta) return published ? 'beta' : 'beta-debug';
  return published ? 'release-published' : 'release-unpublished';
}

function badge(text, kind) {
  const element = document.createElement('span');
  element.className = 'update-badge ' + kind;
  element.textContent = text;
  return element;
}

function renderUpdate(result) {
  const panel = $('updatePanel');
  if (!panel) return;
  panel.classList.remove('hidden');
  if ($('updateFail')) $('updateFail').classList.add('hidden');

  const current = String(result.current_version || '');
  const latest = String(result.latest_version || '');
  const recommended = String(result.recommended_version || latest);
  const releases = Array.isArray(result.releases) ? result.releases : [];
  const currentRelease = releases.find((item) => String(item.version) === current);
  const currentMeta = currentRelease
    ? UPDATE_CATEGORIES[releaseCategory(currentRelease)]
    : null;

  const target = String(result.target_version || latest || recommended);
  const kindLabel = String(result.current_kind_label || '').trim();
  const currentText = current
    ? (kindLabel ? kindLabel + ' v' + current : 'v' + current)
    : '';
  let status = '';
  if (result.update_available) {
    status = currentText
      ? '发现新版本：当前' + currentText + '，可更新到 v' + target + '。'
      : '发现新版本：可更新到 v' + target + '。';
  } else if (currentText && current === target) {
    status = '当前' + currentText + ' 已是该通道最新版本'
      + (currentMeta ? ' · ' + currentMeta.label : '') + '。';
  } else if (currentText && target) {
    status = '当前' + currentText + ' 比该通道最新版本 v' + target + ' 还新，可能用的是开发版。';
  } else {
    status = '当前版本 v' + current + ' 已是该通道最新版本。';
  }
  if ($('updateStatus')) $('updateStatus').textContent = status;
  const source = $('updateSource');
  if (source) {
    source.textContent = '来源：' + (result.source_label || '未知');
    source.classList.remove('hidden');
  }

  const notice = $('updateNotice');
  if (notice) {
    notice.textContent = result.notice || '';
    notice.classList.toggle('hidden', !result.notice);
  }

  const recommend = $('updateRecommend');
  if (recommend) {
    const text = String(result.recommendation || '');
    if (text) {
      if ($('updateRecommendText')) $('updateRecommendText').textContent = text;
      recommend.classList.remove('hidden');
    } else {
      recommend.classList.add('hidden');
    }
  }

  const list = $('updateList');
  if (!list) return;
  list.replaceChildren();

  if (!releases.length) {
    const empty = document.createElement('p');
    empty.className = 'update-empty';
    empty.textContent = '版本清单里没有任何版本。';
    list.appendChild(empty);
    return;
  }

  // 后端已按版本号从新到旧排好；分组顺序由下方决定：已发布推荐版本所在组第一，最新自编译版本所在组第二。
  const groups = [];
  const groupMap = new Map();
  releases.forEach((release) => {
    const category = releaseCategory(release);
    let group = groupMap.get(category);
    if (!group) {
      group = { category, releases: [] };
      groupMap.set(category, group);
      groups.push(group);
    }
    group.releases.push(release);
  });

  // 排序：推荐（已发布）版本所在分组排第一，最新自编译版本所在分组紧随其后，其余保持原有顺序。
  const orderedGroups = [];
  [recommended, latest].forEach((version) => {
    const group = groups.find((item) =>
      item.releases.some((release) => String(release.version) === version));
    if (group && !orderedGroups.includes(group)) orderedGroups.push(group);
  });
  groups.forEach((group) => {
    if (!orderedGroups.includes(group)) orderedGroups.push(group);
  });

  orderedGroups.forEach((group) => {
    const meta = UPDATE_CATEGORIES[group.category] || UPDATE_CATEGORIES['release-unpublished'];
    const section = document.createElement('section');
    section.className = 'update-group';
    section.dataset.category = group.category;

    const groupHead = document.createElement('header');
    groupHead.className = 'update-group-head';
    const groupTitle = document.createElement('h4');
    groupTitle.className = 'update-group-title';
    groupTitle.textContent = meta.label;
    const groupCount = document.createElement('span');
    groupCount.className = 'update-group-count';
    groupCount.textContent = String(group.releases.length);
    groupTitle.appendChild(groupCount);
    groupHead.appendChild(groupTitle);
    section.appendChild(groupHead);

    const groupHint = document.createElement('p');
    groupHint.className = 'update-group-hint';
    groupHint.textContent = meta.hint;
    section.appendChild(groupHint);

    const items = document.createElement('div');
    items.className = 'update-group-items';

    group.releases.forEach((release) => {
      const version = String(release.version || '未知');
      // 高亮和放大只给推荐（已发布）版本，最新自编译版保持普通卡片。
      const isFeatured = version === recommended;
      const isLatestSource = version === latest;
      const item = document.createElement('article');
      item.className = 'update-item' + (isFeatured ? ' is-featured' : '');

      const head = document.createElement('header');
      head.className = 'update-item-head';

      const name = document.createElement('strong');
      name.className = 'update-version';
      name.textContent = 'v' + version;
      head.appendChild(name);

      if (isFeatured) head.appendChild(badge('最新发布', 'latest'));
      if (version === recommended) head.appendChild(badge('推荐', 'recommended'));
      if (version === current) head.appendChild(badge('当前版本', 'current'));
      if (isLatestSource && !isFeatured) head.appendChild(badge('最新源码', 'source'));
      head.appendChild(badge(meta.tag, meta.tone));

      if (release.date) {
        const date = document.createElement('time');
        date.className = 'update-date';
        date.dateTime = String(release.date);
        date.textContent = String(release.date);
        head.appendChild(date);
      }
      item.appendChild(head);

      if (release.title) {
        const title = document.createElement('p');
        title.className = 'update-title';
        title.textContent = String(release.title);
        item.appendChild(title);
      }
      if (release.summary) {
        const summary = document.createElement('p');
        summary.className = 'update-summary';
        summary.textContent = String(release.summary);
        item.appendChild(summary);
      }

      const info = release.release || {};
      if (info.tag || info.publishedAt) {
        const metaLine = document.createElement('p');
        metaLine.className = 'update-release-meta';
        const bits = [];
        if (info.tag) bits.push('Release ' + info.tag);
        if (info.publishedAt) bits.push(info.publishedAt + ' 发布');
        metaLine.textContent = bits.join(' · ');
        item.appendChild(metaLine);
      }
      if (info.asset) {
        const asset = document.createElement('p');
        asset.className = 'update-asset';
        asset.textContent = '安装包：' + info.asset;
        item.appendChild(asset);
      }

      if (Array.isArray(release.notes) && release.notes.length) {
        const notes = document.createElement('ul');
        notes.className = 'update-notes';
        release.notes.forEach((note) => {
          const li = document.createElement('li');
          li.textContent = String(note);
          notes.appendChild(li);
        });
        item.appendChild(notes);
      }

      const download = release.download || {};
      const links = [];
      if (info.url) links.push(['GitHub 发布页', info.url]);
      else if (download.github) links.push(['GitHub Releases', download.github]);
      if (info.gitee) links.push(['Gitee 发布页', info.gitee]);
      else if (download.gitee) links.push(['Gitee 仓库', download.gitee]);
      if (links.length) {
        const row = document.createElement('div');
        row.className = 'update-links';
        links.forEach(([label, url]) => {
          const button = document.createElement('button');
          button.type = 'button';
          button.className = 'link';
          button.dataset.url = String(url);
          button.textContent = label + ' ↗';
          row.appendChild(button);
        });
        item.appendChild(row);
      }

      items.appendChild(item);
    });

    section.appendChild(items);
    list.appendChild(section);
  });
}

async function checkForUpdates() {
  const button = $('checkUpdate');
  const hint = $('checkUpdateHint');
  const label = $('checkUpdateLabel');
  const panel = $('updatePanel');
  if (!button) return;
  if (!bridge) {
    if (panel) panel.classList.remove('hidden');
    if ($('updateStatus')) $('updateStatus').textContent = '当前环境无法读取版本清单。';
    return;
  }

  button.disabled = true;
  button.classList.add('is-loading');
  if (label) label.textContent = '读取中…';
  if (hint) hint.textContent = '正在从 Gitee / GitHub 读取版本清单…';
  if (panel) panel.classList.remove('hidden');
  if ($('updateStatus')) $('updateStatus').textContent = '正在读取版本清单…';
  if ($('updateFail')) $('updateFail').classList.add('hidden');

  try {
    const result = await bridge.invoke('check_updates');
    renderUpdate(result);
    if (hint) {
      hint.textContent = result.update_available
        ? '发现新版本，推荐升级'
        : '已读取到最新版本清单';
    }
  } catch (error) {
    if (panel) panel.classList.remove('hidden');
    if ($('updateStatus')) $('updateStatus').textContent = '读取版本清单失败，请检查网络后重试。';
    if ($('updateSource')) {
      $('updateSource').textContent = '';
      $('updateSource').classList.add('hidden');
    }
    if ($('updateNotice')) $('updateNotice').classList.add('hidden');
    if ($('updateRecommend')) $('updateRecommend').classList.add('hidden');
    if ($('updateList')) $('updateList').replaceChildren();
    if ($('updateFailText')) {
      $('updateFailText').textContent = String(error && error.message ? error.message : error);
    }
    if ($('updateFail')) $('updateFail').classList.remove('hidden');
    if (hint) hint.textContent = '读取失败，可稍后再试';
  } finally {
    button.disabled = false;
    button.classList.remove('is-loading');
    if (label) label.textContent = '检查更新';
  }
}

async function openUpdateLink(url) {
  if (!bridge || !url) return;
  try {
    await bridge.invoke('open_url', { url });
  } catch (error) {
    if ($('updateStatus')) $('updateStatus').textContent = '打开下载链接失败：' + String(error);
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

  if ($('checkUpdate')) $('checkUpdate').addEventListener('click', checkForUpdates);
  if ($('updateList')) {
    $('updateList').addEventListener('click', (event) => {
      const button = event.target.closest('button[data-url]');
      if (!button) return;
      openUpdateLink(button.dataset.url);
    });
  }
  if ($('updateOpenGithub')) {
    $('updateOpenGithub').addEventListener('click', () => {
      openUpdateLink('https://github.com/Nuln-Studio/Nuitka_/releases');
    });
  }
  if ($('updateOpenGitee')) {
    $('updateOpenGitee').addEventListener('click', () => {
      openUpdateLink('https://gitee.com/nuln-studio/Nuitka_');
    });
  }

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
