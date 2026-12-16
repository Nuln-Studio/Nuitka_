// 图形编程模式：积木库、搭建区、命令预览、工作台和参数文档。
// 数据互转全在 graph-model.js；这里只负责 DOM 与 Tauri 调用。
import {
  bridge, events, $, qsa, escapeHtml, baseName, copyText, showLayer, debounce,
} from './core.js';
import {
  loadCatalogSource, buildCatalog, countUnavailable, isOptionSearchMatch,
} from './graph-catalog.js';
import {
  DEFAULT_FORM, createModel, applyFormToModel, applyExtraText, composeForm,
  buildRequest, blockedInfo, activateOption, removeOption, clearOptional, selectedIds,
  setOptionSelected, validateModel, findConflictsForSelection,
} from './graph-model.js';

const CATEGORY_CLASS = {
  '模式与输出': 'cat-output',
  '单文件选项': 'cat-output',
  '模块与包': 'cat-input',
  '数据文件': 'cat-data',
  'Windows 资源': 'cat-windows',
  '版本信息': 'cat-data',
  '插件': 'cat-compiler',
  '插件选项': 'cat-compiler',
  '编译与性能': 'cat-compiler',
  '缓存': 'cat-opt',
  'PGO': 'cat-opt',
  '警告与日志': 'cat-debug',
  '日志与报告': 'cat-debug',
  '运行后行为': 'cat-debug',
  '部署': 'cat-opt',
  '运行时': 'cat-opt',
  '调试与开发': 'cat-debug',
  'Python 运行': 'cat-opt',
  '系统': 'cat-extra',
  '交叉编译': 'cat-extra',
  '其他': 'cat-extra',
};

const FEEDBACK_MAIL_KEY = 'nuitka.feedback.email';
const FEEDBACK_MAIL = 'nuln_studio0707@163.com';

const state = {
  model: createModel(DEFAULT_FORM),
  catalog: null,
  catalogSource: null,
  catalogPython: null,
  catalogLoading: false,
  catalogError: '',
  helpError: '',
  env: {
    ready: false, verified: false, level: '', python: '', pythonPath: '',
    nuitka: '', compiler: '', compilerKind: '', hint: '',
  },
  prefs: {
    autoSave: true, presetsEnabled: true, blockLabelMode: 'both',
    pythonSetting: '', compilerSetting: '',
  },
  search: '',
  showUnsupported: false,
  introShown: false,
  booting: false,
  bootError: '',
  building: false,
  preflight: false,
  buildStartedAt: 0,
  buildTimer: null,
  command: '',
  commandRevision: -1,
  previewDirty: true,
  previewLoading: false,
  previewError: '',
  revision: 0,
  previewSequence: 0,
  issues: [],
  saveTimer: null,
  suppressPaletteClick: false,
  expandedCommand: false,
  centerTab: 'general',
  feedbackMeta: null,
  feedbackMetaLoaded: false,
  feedbackPreviewData: null,
  feedbackBusy: false,
  graphModalResolver: null,
};

/* ---------------- 小工具 ---------------- */

function categoryClass(category) {
  return CATEGORY_CLASS[category] || 'cat-extra';
}

function envLevelClass(level) {
  if (level === '优秀' || level === '可用') return 'ok';
  if (level === '待验证' || level === '待完善') return 'warn';
  return 'bad';
}

function versionLabel() {
  return String(state.env.nuitka || '').replace(/^Nuitka\s*/i, '').trim() || '未知版本';
}

function toast(message) {
  if (!message) return;
  const root = $('graphRoot');
  let box = $('graphToastBox');
  if (!box) {
    box = document.createElement('div');
    box.id = 'graphToastBox';
    box.className = 'graph-toast-box';
    root.appendChild(box);
  }
  const item = document.createElement('div');
  item.className = 'graph-toast';
  item.textContent = message;
  box.appendChild(item);
  setTimeout(() => {
    item.classList.add('is-out');
    setTimeout(() => item.remove(), 220);
  }, 2600);
}

function quoteToken(token) {
  return /\s/.test(token) ? '"' + token + '"' : token;
}

function rawExtraText() {
  return state.model.rawExtraTokens.map(quoteToken).join(' ');
}

function isEditable() {
  return !state.building;
}

/* ---------------- 图形模式的确认/提示框 ---------------- */

function finishGraphModal(value) {
  $('graphModalLayer').classList.add('hidden');
  const resolve = state.graphModalResolver;
  state.graphModalResolver = null;
  if (resolve) resolve(value);
}

function openGraphModal(title, body, actions) {
  return new Promise((resolve) => {
    if (state.graphModalResolver) finishGraphModal(null);
    state.graphModalResolver = resolve;
    $('graphModalTitle').textContent = title;
    $('graphModalBody').textContent = body;
    const box = $('graphModalActions');
    box.textContent = '';
    (actions || [{ label: '知道了', value: true, kind: 'primary' }]).forEach((action) => {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'btn ' + (action.kind === 'primary' ? 'primary' : action.kind === 'danger' ? 'danger' : 'secondary');
      button.textContent = action.label;
      button.addEventListener('click', () => finishGraphModal(action.value));
      box.appendChild(button);
    });
    $('graphModalLayer').classList.remove('hidden');
    const primary = box.querySelector('.btn.primary') || box.querySelector('button');
    if (primary) primary.focus();
  });
}

function graphAlert(title, body, actions) {
  return openGraphModal(title, body, actions || [{ label: '知道了', value: true, kind: 'primary' }]);
}

function graphConfirm(title, body, okLabel, cancelLabel) {
  return openGraphModal(title, body, [
    { label: cancelLabel || '取消', value: false },
    { label: okLabel || '继续', value: true, kind: 'primary' },
  ]);
}

/* ---------------- 目录加载 ---------------- */

async function loadEnvStatus() {
  try {
    const status = await bridge.invoke('env_status');
    state.env = {
      ready: status.ready === true,
      verified: status.verified === true,
      level: status.level || '',
      python: status.python || '',
      pythonPath: status.python_path || '',
      nuitka: status.nuitka || '',
      compiler: status.compiler || '',
      compilerKind: status.compiler_kind || '',
      hint: status.hint || '',
    };
  } catch (error) {
    state.env.ready = false;
    state.env.hint = '环境检测失败，详细信息见 nuitka-rs.log';
  }
  updateEnvUI();
  updateWorkbench();
  updateCenterEnvironment();
}

function setCatalogLoading(loading) {
  state.catalogLoading = loading;
  if (loading) {
    $('graphPaletteLoading').classList.remove('hidden');
    $('graphPalette').classList.add('hidden');
    $('graphPaletteEmpty').classList.add('hidden');
    $('graphPaletteFoot').classList.add('hidden');
  } else {
    $('graphPaletteLoading').classList.add('hidden');
  }
}

async function ensureCatalog(force) {
  const python = state.env.pythonPath || '';
  if (!force && state.catalog && state.catalogPython === python) return state.catalog;
  if (!bridge) throw new Error('未检测到应用环境，请从桌面程序启动。');
  setCatalogLoading(true);
  state.catalogError = '';
  try {
    if (!state.catalogSource) state.catalogSource = await loadCatalogSource();
    let help = '';
    state.helpError = '';
    try {
      help = await bridge.invoke('nuitka_help', { python });
    } catch (error) {
      state.helpError = String(error && error.message ? error.message : error);
    }
    state.catalog = buildCatalog(state.catalogSource, help);
    state.catalogPython = python;
    state.catalogError = '';
    return state.catalog;
  } catch (error) {
    state.catalogError = String(error && error.message ? error.message : error);
    throw error;
  } finally {
    setCatalogLoading(false);
    updateCatalogMeta();
    renderPalette();
  }
}

function updateCatalogMeta() {
  const catalog = state.catalog;
  if (!catalog) {
    $('graphCatalogVersion').textContent = state.catalogError
      ? '参数目录加载失败'
      : '正在读取 Nuitka 参数…';
    $('graphOptionVersion').textContent = '';
    return;
  }
  const meta = catalog.meta || {};
  const bits = ['Nuitka ' + versionLabel(), catalog.options.length + ' 个参数'];
  if (meta.catalog) bits.push('内置目录 ' + meta.catalog);
  if (!catalog.helpAvailable) bits.push('本机帮助未读取');
  $('graphCatalogVersion').textContent = bits.join(' · ');
  $('graphCatalogVersion').title = state.helpError || meta.note || '';
  $('graphOptionVersion').textContent = 'Nuitka ' + versionLabel();
}

/* ---------------- 标准表单与图形模型互转 ---------------- */

function prefsFromSettings(settings) {
  const s = settings || {};
  return {
    autoSave: s.auto_save_last !== false,
    presetsEnabled: s.presets !== false,
    blockLabelMode: ['native', 'chinese', 'both'].includes(s.block_label_mode)
      ? s.block_label_mode
      : 'both',
    pythonSetting: s.python || '',
    compilerSetting: s.compiler || '',
  };
}

function prefsFromSnapshot(snapshot) {
  return {
    autoSave: snapshot.autoSave !== false,
    presetsEnabled: snapshot.presetsEnabled !== false,
    blockLabelMode: ['native', 'chinese', 'both'].includes(snapshot.blockLabelMode)
      ? snapshot.blockLabelMode
      : 'both',
    pythonSetting: snapshot.pythonSetting || '',
    compilerSetting: snapshot.compilerSetting || '',
  };
}

async function readConfigSafe() {
  try {
    const config = await bridge.invoke('read_config');
    return {
      settings: config.settings || {},
      form: config.form || null,
    };
  } catch (error) {
    return { settings: {}, form: null };
  }
}

async function prepareGraph(snapshot) {
  state.bootError = '';
  state.command = '';
  state.previewDirty = true;
  state.previewError = '';
  state.previewLoading = false;
  state.commandRevision = -1;
  state.revision += 1;
  state.issues = [];
  state.buildPercent = 0;
  state.building = false;
  const badge = $('graphBuildBadge');
  if (badge) {
    delete badge.dataset.keep;
    badge.className = 'graph-build-badge';
    badge.textContent = 'IDLE';
  }
  if ($('gBuildProgress')) $('gBuildProgress').classList.add('hidden');
  if ($('gCancelBuild')) $('gCancelBuild').classList.add('hidden');

  await loadEnvStatus();

  const config = await readConfigSafe();
  state.prefs = snapshot ? prefsFromSnapshot(snapshot) : prefsFromSettings(config.settings);
  let form;
  if (snapshot && snapshot.form) {
    form = snapshot.form;
  } else if (state.prefs.autoSave && config.form) {
    form = config.form;
  } else {
    form = DEFAULT_FORM;
  }

  await ensureCatalog(false);
  state.model = createModel(form);
  applyFormToModel(state.model, form, state.catalog);
  state.issues = validateModel(state.model, state.catalog);

  if (state.prefs.autoSave && bridge) {
    bridge.invoke('write_form', { form: composeForm(state.model, state.catalog) }).catch(() => {});
  }
  updateCatalogMeta();
  renderAll();
}

async function activateGraph(fromStandard) {
  if (state.building) {
    toast('打包进行中，完成或取消后才能切换模式。');
    return;
  }
  if (!bridge) {
    graphAlert('未检测到应用环境', '请从桌面程序启动 Nuitka++。');
    return;
  }
  if (state.booting) return;
  state.booting = true;
  const snapshot = fromStandard && window.__nuitkaStandard && typeof window.__nuitkaStandard.snapshot === 'function'
    ? window.__nuitkaStandard.snapshot()
    : null;

  try {
    await bridge.invoke('enter_graph');
    document.body.classList.remove('wizard-mode');
    showLayer($('wizard'), false);
    showLayer($('modeChooser'), false);
    showLayer($('main'), false);
    closeCenter();
    closeDocs();
    $('graphRoot').classList.remove('hidden');
    if (!state.introShown) playIntro();
    // 先把加载状态亮出来，再开始可能较慢的 help 探测。
    await prepareGraph(snapshot);
    $('graphRoot').classList.remove('is-booting');
  } catch (error) {
    state.bootError = String(error && error.message ? error.message : error);
    setCatalogLoading(false);
    renderPalette();
    graphAlert('图形模式没有完全启动', state.bootError);
  } finally {
    state.booting = false;
  }
}

function enterFromChooser() {
  return activateGraph(false);
}

function enterFromStandard() {
  return activateGraph(true);
}

/* ---------------- 入场动画 ---------------- */

function playIntro() {
  state.introShown = true;
  const intro = $('graphIntro');
  if (!intro) return;
  intro.classList.remove('hidden', 'is-done', 'is-skipping');
  // 重启 CSS 动画
  intro.style.animation = 'none';
  void intro.offsetWidth;
  intro.style.animation = '';
  const finish = () => {
    intro.classList.add('is-done');
    intro.classList.add('hidden');
  };
  clearTimeout(state.introTimer);
  state.introTimer = setTimeout(finish, 1400);
  const skip = $('graphSkipIntro');
  skip.onclick = () => {
    clearTimeout(state.introTimer);
    intro.classList.add('is-skipping');
    setTimeout(() => {
      intro.classList.add('hidden');
    }, 180);
  };
}

/* ---------------- 渲染：环境 ---------------- */

function updateEnvUI() {
  const dot = $('graphEnvDot');
  if (dot) dot.className = 'env-dot ' + (state.env.ready ? envLevelClass(state.env.level) : 'bad');
  const bits = [state.env.python, state.env.nuitka, state.env.compiler].filter(Boolean);
  if (state.env.ready && !state.env.verified) bits.push('未跑编译自检');
  const text = bits.length ? bits.join(' · ') : '还没有检测到并准备好的编译环境';
  if ($('graphEnvText')) $('graphEnvText').textContent = text;
  if ($('graphEnvChip')) $('graphEnvChip').title = state.env.hint || text;
  updateCenterEnvironment();
  updateCatalogMeta();
}

function updateCenterEnvironment() {
  if (!$('gEnvSummary')) return;
  const bits = ['Python  ' + (state.env.python || '未找到'), 'Nuitka  ' + (state.env.nuitka || '未找到'), '编译器  ' + (state.env.compiler || '未找到')];
  if (state.env.hint) bits.push('提示  ' + state.env.hint);
  $('gEnvSummary').textContent = bits.join('\n');
  const active = document.activeElement;
  if (active !== $('gPythonInput')) $('gPythonInput').value = state.prefs.pythonSetting || '';
  if (active !== $('gCompilerInput')) $('gCompilerInput').value = state.prefs.compilerSetting || '';
}

/* ---------------- 渲染：积木库 ---------------- */

function blockTitleMarkup(option) {
  const flag = option.flag || option.helpFlag || '';
  const title = option.title || flag;
  const mode = state.prefs.blockLabelMode || 'both';
  if (mode === 'native') {
    return '<span class="gblock-native">' + escapeHtml(flag) + '</span>';
  }
  if (mode === 'chinese') {
    return '<span class="gblock-zh">' + escapeHtml(title) + '</span>';
  }
  if (title && title !== flag) {
    return '<span class="gblock-native">' + escapeHtml(flag) + '</span>'
      + '<span class="gblock-zh">' + escapeHtml(title) + '</span>';
  }
  return '<span class="gblock-native">' + escapeHtml(flag) + '</span>';
}

function tooltipFor(blocked) {
  if (blocked && blocked.reason) {
    return blocked.reason + (blocked.switchable ? '（点击切换）' : '') + ' · 右键我查看参数详情';
  }
  return '右键我查看参数详情';
}

function paletteBlockHtml(option) {
  const id = option.id;
  const selected = state.model.selected.has(id);
  const blocked = selected ? { reason: '', switchable: false } : blockedInfo(state.model, state.catalog, option);
  const switchable = blocked.switchable === true;
  const disabled = !selected && !!blocked.reason && !switchable;
  const unavailable = option.available === false;
  const classes = [
    'gblock',
    categoryClass(option.category),
    'title-mode-' + (state.prefs.blockLabelMode || 'both'),
    selected ? 'is-selected' : '',
    blocked.reason ? 'is-blocked' : '',
    switchable ? 'is-switchable' : '',
    unavailable ? 'is-unavailable' : '',
  ].filter(Boolean).join(' ');
  const badges = [];
  if (selected) badges.push('已选');
  if (switchable) badges.push('可切换');
  if (unavailable) badges.push('版本不支持');
  if (option.uncurated) badges.push('动态');
  return '<div class="' + classes + '" data-option-id="' + escapeHtml(id) + '"'
    + ' draggable="false"'
    + ' role="button" tabindex="0"'
    + ' aria-disabled="' + (disabled || unavailable ? 'true' : 'false') + '"'
    + ' title="' + escapeHtml(tooltipFor(blocked)) + '"'
    + ' data-tip="' + escapeHtml(tooltipFor(blocked)) + '">'
    + '<div class="gblock-rail"><div class="gblock-titles">'
    + blockTitleMarkup(option)
    + '</div>'
    + (badges.length ? '<span class="gblock-badge">' + escapeHtml(badges[0]) + '</span>' : '')
    + '</div></div>';
}

function paletteGroups(options) {
  const groups = new Map();
  for (const option of options) {
    if (!groups.has(option.category)) groups.set(option.category, []);
    groups.get(option.category).push(option);
  }
  return groups;
}

function renderPalette() {
  if (state.catalogLoading) {
    setCatalogLoading(true);
    return;
  }
  const loading = $('graphPaletteLoading');
  const list = $('graphPalette');
  const empty = $('graphPaletteEmpty');
  const foot = $('graphPaletteFoot');
  const catalog = state.catalog;

  loading.classList.add('hidden');
  if (!catalog) {
    list.classList.add('hidden');
    foot.classList.add('hidden');
    empty.classList.remove('hidden');
    empty.innerHTML = '<strong>参数目录没有加载起来</strong><small>'
      + escapeHtml(state.catalogError || '点击刷新或重试')
      + '</small>';
    $('graphOptionCount').textContent = '参数积木';
    return;
  }

  const query = state.search;
  const available = catalog.options.filter((option) => option.available !== false || state.showUnsupported);
  const visible = available.filter((option) => isOptionSearchMatch(option, query));

  if (query) {
    $('graphOptionCount').textContent = visible.length + ' / ' + available.length + ' 个参数';
  } else {
    $('graphOptionCount').textContent = available.length + ' 个参数';
  }

  if (!visible.length) {
    list.classList.add('hidden');
    foot.classList.add('hidden');
    empty.classList.remove('hidden');
    empty.innerHTML = '<strong>没有找到匹配的参数</strong><small>换一个中文关键词，或者只输入参数本名试试。</small>';
    return;
  }

  empty.classList.add('hidden');
  list.classList.remove('hidden');
  foot.classList.remove('hidden');

  let html = '';
  for (const [category, options] of paletteGroups(visible)) {
    html += '<div class="graph-palette-group"><div class="graph-group-head">'
      + escapeHtml(category) + '</div>';
    for (const option of options) html += paletteBlockHtml(option);
    html += '</div>';
  }
  list.innerHTML = html;

  const unavailable = countUnavailable(catalog);
  const toggle = $('graphPaletteToggleUnsupported');
  toggle.classList.toggle('hidden', unavailable === 0);
  toggle.textContent = (state.showUnsupported ? '隐藏' : '显示') + '当前版本不支持的参数（' + unavailable + '）';
  const hint = foot.querySelector('span');
  if (hint) {
    hint.textContent = state.helpError
      ? '本机 Nuitka 帮助未读取，先用内置目录'
      : '拖动积木到中间，或点击添加';
  }
  if ($('graphSearchClear')) {
    $('graphSearchClear').classList.toggle('hidden', !query);
  }
}

/* ---------------- 渲染：搭建区 ---------------- */

function valueEditorHtml(option) {
  if (option.fixed || option.valueKind === 'switch' || option.valueKind === 'none') return '';
  const value = state.model.selected.get(option.id);
  const disabled = isEditable() ? '' : ' disabled';
  const label = option.valueKind === 'list' ? '每行一项'
    : option.valueKind === 'choice' ? '取值'
      : option.valueKind === 'number' ? '数值'
        : option.valueKind === 'path' ? '路径' : '值';
  let control = '';
  if (option.valueKind === 'list') {
    const text = (Array.isArray(value) ? value : []).join('\n');
    control = '<textarea data-value-input="1" rows="2" placeholder="每行一项" spellcheck="false"' + disabled + '>'
      + escapeHtml(text) + '</textarea>';
  } else if (option.valueKind === 'choice') {
    const choices = Array.isArray(option.choices) ? option.choices : [];
    const current = value === undefined || value === null ? '' : String(value);
    control = '<select data-value-input="1"' + disabled + '>'
      + choices.map((choice) => '<option value="' + escapeHtml(choice) + '"'
        + (String(choice) === current ? ' selected' : '') + '>' + escapeHtml(choice) + '</option>').join('')
      + '</select>';
  } else if (option.valueKind === 'number') {
    control = '<input data-value-input="1" type="number" min="1" step="1" value="'
      + escapeHtml(value === undefined || value === null ? '' : String(value)) + '"' + disabled + '>';
  } else {
    const raw = value === undefined || value === null ? '' : String(value);
    control = '<input data-value-input="1" value="' + escapeHtml(raw) + '" spellcheck="false"'
      + (option.valueKind === 'path' ? ' placeholder="粘贴路径，或点浏览"' : '') + disabled + '>';
    if (option.valueKind === 'path') {
      control += '<button type="button" class="gblock-browse" data-browse-option="' + escapeHtml(option.id) + '"'
        + ' data-accept="' + escapeHtml(option.accept || '') + '"' + disabled + '>浏览</button>';
    }
  }
  return '<div class="gblock-value"><label>' + escapeHtml(label) + '</label>' + control + '</div>';
}

function canvasBlockHtml(option) {
  const id = option.id;
  const value = state.model.selected.get(id);
  const conflict = findConflictsForSelection(state.model, state.catalog, id);
  const issues = state.issues.filter((issue) => issue.id === id);
  const errorIssue = issues.find((issue) => issue.level === 'error');
  const warningIssue = issues.find((issue) => issue.level === 'warn');
  const classes = [
    'gblock', 'canvas-block', categoryClass(option.category),
    'title-mode-' + (state.prefs.blockLabelMode || 'both'),
    option.fixed ? 'is-fixed' : '',
    option.available === false ? 'is-unavailable' : '',
    conflict.length ? 'is-conflict' : '',
    errorIssue ? 'is-invalid' : '',
    state.building ? 'is-locked' : '',
  ].filter(Boolean).join(' ');
  const badges = [];
  if (option.fixed) badges.push('必选');
  if (option.available === false) badges.push('当前版本不支持');
  const warnings = [];
  if (option.available === false) warnings.push('当前 Nuitka 版本不支持这个参数，打包前请注意。');
  if (conflict.length) warnings.push('与「' + conflict[0].title + '」互斥。');
  if (errorIssue) warnings.push(errorIssue.message);
  else if (warningIssue) warnings.push(warningIssue.message);

  return '<div class="' + classes + '" data-option-id="' + escapeHtml(id) + '"'
    + ' title="右键我查看参数详情">'
    + '<div class="gblock-rail">'
    + '<div class="gblock-titles">' + blockTitleMarkup(option) + '</div>'
    + (badges.length ? '<span class="gblock-badge">' + escapeHtml(badges[0]) + '</span>' : '')
    + (option.fixed
      ? ''
      : '<button type="button" class="gblock-remove" data-remove-option="' + escapeHtml(id) + '"'
        + ' title="移除这个积木" aria-label="移除这个积木"' + (state.building ? ' disabled' : '') + '>×</button>')
    + '</div>'
    + valueEditorHtml(option)
    + (warnings.length ? '<div class="gblock-warning">' + escapeHtml(warnings.join(' ')) + '</div>' : '')
    + '</div>';
}

function renderCanvas() {
  if (!state.catalog) {
    $('graphCanvasList').innerHTML = '';
    $('graphCanvasEmpty').classList.remove('hidden');
    $('graphSelectedCount').textContent = '0 块';
    return;
  }
  const items = selectedIds(state.model).map((id) => state.catalog.byId.get(id)).filter(Boolean);
  $('graphCanvasList').innerHTML = items.map(canvasBlockHtml).join('');
  $('graphCanvasEmpty').classList.toggle('hidden', items.length > 0);
  $('graphSelectedCount').textContent = items.length + ' 块';
}

/* ---------------- 渲染：命令与工作台 ---------------- */

function updateCommandPanel() {
  const refresh = $('graphRefreshCommand');
  const copy = $('graphCopyCommand');
  const label = $('graphCommand');
  const stale = $('graphCommandStale');
  const meta = $('graphCommandMeta');
  if (!refresh || !copy || !label) return;

  refresh.disabled = state.previewLoading || !state.catalog || !state.model.form.script;
  if (state.previewLoading) refresh.querySelector('span').textContent = '生成中…';
  else refresh.querySelector('span').textContent = '刷新';
  copy.disabled = !state.command || state.previewDirty || state.previewLoading;

  if (state.command) label.textContent = state.command;
  else if (state.previewError) label.textContent = '命令生成失败：' + state.previewError;
  else label.textContent = '点击「刷新」生成当前命令';

  const isStale = !!state.command && state.previewDirty;
  stale.classList.toggle('hidden', !isStale);
  if (state.previewLoading) {
    meta.textContent = '正在向 Nuitka++ 请求最新命令…';
  } else if (state.previewError) {
    meta.textContent = '命令生成失败，稍后再刷新';
  } else if (isStale) {
    meta.textContent = '参数已修改，显示的还是上一次生成的命令';
  } else if (state.command) {
    meta.textContent = '已与当前积木同步 · 复制内容就是实际执行的参数';
  } else {
    meta.textContent = '拖动、改值不会自动重算，点刷新才生成';
  }
}

function currentBuildHint() {
  const errors = state.issues.filter((issue) => issue.level === 'error');
  if (state.building) return { text: '正在打包，参数已锁定。', cls: 'is-ready' };
  if (!state.env.ready) return { text: '编译环境还不完整，请先在标准模式里准备环境。', cls: 'is-bad' };
  if (!state.model.form.script) return { text: '还没选择入口脚本。', cls: '' };
  if (!state.model.form.out_dir) return { text: '还没有选择输出目录。', cls: '' };
  if (errors.length) return { text: '有 ' + errors.length + ' 个参数冲突需要先解决。', cls: 'is-bad' };
  const warnings = state.issues.filter((issue) => issue.level === 'warn').length;
  if (warnings) return { text: '可以开始打包，还有 ' + warnings + ' 个积木没有填写参数值。', cls: 'is-ready' };
  return { text: '就绪，可以开始打包。', cls: 'is-ready' };
}

function updateWorkbench() {
  const script = state.model.form.script || '';
  const outDir = state.model.form.out_dir || '';
  if ($('gScriptName')) {
    $('gScriptName').textContent = script ? baseName(script) : '未选择';
    $('gScriptName').title = script;
  }
  if ($('gOutName')) {
    $('gOutName').textContent = outDir ? baseName(outDir) : '未选择';
    $('gOutName').title = outDir;
  }
  const hint = currentBuildHint();
  if ($('gBuildHint')) {
    $('gBuildHint').textContent = hint.text;
    $('gBuildHint').className = 'gwb-status ' + hint.cls;
  }
  const errors = state.issues.filter((issue) => issue.level === 'error');
  const locked = state.building;
  if ($('gStartBuild')) {
    $('gStartBuild').disabled = locked || !state.env.ready || !script || !outDir || errors.length > 0;
  }
  if ($('gCancelBuild')) $('gCancelBuild').classList.toggle('hidden', !locked);
  if ($('gPickScript')) $('gPickScript').disabled = locked;
  if ($('gPickOut')) $('gPickOut').disabled = locked;
  if ($('gSwitchStandard')) {
    $('gSwitchStandard').disabled = locked;
    $('gSwitchStandard').title = locked ? '打包进行中，完成或取消后才能切换模式' : '';
  }
  if ($('graphBuildBadge')) {
    if (!$('graphBuildBadge').dataset.keep) {
      $('graphBuildBadge').textContent = state.building ? 'RUNNING' : 'IDLE';
      $('graphBuildBadge').className = 'graph-build-badge' + (state.building ? ' running' : '');
    }
  }
  if ($('graphClearCanvas')) $('graphClearCanvas').disabled = locked;
  if ($('gStartLabel')) $('gStartLabel').textContent = locked ? '正在打包…' : '开始打包';
}

function renderAll() {
  state.issues = state.catalog ? validateModel(state.model, state.catalog) : [];
  updateEnvUI();
  updateCatalogMeta();
  renderPalette();
  renderCanvas();
  updateCommandPanel();
  updateWorkbench();
  syncCenterControls();
}

function afterSelectionChange(removedIds) {
  state.revision += 1;
  state.previewDirty = true;
  state.issues = state.catalog ? validateModel(state.model, state.catalog) : [];
  renderPalette();
  renderCanvas();
  updateCommandPanel();
  updateWorkbench();
  syncCenterControls();
  queueFormSave();
  if (removedIds && removedIds.length) {
    const titles = removedIds.map((id) => state.catalog && state.catalog.byId.get(id))
      .filter(Boolean).map((option) => '「' + option.title + '」');
    if (titles.length) {
      toast('为保持参数不冲突，已自动移除 ' + titles.join('、') + '。');
    }
  }
}

function markDirty() {
  state.revision += 1;
  state.previewDirty = true;
  state.issues = state.catalog ? validateModel(state.model, state.catalog) : [];
  updateCommandPanel();
  updateWorkbench();
  queueFormSave();
}

/* ---------------- 命令预览 ---------------- */

async function refreshCommand(options = {}) {
  if (state.previewLoading) return false;
  if (!state.catalog) {
    if (!options.silent) toast('参数目录还没加载好。');
    return false;
  }
  if (!state.model.form.script) {
    if (!options.silent) toast('先在右侧工作台选择入口脚本。');
    return false;
  }
  const sequence = ++state.previewSequence;
  const revision = state.revision;
  state.previewLoading = true;
  state.previewError = '';
  updateCommandPanel();
  try {
    const form = composeForm(state.model, state.catalog);
    const request = buildRequest(form, state.env);
    const text = await bridge.invoke('preview_command', { request });
    if (sequence !== state.previewSequence) return false;
    state.command = text;
    state.commandRevision = revision;
    state.previewDirty = state.revision !== revision;
    return true;
  } catch (error) {
    if (sequence === state.previewSequence) {
      state.previewError = String(error && error.message ? error.message : error);
      state.command = '';
      state.previewDirty = true;
    }
    return false;
  } finally {
    if (sequence === state.previewSequence) {
      state.previewLoading = false;
      updateCommandPanel();
    }
  }
}

async function copyCommand() {
  if (state.previewDirty || !state.command) {
    toast('命令还没刷新，先点「刷新」生成最新命令。');
    return;
  }
  const copied = await copyText(state.command);
  const label = $('graphCopyCommand').querySelector('span');
  label.textContent = copied ? '已复制' : '复制失败';
  setTimeout(() => { label.textContent = '复制命令'; }, 1400);
}

/* ---------------- 参数详情 ---------------- */

function docsRule(text, kind) {
  return '<div class="graph-docs-rule ' + (kind || '') + '">' + escapeHtml(text) + '</div>';
}

function openDocs(optionId) {
  const option = state.catalog && state.catalog.byId.get(optionId);
  if (!option) return;
  const flag = option.flag || option.helpFlag || '';
  $('graphDocsFlag').textContent = flag;
  $('graphDocsTitle').textContent = option.title || flag;
  $('graphDocsCategory').textContent = (option.category || '未分类')
    + ' · ' + (option.available === false ? '当前 Nuitka 版本不支持' : '内置目录 / 本机 help 合并');
  $('graphDocsDesc').textContent = option.desc || '（内置目录没有收录这段说明）';
  $('graphDocsHelp').textContent = option.helpText
    || (option.source === 'builtin' && option.always
      ? '这是旧式写法，本机 Nuitka 的 --help 不再单独列出；Nuitka++ 会按标准模式的方式继续传入。'
      : '本机 Nuitka 的 --help 没有给出这个参数的说明。');
  const rules = [];
  if (option.available === false) rules.push(docsRule('本机 Nuitka 帮助里没有这个参数，可能已被移除或改名。', 'bad'));
  if (state.model.selected.has(option.id)) rules.push(docsRule('当前已启用。右键积木只是查看说明，不会改变选择。'));
  if (option.requiresMode) rules.push(docsRule('仅' + (option.requiresMode === 'onefile' ? '单文件' : '单目录') + '模式下可用。'));
  if (option.conflicts && option.conflicts.length) {
    const names = option.conflicts.map((id) => state.catalog.byId.get(id)).filter(Boolean)
      .map((item) => '「' + item.title + '」');
    if (names.length) rules.push(docsRule('与 ' + names.join('、') + ' 互斥。', 'warn'));
  }
  if (option.requires && option.requires.length) {
    const names = option.requires.map((id) => state.catalog.byId.get(id)).filter(Boolean)
      .map((item) => '「' + item.title + '」');
    if (names.length) rules.push(docsRule('需要先启用 ' + names.join('、') + '。', 'warn'));
  }
  if (option.bindKind === 'extra') {
    rules.push(docsRule('这个积木会把参数写入附加参数区；命令里显示的位置可能和标准模式稍有不同，但含义相同。'));
  } else if (option.fixed) {
    rules.push(docsRule('这是必选积木，只能在互斥项之间切换。'));
  }
  if (option.uncurated) {
    rules.push(docsRule('这个参数是本机 Nuitka 新增或被目录漏收的，中文名和说明暂时由 help 原样带入。', 'warn'));
  }
  if (option.danger) rules.push(docsRule(option.danger, 'bad'));
  $('graphDocsRules').innerHTML = rules.join('');
  $('graphDocsOfficial').dataset.url = (state.catalog.meta && state.catalog.meta.docs)
    || 'https://nuitka.net/user-documentation/user-manual.html';
  $('graphDocsLayer').classList.remove('hidden');
  $('graphDocsClose').focus();
}

function closeDocs() {
  if ($('graphDocsLayer')) $('graphDocsLayer').classList.add('hidden');
}

/* ---------------- 积木库和搭建区事件 ---------------- */

function focusCanvasBlock(id) {
  const el = $('graphCanvasList').querySelector('[data-option-id="' + (window.CSS && CSS.escape ? CSS.escape(id) : id) + '"]');
  if (!el) return;
  el.scrollIntoView({ block: 'center', behavior: 'smooth' });
  el.classList.add('is-highlight');
  setTimeout(() => el.classList.remove('is-highlight'), 900);
}

function activateOptionUI(id) {
  if (!isEditable()) {
    toast('打包进行中，参数已锁定。');
    return;
  }
  const result = activateOption(state.model, state.catalog, id);
  if (!result.ok) {
    toast(result.reason || '这个参数现在不能选。');
    return;
  }
  if (result.focus) {
    focusCanvasBlock(id);
    return;
  }
  afterSelectionChange(result.removed);
  // 等重绘后把焦点放到新积木的输入框或积木本身。
  requestAnimationFrame(() => {
    const block = $('graphCanvasList').querySelector('[data-option-id="' + (window.CSS && CSS.escape ? CSS.escape(id) : id) + '"]');
    if (!block) return;
    block.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
    const input = block.querySelector('input,textarea,select');
    if (input && !input.disabled) input.focus();
  });
}

function removeOptionUI(id) {
  if (!isEditable()) {
    toast('打包进行中，参数已锁定。');
    return;
  }
  const result = removeOption(state.model, state.catalog, id);
  if (!result.ok) return;
  afterSelectionChange(result.removed.slice(1));
}

/* ---------------- 积木拖拽：排序、放回积木库、垃圾桶 ---------------- */

const blockDrag = {
  active: false,
  candidate: null,
  pointerId: null,
  kind: '',
  optionId: '',
  option: null,
  wasSelected: false,
  canDropCanvas: false,
  canTrash: false,
  canReturn: false,
  sourceEl: null,
  dimmed: [],
  ghost: null,
  sourceRect: null,
  offsetX: 0,
  offsetY: 0,
  pointerX: 0,
  pointerY: 0,
  gx: 0,
  gy: 0,
  vx: 0,
  vy: 0,
  raf: 0,
  lastTick: 0,
  target: '',
  allowed: false,
  beforeId: null,
};

function findCanvasBlock(id) {
  return Array.from($('graphCanvasList').querySelectorAll('.canvas-block'))
    .find((el) => el.dataset.optionId === id) || null;
}

function findPaletteBlock(id) {
  return Array.from($('graphPalette').querySelectorAll('.gblock'))
    .find((el) => el.dataset.optionId === id) || null;
}

function syncGhostValues(source, clone) {
  const from = source.querySelectorAll('input,textarea,select');
  const to = clone.querySelectorAll('input,textarea,select');
  from.forEach((el, index) => {
    const target = to[index];
    if (!target) return;
    if (el.type === 'checkbox' || el.type === 'radio') target.checked = el.checked;
    else target.value = el.value;
  });
}

function makeDragGhost(source, rect) {
  const clone = source.cloneNode(true);
  clone.classList.remove('is-drag-source', 'is-selected', 'is-highlight', 'is-landed');
  clone.classList.add('is-drag-ghost-block');
  clone.removeAttribute('draggable');
  clone.setAttribute('aria-hidden', 'true');
  syncGhostValues(source, clone);

  const wrapper = document.createElement('div');
  wrapper.className = 'graph-drag-ghost';
  wrapper.setAttribute('aria-hidden', 'true');
  wrapper.style.width = Math.max(1, rect.width) + 'px';
  const inner = document.createElement('div');
  inner.className = 'graph-drag-ghost-inner';
  inner.appendChild(clone);
  wrapper.appendChild(inner);
  return wrapper;
}

function setTrashDragVisual() {
  const trash = $('graphTrash');
  const label = $('graphTrashLabel');
  if (!trash) return;
  const can = blockDrag.canTrash;
  trash.classList.toggle('is-ready', can);
  trash.classList.toggle('is-forbidden', !can);
  trash.classList.remove('is-over');
  if (!label) return;
  if (can) label.textContent = '松手删除';
  else if (!blockDrag.wasSelected) label.textContent = '先放入搭建区';
  else if (blockDrag.option && blockDrag.option.fixed) label.textContent = '必选不可删';
  else label.textContent = '垃圾桶';
}

function resetTrashDragVisual() {
  const trash = $('graphTrash');
  if (trash) trash.classList.remove('is-ready', 'is-over', 'is-forbidden');
  const label = $('graphTrashLabel');
  if (label) label.textContent = '垃圾桶';
}

function beginBlockCandidate(event, kind) {
  if (!isEditable() || !state.catalog || blockDrag.active) return;
  if (event.button !== 0) return;
  let block;
  if (kind === 'palette') {
    block = event.target.closest('.gblock');
  } else {
    block = event.target.closest('.canvas-block');
    if (!block) return;
    if (event.target.closest('input,textarea,select,button,a,label')) return;
  }
  if (!block) return;
  const id = block.dataset.optionId;
  const option = state.catalog.byId.get(id);
  if (!option) return;
  const selected = state.model.selected.has(id);
  if (kind === 'canvas' && !selected) return;
  if (kind === 'palette' && !selected) {
    if (option.available === false) return;
    const blocked = blockedInfo(state.model, state.catalog, option);
    if (blocked.reason && !blocked.switchable) return;
  }
  blockDrag.candidate = {
    kind,
    optionId: id,
    sourceEl: block,
    pointerId: event.pointerId,
    startX: event.clientX,
    startY: event.clientY,
  };
}

function startBlockDrag(event) {
  const candidate = blockDrag.candidate;
  if (!candidate) return;
  blockDrag.candidate = null;
  const option = state.catalog && state.catalog.byId.get(candidate.optionId);
  if (!option) return;
  const sourceEl = candidate.sourceEl;
  const rect = sourceEl.getBoundingClientRect();
  const selected = state.model.selected.has(candidate.optionId);
  const ghost = makeDragGhost(sourceEl, rect);
  const dimmed = [sourceEl];
  if (candidate.kind === 'palette' && selected) {
    const canvasEl = findCanvasBlock(candidate.optionId);
    if (canvasEl) dimmed.push(canvasEl);
  }
  dimmed.forEach((el) => el.classList.add('is-drag-source'));

  blockDrag.active = true;
  blockDrag.pointerId = event.pointerId;
  blockDrag.kind = candidate.kind;
  blockDrag.optionId = candidate.optionId;
  blockDrag.option = option;
  blockDrag.wasSelected = selected;
  blockDrag.canDropCanvas = true;
  blockDrag.canTrash = selected && !option.fixed;
  blockDrag.canReturn = candidate.kind === 'canvas' && selected && !option.fixed;
  blockDrag.sourceEl = sourceEl;
  blockDrag.dimmed = dimmed;
  blockDrag.ghost = ghost;
  blockDrag.sourceRect = rect;
  blockDrag.offsetX = event.clientX - rect.left;
  blockDrag.offsetY = event.clientY - rect.top;
  blockDrag.pointerX = event.clientX;
  blockDrag.pointerY = event.clientY;
  blockDrag.gx = rect.left;
  blockDrag.gy = rect.top;
  blockDrag.vx = 0;
  blockDrag.vy = 0;
  blockDrag.target = '';
  blockDrag.allowed = false;
  blockDrag.beforeId = null;
  blockDrag.lastTick = performance.now();

  ghost.style.transform = 'translate3d(' + rect.left + 'px, ' + rect.top + 'px, 0)';
  document.body.appendChild(ghost);
  document.body.classList.add('is-block-dragging');
  state.suppressPaletteClick = true;
  setTrashDragVisual();
  if (sourceEl.setPointerCapture) {
    try { sourceEl.setPointerCapture(event.pointerId); } catch (error) { /* 合成事件没有活动指针 */ }
  }
  try {
    const selection = window.getSelection && window.getSelection();
    if (selection && selection.removeAllRanges) selection.removeAllRanges();
  } catch (error) { /* 某些 WebView 下无可清理的选区 */ }
  if (event.cancelable) event.preventDefault();
  updateDragTarget();
  blockDrag.raf = requestAnimationFrame(dragTick);
}

function pointInRect(rect, x, y, padding) {
  const pad = padding || 0;
  return x >= rect.left - pad && x <= rect.right + pad
    && y >= rect.top - pad && y <= rect.bottom + pad;
}

function updateDragTarget() {
  if (!blockDrag.active) return;
  const x = blockDrag.pointerX;
  const y = blockDrag.pointerY;
  const trash = $('graphTrash');
  const drop = $('graphCanvasDrop');
  const palette = $('graphPalette');
  const paletteEmpty = $('graphPaletteEmpty');
  let target = '';
  let allowed = false;

  if (trash && pointInRect(trash.getBoundingClientRect(), x, y, 12)) {
    target = 'trash';
    allowed = blockDrag.canTrash;
  } else if (blockDrag.kind === 'canvas' && palette && paletteEmpty) {
    const overPalette = pointInRect(palette.getBoundingClientRect(), x, y, 0)
      || (!paletteEmpty.classList.contains('hidden') && pointInRect(paletteEmpty.getBoundingClientRect(), x, y, 0));
    if (overPalette) {
      target = 'palette';
      allowed = blockDrag.canReturn;
    }
  }
  if (!target && drop && pointInRect(drop.getBoundingClientRect(), x, y, 0)) {
    target = 'canvas';
    allowed = blockDrag.canDropCanvas;
  }

  if (drop) drop.classList.toggle('is-drag-over', target === 'canvas' && allowed);
  if (palette) palette.classList.toggle('is-return-target', target === 'palette' && allowed);
  if (paletteEmpty) paletteEmpty.classList.toggle('is-return-target', target === 'palette' && allowed);
  if (trash) trash.classList.toggle('is-over', target === 'trash');

  const indicator = $('graphDropIndicator');
  let beforeId = null;
  if (target === 'canvas' && allowed && drop && indicator) {
    const list = $('graphCanvasList');
    const dropRect = drop.getBoundingClientRect();
    const listRect = list.getBoundingClientRect();
    const blocks = Array.from(list.querySelectorAll('.canvas-block'))
      .filter((el) => el.dataset.optionId !== blockDrag.optionId);
    let top = null;
    for (const el of blocks) {
      const r = el.getBoundingClientRect();
      if (y < r.top + r.height / 2) {
        beforeId = el.dataset.optionId;
        top = r.top - 5;
        break;
      }
    }
    if (top === null) {
      if (blocks.length) top = blocks[blocks.length - 1].getBoundingClientRect().bottom + 5;
      else top = listRect.top + 10;
    }
    top = Math.max(dropRect.top + 4, Math.min(dropRect.bottom - 4, top));
    let left = listRect.left;
    let width = listRect.width;
    if (!width || width < 20) {
      left = dropRect.left + 12;
      width = Math.max(20, dropRect.width - 24);
    }
    indicator.style.left = left + 'px';
    indicator.style.top = top + 'px';
    indicator.style.width = width + 'px';
    indicator.classList.remove('hidden');
  } else if (indicator) {
    indicator.classList.add('hidden');
  }

  blockDrag.target = target;
  blockDrag.allowed = allowed;
  blockDrag.beforeId = beforeId;
}

function moveOptionBefore(id, beforeId) {
  if (!state.model.order.includes(id)) return;
  const order = state.model.order.filter((item) => item !== id);
  let index = beforeId ? order.indexOf(beforeId) : -1;
  if (index < 0) index = order.length;
  order.splice(index, 0, id);
  state.model.order = order;
}

function dragTick(now) {
  if (!blockDrag.active) return;
  const dt = Math.min(32, Math.max(1, now - blockDrag.lastTick)) / 16.6667;
  blockDrag.lastTick = now;
  const targetX = blockDrag.pointerX - blockDrag.offsetX;
  const targetY = blockDrag.pointerY - blockDrag.offsetY;
  const k = 1 - Math.pow(1 - 0.24, dt);
  const damp = Math.pow(0.55, dt);
  blockDrag.vx = (blockDrag.vx + (targetX - blockDrag.gx) * k) * damp;
  blockDrag.vy = (blockDrag.vy + (targetY - blockDrag.gy) * k) * damp;
  blockDrag.gx += blockDrag.vx;
  blockDrag.gy += blockDrag.vy;
  const speed = Math.min(18, Math.hypot(blockDrag.vx, blockDrag.vy));
  const stretch = Math.min(0.075, speed * 0.0032);
  const squash = stretch * 0.72;
  const rotate = Math.max(-5.5, Math.min(5.5, blockDrag.vx * 0.42));
  if (blockDrag.ghost) {
    blockDrag.ghost.style.transform = 'translate3d(' + blockDrag.gx + 'px, ' + blockDrag.gy + 'px, 0)'
      + ' rotate(' + rotate + 'deg) scale(' + (1 + stretch) + ',' + (1 - squash) + ')';
  }

  if (blockDrag.target === 'canvas') {
    const drop = $('graphCanvasDrop');
    if (drop) {
      const rect = drop.getBoundingClientRect();
      let moved = false;
      if (blockDrag.pointerY > rect.bottom - 34 && drop.scrollTop + drop.clientHeight < drop.scrollHeight) {
        drop.scrollTop += 9;
        moved = true;
      } else if (blockDrag.pointerY < rect.top + 34 && drop.scrollTop > 0) {
        drop.scrollTop -= 9;
        moved = true;
      }
      if (moved) updateDragTarget();
    }
  }
  blockDrag.raf = requestAnimationFrame(dragTick);
}

function settleDragGhost(ghost, accepted, target, sourceRect, optionId) {
  let finalTransform = '';
  if (accepted && target === 'trash') {
    const trash = $('graphTrash');
    if (trash) {
      const r = trash.getBoundingClientRect();
      const x = r.left + r.width / 2 - ghost.offsetWidth / 2;
      const y = r.top + r.height / 2 - ghost.offsetHeight / 2;
      finalTransform = 'translate3d(' + x + 'px, ' + y + 'px, 0) rotate(18deg) scale(0.16)';
    }
  } else if (accepted && target === 'canvas') {
    const landed = findCanvasBlock(optionId);
    if (landed) {
      const r = landed.getBoundingClientRect();
      finalTransform = 'translate3d(' + r.left + 'px, ' + r.top + 'px, 0) scale(0.96)';
    }
  } else if (accepted && target === 'palette') {
    const library = findPaletteBlock(optionId);
    if (library) {
      const r = library.getBoundingClientRect();
      const x = r.left + r.width / 2 - ghost.offsetWidth / 2;
      const y = r.top + r.height / 2 - ghost.offsetHeight / 2;
      finalTransform = 'translate3d(' + x + 'px, ' + y + 'px, 0) scale(0.6)';
    }
  } else if (!accepted && sourceRect) {
    finalTransform = 'translate3d(' + sourceRect.left + 'px, ' + sourceRect.top + 'px, 0) scale(0.94)';
  }

  let removed = false;
  const remove = () => {
    if (removed) return;
    removed = true;
    ghost.remove();
  };
  const current = ghost.style.transform;
  if (!finalTransform) {
    ghost.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 140, easing: 'ease-out', fill: 'both' });
    window.setTimeout(remove, 180);
    return;
  }
  try {
    ghost.animate(
      [{ transform: current, opacity: 1 }, { transform: finalTransform, opacity: 0 }],
      { duration: 220, easing: 'cubic-bezier(0.2, 0.8, 0.2, 1)', fill: 'both' },
    ).onfinish = remove;
  } catch (error) {
    remove();
    return;
  }
  window.setTimeout(remove, 280);
}

function finalizeBlockDrag(accepted, target, ghost, sourceRect, optionId) {
  const drag = blockDrag;
  if (drag.raf) cancelAnimationFrame(drag.raf);
  drag.raf = 0;
  if (drag.sourceEl && drag.sourceEl.releasePointerCapture) {
    try { drag.sourceEl.releasePointerCapture(drag.pointerId); } catch (error) { /* 指针已释放 */ }
  }
  drag.dimmed.forEach((el) => el.classList.remove('is-drag-source'));
  document.body.classList.remove('is-block-dragging');
  const drop = $('graphCanvasDrop');
  if (drop) drop.classList.remove('is-drag-over');
  const palette = $('graphPalette');
  if (palette) palette.classList.remove('is-return-target');
  const paletteEmpty = $('graphPaletteEmpty');
  if (paletteEmpty) paletteEmpty.classList.remove('is-return-target');
  resetTrashDragVisual();
  const indicator = $('graphDropIndicator');
  if (indicator) indicator.classList.add('hidden');

  drag.active = false;
  drag.pointerId = null;
  drag.kind = '';
  drag.optionId = '';
  drag.option = null;
  drag.wasSelected = false;
  drag.canDropCanvas = false;
  drag.canTrash = false;
  drag.canReturn = false;
  drag.sourceEl = null;
  drag.dimmed = [];
  drag.ghost = null;
  drag.sourceRect = null;
  drag.target = '';
  drag.allowed = false;
  drag.beforeId = null;
  drag.candidate = null;
  drag.vx = 0;
  drag.vy = 0;

  if (accepted && target === 'canvas') {
    const landed = findCanvasBlock(optionId);
    if (landed) {
      landed.classList.add('is-landed');
      window.setTimeout(() => landed.classList.remove('is-landed'), 460);
    }
  }
  window.setTimeout(() => { state.suppressPaletteClick = false; }, 120);
  if (ghost) settleDragGhost(ghost, accepted, target, sourceRect, optionId);
}

function finishBlockDrag() {
  if (!blockDrag.active) return;
  updateDragTarget();
  const target = blockDrag.target;
  const allowed = blockDrag.allowed;
  const id = blockDrag.optionId;
  const option = blockDrag.option;
  const wasSelected = blockDrag.wasSelected;
  let accepted = false;

  if (target === 'canvas' && allowed) {
    if (!wasSelected) {
      const result = activateOption(state.model, state.catalog, id);
      if (result.ok) {
        moveOptionBefore(id, blockDrag.beforeId);
        afterSelectionChange(result.removed);
        accepted = true;
      } else {
        toast(result.reason || '这个参数现在不能选。');
      }
    } else {
      moveOptionBefore(id, blockDrag.beforeId);
      afterSelectionChange([]);
      accepted = true;
    }
  } else if (target === 'trash' && allowed) {
    const result = removeOption(state.model, state.catalog, id);
    if (result.ok) {
      afterSelectionChange(result.removed.slice(1));
      accepted = true;
    }
  } else if (target === 'palette' && allowed) {
    const result = removeOption(state.model, state.catalog, id);
    if (result.ok) {
      afterSelectionChange(result.removed.slice(1));
      accepted = true;
    }
  } else if (target === 'trash') {
    if (!wasSelected) toast('先把积木放进搭建区，再拖进垃圾桶。');
    else if (option && option.fixed) toast('「' + option.title + '」是必选积木，不能删除。');
    else toast('这块积木现在不能放进垃圾桶。');
  } else if (target === 'palette') {
    if (option && option.fixed) toast('「' + option.title + '」是必选积木，不能放回积木库。');
  } else if (target === 'canvas' && !allowed) {
    toast('这个积木现在不能放到搭建区。');
  }

  const ghost = blockDrag.ghost;
  const sourceRect = blockDrag.sourceRect;
  finalizeBlockDrag(accepted, target, ghost, sourceRect, id);
}

function cancelBlockDrag() {
  if (!blockDrag.active) return;
  const ghost = blockDrag.ghost;
  const sourceRect = blockDrag.sourceRect;
  const id = blockDrag.optionId;
  finalizeBlockDrag(false, '', ghost, sourceRect, id);
}

function onBlockPointerMove(event) {
  if (blockDrag.active) {
    if (event.pointerId !== blockDrag.pointerId) return;
    blockDrag.pointerX = event.clientX;
    blockDrag.pointerY = event.clientY;
    if (event.cancelable) event.preventDefault();
    updateDragTarget();
    return;
  }
  const candidate = blockDrag.candidate;
  if (!candidate || event.pointerId !== candidate.pointerId) return;
  if (Math.hypot(event.clientX - candidate.startX, event.clientY - candidate.startY) >= 5) {
    startBlockDrag(event);
  }
}

function onBlockPointerUp(event) {
  if (blockDrag.active) {
    if (event.pointerId !== blockDrag.pointerId) return;
    blockDrag.pointerX = event.clientX;
    blockDrag.pointerY = event.clientY;
    finishBlockDrag();
    return;
  }
  if (blockDrag.candidate && event.pointerId === blockDrag.candidate.pointerId) {
    blockDrag.candidate = null;
  }
}

function onBlockPointerCancel(event) {
  if (blockDrag.active && event.pointerId === blockDrag.pointerId) {
    cancelBlockDrag();
    return;
  }
  if (blockDrag.candidate && event.pointerId === blockDrag.candidate.pointerId) {
    blockDrag.candidate = null;
  }
}

function onBlockDragKeyDown(event) {
  if (event.key !== 'Escape' || !blockDrag.active) return;
  event.preventDefault();
  event.stopImmediatePropagation();
  cancelBlockDrag();
}

function onBlockWindowBlur() {
  blockDrag.candidate = null;
  if (blockDrag.active) cancelBlockDrag();
}

function bindEvents() {
  $('graphSkipIntro').addEventListener('click', () => {
    const intro = $('graphIntro');
    if (intro) intro.classList.add('is-skipping');
  });

  $('graphTopSettings').addEventListener('click', () => openCenter('general'));
  $('graphEnvChip').addEventListener('click', () => openCenter('env'));

  const search = $('graphSearch');
  const runSearch = debounce(() => {
    state.search = search.value.trim();
    renderPalette();
  }, 70);
  search.addEventListener('input', () => {
    $('graphSearchClear').classList.toggle('hidden', !search.value);
    runSearch();
  });
  $('graphSearchClear').addEventListener('click', () => {
    search.value = '';
    state.search = '';
    $('graphSearchClear').classList.add('hidden');
    renderPalette();
    search.focus();
  });

  $('graphPaletteToggleUnsupported').addEventListener('click', () => {
    state.showUnsupported = !state.showUnsupported;
    renderPalette();
  });

  const palette = $('graphPalette');
  palette.addEventListener('pointerdown', (event) => beginBlockCandidate(event, 'palette'));
  palette.addEventListener('click', (event) => {
    if (state.suppressPaletteClick) {
      state.suppressPaletteClick = false;
      return;
    }
    const block = event.target.closest('.gblock');
    if (!block) return;
    activateOptionUI(block.dataset.optionId);
  });
  palette.addEventListener('keydown', (event) => {
    if (event.key !== 'Enter' && event.key !== ' ') return;
    const block = event.target.closest('.gblock');
    if (!block) return;
    event.preventDefault();
    activateOptionUI(block.dataset.optionId);
  });
  palette.addEventListener('contextmenu', (event) => {
    const block = event.target.closest('.gblock');
    if (!block) return;
    event.preventDefault();
    openDocs(block.dataset.optionId);
  });

  const canvas = $('graphCanvasList');
  canvas.addEventListener('pointerdown', (event) => beginBlockCandidate(event, 'canvas'));
  document.addEventListener('pointermove', onBlockPointerMove);
  document.addEventListener('pointerup', onBlockPointerUp);
  document.addEventListener('pointercancel', onBlockPointerCancel);
  window.addEventListener('blur', onBlockWindowBlur);
  document.addEventListener('keydown', onBlockDragKeyDown, true);

  canvas.addEventListener('click', (event) => {
    const remove = event.target.closest('[data-remove-option]');
    if (remove) {
      removeOptionUI(remove.dataset.removeOption);
      return;
    }
    const browse = event.target.closest('[data-browse-option]');
    if (browse) {
      chooseValuePath(browse.dataset.browseOption, browse.dataset.accept || '');
    }
  });
  canvas.addEventListener('contextmenu', (event) => {
    if (event.target.closest('input,textarea,select')) return;
    const block = event.target.closest('.canvas-block');
    if (!block) return;
    event.preventDefault();
    openDocs(block.dataset.optionId);
  });
  canvas.addEventListener('input', (event) => {
    const input = event.target.closest('[data-value-input]');
    if (!input) return;
    const block = input.closest('.canvas-block');
    if (!block) return;
    if (!isEditable()) {
      input.value = input.dataset.original || input.value;
      return;
    }
    const id = block.dataset.optionId;
    const option = state.catalog.byId.get(id);
    if (!option) return;
    let value = input.value;
    if (option.valueKind === 'list') {
      value = input.value.split(/\r?\n/).map((line) => line.trim()).filter(Boolean);
    }
    state.model.selected.set(id, value);
    markDirty();
    if (id === 'show-progress' || id === 'assume-yes-for-downloads') syncCenterControls();
  });
  $('graphClearCanvas').addEventListener('click', () => {
    if (!isEditable()) {
      toast('打包进行中，参数已锁定。');
      return;
    }
    const removed = clearOptional(state.model, state.catalog);
    if (!removed.length) {
      toast('现在只剩必选积木了。');
      return;
    }
    afterSelectionChange([]);
    toast('已清空 ' + removed.length + ' 块可选积木。');
  });

  $('graphRefreshCommand').addEventListener('click', () => refreshCommand());
  $('graphCopyCommand').addEventListener('click', copyCommand);
  $('graphExpandCommand').addEventListener('click', () => {
    state.expandedCommand = !state.expandedCommand;
    $('graphCommand').classList.toggle('is-expanded', state.expandedCommand);
    $('graphExpandCommand').textContent = state.expandedCommand ? '收起' : '展开';
  });

  $('gPickScript').addEventListener('click', pickScript);
  $('gPickOut').addEventListener('click', pickOutDir);
  $('gStartBuild').addEventListener('click', startBuild);
  $('gCancelBuild').addEventListener('click', cancelBuild);
  $('gOpenSettings').addEventListener('click', () => openCenter('general'));
  $('gOpenEnv').addEventListener('click', () => openCenter('env'));
  $('gOpenFeedback').addEventListener('click', () => openCenter('feedback'));
  $('gExportDiag').addEventListener('click', exportDiagnostics);
  $('gSwitchStandard').addEventListener('click', switchToStandard);

  bindDocsEvents();
  bindCenterEvents();
  bindBuildEvents();
  bindGraphModalEvents();
}

/* ---------------- 路径选择 ---------------- */

async function chooseValuePath(optionId, accept) {
  if (!isEditable()) return;
  const option = state.catalog.byId.get(optionId);
  if (!option) return;
  let picked = null;
  try {
    if (accept === 'ico' || optionId === 'icon') {
      picked = await bridge.invoke('pick_icon', { title: '选择程序图标' });
    } else {
      picked = await bridge.invoke('pick_any_file', { title: '选择参数需要的文件' });
    }
  } catch (error) {
    toast('打开文件选择框失败：' + String(error && error.message ? error.message : error));
    return;
  }
  if (!picked) return;
  state.model.selected.set(optionId, picked);
  const block = $('graphCanvasList').querySelector('[data-option-id="' + (window.CSS && CSS.escape ? CSS.escape(optionId) : optionId) + '"]');
  const input = block && block.querySelector('[data-value-input]');
  if (input) input.value = picked;
  markDirty();
}

async function pickScript() {
  if (!isEditable()) return;
  try {
    const picked = await bridge.invoke('pick_script', { title: '选择要打包的 Python 脚本' });
    if (!picked) return;
    state.model.form.script = picked;
    afterProjectChange();
  } catch (error) {
    toast('选择脚本失败：' + String(error && error.message ? error.message : error));
  }
}

async function pickOutDir() {
  if (!isEditable()) return;
  try {
    const picked = await bridge.invoke('pick_dir', { title: '选择输出目录' });
    if (!picked) return;
    state.model.form.out_dir = picked;
    afterProjectChange();
  } catch (error) {
    toast('选择输出目录失败：' + String(error && error.message ? error.message : error));
  }
}

function afterProjectChange() {
  state.revision += 1;
  state.previewDirty = true;
  state.issues = state.catalog ? validateModel(state.model, state.catalog) : [];
  updateWorkbench();
  updateCommandPanel();
  queueFormSave();
}

/* ---------------- 设置 / 环境 / 反馈抽屉 ---------------- */

function setCenterTab(tab) {
  state.centerTab = tab;
  const titles = { general: '设置', env: '设置', behavior: '设置', feedback: '人民的意见', about: '关于' };
  const kickers = { general: 'WORKBENCH', env: 'WORKBENCH', behavior: 'WORKBENCH', feedback: 'FEEDBACK', about: 'ABOUT' };
  if ($('graphCenterTitle')) $('graphCenterTitle').textContent = titles[tab] || '设置';
  if ($('graphCenterKicker')) $('graphCenterKicker').textContent = kickers[tab] || 'WORKBENCH';
  qsa('#graphCenterTabs button').forEach((button) => {
    const active = button.dataset.tab === tab;
    button.classList.toggle('on', active);
    button.setAttribute('aria-selected', active ? 'true' : 'false');
  });
  qsa('.graph-center-pane').forEach((pane) => {
    pane.classList.toggle('hidden', pane.dataset.pane !== tab);
  });
  if (tab === 'feedback') {
    loadFeedbackMail();
    loadFeedbackMeta(false);
  } else if (tab === 'env') {
    updateCenterEnvironment();
  } else if (tab === 'behavior') {
    syncCenterControls();
  }
}

function openCenter(tab) {
  setCenterTab(tab || 'general');
  $('graphCenterLayer').classList.remove('hidden');
  syncCenterControls();
  $('graphCenterClose').focus();
}

function closeCenter() {
  if ($('graphCenterLayer')) $('graphCenterLayer').classList.add('hidden');
}

function behaviorSwitch(controlId, formField) {
  const input = $(controlId);
  if (!input) return;
  input.addEventListener('change', () => {
    if (state.building) {
      syncCenterControls();
      return;
    }
    state.model.form[formField] = input.checked;
    markDirty();
    if (formField === 'smoke' || formField === 'degrade' || formField === 'ascii_retry' || formField === 'python_hint') {
      queueFormSave();
    }
  });
}

function syncCenterControls() {
  if (!$('graphCenterTabs')) return;
  qsa('input[name="gBlockLabelMode"]').forEach((input) => {
    input.checked = input.value === (state.prefs.blockLabelMode || 'both');
  });
  if ($('gRawExtra') && document.activeElement !== $('gRawExtra')) {
    $('gRawExtra').value = rawExtraText();
  }
  if ($('gOptProgress')) $('gOptProgress').checked = !!state.catalog && state.model.selected.has('show-progress');
  if ($('gOptDownload')) $('gOptDownload').checked = !!state.catalog && state.model.selected.has('assume-yes-for-downloads');
  if ($('gOptSmoke')) $('gOptSmoke').checked = state.model.form.smoke !== false;
  if ($('gOptPythonHint')) $('gOptPythonHint').checked = state.model.form.python_hint !== false;
  if ($('gOptDegrade')) $('gOptDegrade').checked = state.model.form.degrade !== false;
  if ($('gOptAscii')) $('gOptAscii').checked = state.model.form.ascii_retry === true;
  if ($('gOptAutoSave')) $('gOptAutoSave').checked = state.prefs.autoSave !== false;
  if ($('gOptPresets')) $('gOptPresets').checked = state.prefs.presetsEnabled !== false;
  if ($('gFeedbackEnv')) {
    $('gFeedbackEnv').textContent = state.feedbackMeta && state.feedbackMeta.summary
      ? state.feedbackMeta.summary
      : '正在读取环境信息…';
  }
  if ($('gFeedbackPreviewHint')) {
    const data = state.feedbackMeta;
    if (!data) $('gFeedbackPreviewHint').textContent = '';
    else if (data.log_available) $('gFeedbackPreviewHint').textContent = '日志 ' + data.log_total + ' 行，保留 ' + data.log_kept + ' 行';
    else $('gFeedbackPreviewHint').textContent = '还没有打包日志';
  }
}

async function persistPreferences() {
  if (!bridge) return;
  try {
    await bridge.invoke('write_settings', {
      payload: {
        auto_save_last: state.prefs.autoSave !== false,
        presets: state.prefs.presetsEnabled !== false,
        python: state.prefs.pythonSetting || '',
        compiler: state.prefs.compilerSetting || '',
        block_label_mode: state.prefs.blockLabelMode || 'both',
      },
    });
    if (window.__nuitkaStandard && typeof window.__nuitkaStandard.refreshPrefs === 'function') {
      window.__nuitkaStandard.refreshPrefs();
    }
  } catch (error) {
    toast('设置没有保存上：' + String(error && error.message ? error.message : error));
  }
}

async function applyToolchainSetting() {
  if (state.building) {
    syncCenterControls();
    return;
  }
  state.prefs.pythonSetting = $('gPythonInput').value.trim();
  state.prefs.compilerSetting = $('gCompilerInput').value.trim();
  await persistPreferences();
  state.catalog = null;
  state.catalogPython = null;
  await loadEnvStatus();
  try {
    await ensureCatalog(true);
  } catch (error) {
    // ensureCatalog 已经把错误放进目录区
  }
  renderAll();
}

function bindCenterEvents() {
  $('graphCenterClose').addEventListener('click', closeCenter);
  $('graphCenterLayer').addEventListener('click', (event) => {
    if (event.target === $('graphCenterLayer')) closeCenter();
  });
  $('graphCenterTabs').addEventListener('click', (event) => {
    const button = event.target.closest('button[data-tab]');
    if (button) setCenterTab(button.dataset.tab);
  });

  qsa('input[name="gBlockLabelMode"]').forEach((input) => {
    input.addEventListener('change', async () => {
      if (!input.checked) return;
      state.prefs.blockLabelMode = input.value;
      renderPalette();
      renderCanvas();
      await persistPreferences();
    });
  });

  $('gSaveRawExtra').addEventListener('click', () => {
    if (!isEditable()) {
      toast('打包进行中，参数已锁定。');
      return;
    }
    if (!state.catalog) return;
    applyExtraText(state.model, state.catalog, $('gRawExtra').value);
    state.issues = validateModel(state.model, state.catalog);
    state.revision += 1;
    state.previewDirty = true;
    renderAll();
    queueFormSave();
    toast('附加参数已保存。认得出的参数已经变成积木。');
  });

  $('gBrowsePython').addEventListener('click', async () => {
    if (state.building) return;
    try {
      const picked = await bridge.invoke('pick_python', { title: '选择 Python 解释器' });
      if (!picked) return;
      $('gPythonInput').value = picked;
      await applyToolchainSetting();
    } catch (error) {
      toast('选择 Python 失败：' + String(error && error.message ? error.message : error));
    }
  });
  $('gBrowseCompiler').addEventListener('click', async () => {
    if (state.building) return;
    try {
      const picked = await bridge.invoke('pick_dir', { title: '选择编译器目录' });
      if (!picked) return;
      $('gCompilerInput').value = picked;
      await applyToolchainSetting();
    } catch (error) {
      toast('选择编译器失败：' + String(error && error.message ? error.message : error));
    }
  });
  $('gPythonInput').addEventListener('change', applyToolchainSetting);
  $('gCompilerInput').addEventListener('change', applyToolchainSetting);

  $('gRescanEnv').addEventListener('click', async () => {
    await loadEnvStatus();
    state.catalog = null;
    state.catalogPython = null;
    try {
      await ensureCatalog(true);
    } catch (error) {
      // 目录错误已经显示在左侧
    }
    renderAll();
    toast('环境状态和 Nuitka 参数已经重新检测。');
  });
  $('gEnvDetail').addEventListener('click', async () => {
    const box = $('gEnvReport');
    box.classList.remove('hidden');
    box.textContent = '正在扫描本机工具链…';
    try {
      const data = await bridge.invoke('scan');
      box.textContent = [
        'Python  ' + (data.python || '—'),
        'Nuitka  ' + (data.nuitka || '—'),
        '编译器  ' + (data.compilers || '—'),
        '编译自检 ' + (data.selfcheck || '—'),
        '推荐    ' + (data.recommendation || '—'),
      ].join('\n\n');
    } catch (error) {
      box.textContent = '扫描失败：' + String(error && error.message ? error.message : error);
    }
  });
  $('gEnvExportDiag').addEventListener('click', exportDiagnostics);

  behaviorSwitch('gOptSmoke', 'smoke');
  behaviorSwitch('gOptPythonHint', 'python_hint');
  behaviorSwitch('gOptDegrade', 'degrade');
  behaviorSwitch('gOptAscii', 'ascii_retry');
  $('gOptProgress').addEventListener('change', () => {
    if (state.building) {
      syncCenterControls();
      return;
    }
    const result = setOptionSelected(state.model, state.catalog, 'show-progress', $('gOptProgress').checked);
    if (!result.ok) toast(result.reason);
    afterSelectionChange(result.removed || []);
  });
  $('gOptDownload').addEventListener('change', () => {
    if (state.building) {
      syncCenterControls();
      return;
    }
    const result = setOptionSelected(state.model, state.catalog, 'assume-yes-for-downloads', $('gOptDownload').checked);
    if (!result.ok) toast(result.reason);
    afterSelectionChange(result.removed || []);
  });
  $('gOptAutoSave').addEventListener('change', async () => {
    state.prefs.autoSave = $('gOptAutoSave').checked;
    await persistPreferences();
  });
  $('gOpenFullSettings').addEventListener('click', () => switchToStandard('settings'));
  $('gOptPresets').addEventListener('change', async () => {
    state.prefs.presetsEnabled = $('gOptPresets').checked;
    await persistPreferences();
  });

  $('gPreviewFeedbackLog').addEventListener('click', showFeedbackPreview);
  $('gSendFeedback').addEventListener('click', sendFeedback);
  $('graphCenterTabs').addEventListener('keydown', (event) => {
    if (event.key !== 'Escape') return;
    closeCenter();
  });
  $('gOpenSite').addEventListener('click', async () => {
    try {
      await bridge.invoke('open_url', { url: 'https://www.nulnstudio.com/home' });
    } catch (error) {
      toast('打不开官网：' + String(error && error.message ? error.message : error));
    }
  });
}

/* ---------------- 反馈 ---------------- */

function feedbackError(message) {
  const box = $('gFeedbackError');
  box.textContent = message || '';
  box.classList.toggle('hidden', !message);
}

function loadFeedbackMail() {
  if ($('gFeedbackEmail') && !$('gFeedbackEmail').value) {
    try {
      const saved = localStorage.getItem(FEEDBACK_MAIL_KEY);
      if (saved) $('gFeedbackEmail').value = saved;
    } catch (error) {
      // 记不住邮箱不影响发信
    }
  }
}

async function loadFeedbackMeta(force) {
  if (!bridge) return null;
  if (state.feedbackMeta && !force) {
    updateCenterEnvironment();
    syncCenterControls();
    return state.feedbackMeta;
  }
  try {
    const data = await bridge.invoke('feedback_preview', {
      request: { script: state.model.form.script || '', out_dir: state.model.form.out_dir || '' },
    });
    state.feedbackMeta = data;
    state.feedbackMetaLoaded = true;
    syncCenterControls();
    return data;
  } catch (error) {
    if ($('gFeedbackEnv')) $('gFeedbackEnv').textContent = '环境信息读取失败';
    return null;
  }
}

function renderFeedbackPreview(data) {
  const parts = [];
  if ($('gOptFeedbackEnv').checked && data.environment) parts.push('【环境信息】\n' + data.environment);
  if (data.log_available) {
    parts.push('【打包日志（已脱敏）】\n' + (data.log || '（这次打包没有可用的日志行）'));
  } else {
    parts.push('【打包日志（已脱敏）】\n还没有打包日志，这次不会附带日志。');
  }
  $('gFeedbackPreview').textContent = parts.join('\n\n');
  $('gFeedbackPreview').classList.remove('hidden');
}

async function showFeedbackPreview() {
  if (!bridge) return;
  $('gFeedbackPreview').classList.remove('hidden');
  $('gFeedbackPreview').textContent = '正在读取并脱敏日志…';
  try {
    const data = await loadFeedbackMeta(true);
    if (data) renderFeedbackPreview(data);
  } catch (error) {
    $('gFeedbackPreview').textContent = '读取日志失败：' + String(error && error.message ? error.message : error);
  }
}

async function sendFeedback() {
  if (state.feedbackBusy || !bridge) return;
  feedbackError('');
  const content = $('gFeedbackText').value.trim();
  const email = $('gFeedbackEmail').value.trim();
  if (!content) {
    feedbackError('先写下您的需求，再点发送');
    $('gFeedbackText').focus();
    return;
  }
  if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) {
    feedbackError('请留一个能收到回信的邮箱');
    $('gFeedbackEmail').focus();
    return;
  }
  state.feedbackBusy = true;
  $('gSendFeedback').disabled = true;
  $('gFeedbackStatus').textContent = '正在整理并提交反馈…';
  try {
    const sent = await bridge.invoke('send_feedback', {
      request: {
        content,
        email,
        include_env: $('gOptFeedbackEnv').checked,
        include_log: $('gOptFeedbackLog').checked,
        script: state.model.form.script || '',
        out_dir: state.model.form.out_dir || '',
      },
    });
    try { localStorage.setItem(FEEDBACK_MAIL_KEY, email); } catch (error) { /* 忽略 */ }
    if (sent.delivered) {
      $('gFeedbackStatus').textContent = '已提交给 Nuln Studio，感谢反馈。';
      await graphAlert('同志您好！', '感谢您的反馈。如果您的反馈有效，我们将尽快解决您的诉求！\n回信会发到 ' + email + '。');
      $('gFeedbackText').value = '';
    } else {
      const detail = sent.detail ? '提交失败：' + sent.detail + '。' : '提交失败，可能是网络不通。';
      $('gFeedbackStatus').textContent = detail + '完整内容已存档：' + (sent.path || '') + '，也可以手动发邮件。';
      feedbackError('没能提交到反馈接口；完整内容已存档，可手动发到 ' + FEEDBACK_MAIL + '。');
    }
  } catch (error) {
    $('gFeedbackStatus').textContent = '反馈没发出去，详细信息见 nuitka-rs.log。';
    feedbackError(String(error && error.message ? error.message : error));
  } finally {
    state.feedbackBusy = false;
    $('gSendFeedback').disabled = false;
  }
}

/* ---------------- 打包 ---------------- */

function setBuildBadge(kind, text) {
  const badge = $('graphBuildBadge');
  if (!badge) return;
  badge.dataset.keep = '1';
  badge.className = 'graph-build-badge ' + kind;
  badge.textContent = text;
}

function updateBuildProgress() {
  $('gBuildBar').style.width = Math.max(0, Math.min(100, state.buildPercent || 0)) + '%';
  $('gBuildStage').textContent = state.buildStage || '正在准备…';
  const seconds = Math.max(0, Math.round((Date.now() - state.buildStartedAt) / 1000));
  $('gBuildTime').textContent = seconds + ' 秒';
}

function lockForBuild(active) {
  state.building = active;
  if (active) $('gBuildProgress').classList.remove('hidden');
  if (!active) clearInterval(state.buildTimer);
  updateWorkbench();
  renderCanvas();
  renderPalette();
}

function pickBuildFailureText(error) {
  if (!error) return '未知错误';
  if (typeof error === 'string') return error;
  return error.message || JSON.stringify(error);
}

async function checkCompressionBeforeBuild(form) {
  if (form.mode !== 'onefile') return true;
  let ready = true;
  try {
    ready = await bridge.invoke('compression_ready', { python: state.env.pythonPath });
  } catch (error) {
    ready = true;
  }
  if (ready) return true;
  const action = await openGraphModal(
    '单文件压缩组件缺失',
    '当前 Python 环境里没有 zstandard，Nuitka 会把整个 payload 不压缩直接塞进 exe，体积会大一倍以上。装一下大约 0.5 MB，之后所有单文件打包都能压。',
    [
      { label: '不压缩直接打包', value: 'skip' },
      { label: '装好再打包', value: 'install', kind: 'primary' },
    ],
  );
  if (action === null) return false;
  if (action === 'skip') return true;
  try {
    await bridge.invoke('install_compression', { python: state.env.pythonPath });
    return true;
  } catch (error) {
    await graphAlert('压缩组件没装上', pickBuildFailureText(error) + '\n再点一次打包可以选「不压缩直接打包」。');
    return false;
  }
}

async function confirmPythonHint() {
  if (state.model.form.python_hint === false) return true;
  const go = await graphConfirm(
    '关于 Python 环境',
    '请确认你的脚本在本地能够正常运行——Nuitka++ 只对打包流程负责，\n'
      + '不对脚本及项目本身的可运行性、完整性负责。\n\n'
      + '强烈建议使用非 Nuitka++ 自行下载的 Python。自带的那份只装了编译要用的东西，\n'
      + '脚本自己的第三方库一个也没有，用它打出来的 exe 很可能一启动就报缺库。\n\n'
      + '当前选择的 Python：\n' + (state.env.pythonPath || '（未选择）') + '\n\n'
      + '产物提示库缺失时，先回头看看这个 Python 环境够不够跑通你的脚本。',
    '忽略，继续打包',
    '再想想',
  );
  return go === true;
}

async function startBuild() {
  if (state.building || state.preflight) return;
  if (state.previewLoading) {
    toast('命令正在生成，稍等一下再开始打包。');
    return;
  }
  if (!state.env.ready) {
    await graphAlert('环境还没准备好', '请回到标准模式，在向导里点「准备环境」把 Python 和编译器装好。');
    return;
  }
  if (!state.model.form.script) {
    await graphAlert('还差一步', '先在工作台选一个要打包的 Python 脚本。');
    return;
  }
  if (!state.model.form.out_dir) {
    await graphAlert('还没选输出目录', '打包生成的 exe 需要一个地方存放。');
    return;
  }
  state.issues = validateModel(state.model, state.catalog);
  const errors = state.issues.filter((issue) => issue.level === 'error');
  if (errors.length) {
    await graphAlert('先解决参数冲突', errors.map((issue) => '· ' + issue.message).join('\n'));
    return;
  }

  state.preflight = true;
  try {
    const form = composeForm(state.model, state.catalog);
    if (!(await checkCompressionBeforeBuild(form))) return;
    if (!(await confirmPythonHint())) return;

    if (state.prefs.autoSave) {
      try {
        await bridge.invoke('write_form', { form });
      } catch (error) {
        // 存不上不影响打包
      }
    }

    // 开始打包是明确动作：拿最新参数刷新一次命令，之后才启动。平时拖动、改值不会自动重算。
    const previewOk = await refreshCommand({ silent: true });
    if (!previewOk) {
      await graphAlert('命令预览生成失败', state.previewError || '当前参数没能生成命令，打包没有开始。');
      return;
    }

    state.buildStartedAt = Date.now();
    state.buildPercent = 0;
    state.buildStage = '正在收集环境信息…';
    state.issues = validateModel(state.model, state.catalog);
    updateCommandPanel();

    state.preflight = false;
    lockForBuild(true);
    setBuildBadge('running', 'RUNNING');
    $('gCancelBuild').classList.remove('hidden');
    updateBuildProgress();
    state.buildTimer = setInterval(updateBuildProgress, 1000);
    const request = buildRequest(composeForm(state.model, state.catalog), state.env);

    try {
      const result = await bridge.invoke('start_build', { request });
      const notices = result.notices || [];
      if (result.ok) {
        state.buildPercent = 100;
        state.buildStage = '打包完成';
        setBuildBadge('done', 'DONE');
        clearInterval(state.buildTimer);
        lockForBuild(false);
        updateBuildProgress();
        const lines = ['用时 ' + result.seconds + ' 秒。'];
        if (result.escaped_to) lines.push('路径里有中文，这次在纯英文工作区编译，产物已经放回原输出目录。');
        if (notices.length) lines.push(notices.join('\n'));
        const choice = await graphAlert('打包完成', lines.join('\n'), [
          { label: '打开输出目录', value: 'open' },
          { label: '知道了', value: true, kind: 'primary' },
        ]);
        if (choice === 'open' && state.model.form.out_dir) {
          try {
            await bridge.invoke('open_path', { path: state.model.form.out_dir });
          } catch (error) {
            await graphAlert('打不开输出目录', String(error && error.message ? error.message : error));
          }
        }
      } else {
        state.buildStage = '打包失败';
        setBuildBadge('failed', 'FAILED');
        clearInterval(state.buildTimer);
        lockForBuild(false);
        updateBuildProgress();
        const detail = notices.length ? result.detail + '\n\n' + notices.join('\n') : result.detail;
        await graphAlert('打包失败', detail);
      }
    } catch (error) {
      state.buildStage = '打包失败';
      setBuildBadge('failed', 'FAILED');
      clearInterval(state.buildTimer);
      lockForBuild(false);
      updateBuildProgress();
      await graphAlert('打包失败', pickBuildFailureText(error));
    } finally {
      clearInterval(state.buildTimer);
      lockForBuild(false);
      updateBuildProgress();
    }
  } finally {
    state.preflight = false;
    if (!state.building) updateWorkbench();
  }
}

async function cancelBuild() {
  if (!state.building) return;
  state.buildStage = '正在取消…';
  updateBuildProgress();
  try {
    await bridge.invoke('cancel_build');
  } catch (error) {
    toast('取消失败：' + pickBuildFailureText(error));
  }
}

async function exportDiagnostics() {
  if (!bridge) return;
  try {
    const path = await bridge.invoke('export_diagnostics');
    toast('诊断快照已保存：' + path);
  } catch (error) {
    toast('导出诊断失败，详细信息见 nuitka-rs.log');
  }
}

function bindBuildEvents() {
  if (events) {
    events.listen('build-progress', (event) => {
      if (!state.building) return;
      const payload = event.payload || {};
      if (typeof payload.percent === 'number' && isFinite(payload.percent)) {
        state.buildPercent = Math.max(state.buildPercent, Math.max(0, Math.min(100, payload.percent)));
      }
      if (payload.stage) state.buildStage = payload.stage;
      updateBuildProgress();
    });
  }
}

/* ---------------- 标准模式互转 ---------------- */

async function writeFormNow() {
  if (!bridge || !state.prefs.autoSave) return;
  const form = composeForm(state.model, state.catalog);
  await bridge.invoke('write_form', { form });
}

function queueFormSave() {
  if (!bridge || !state.prefs.autoSave) return;
  clearTimeout(state.saveTimer);
  state.saveTimer = setTimeout(() => {
    state.saveTimer = null;
    writeFormNow().catch(() => {});
  }, 650);
}

async function switchToStandard(page) {
  if (state.building) {
    toast('打包进行中，参数已锁定；完成或取消后再切换。');
    return;
  }
  if (!bridge) return;
  const form = composeForm(state.model, state.catalog);
  if (state.prefs.autoSave) {
    try { await bridge.invoke('write_form', { form }); } catch (error) { /* 内存里的 form 仍会带过去 */ }
  }
  closeCenter();
  closeDocs();
  const api = window.__nuitkaStandard;
  if (api && typeof api.enterStandard === 'function') {
    await api.enterStandard(form, page === 'settings' ? 'settings' : 'config');
  } else {
    await graphAlert('切不过去', '标准模式控制器没有加载成功。');
  }
}

/* ---------------- 图形模式的提示框事件 ---------------- */

function bindGraphModalEvents() {
  $('graphModalLayer').addEventListener('click', (event) => {
    if (event.target === $('graphModalLayer')) finishGraphModal(null);
  });
}

function bindDocsEvents() {
  $('graphDocsClose').addEventListener('click', closeDocs);
  $('graphDocsDone').addEventListener('click', closeDocs);
  $('graphDocsLayer').addEventListener('click', (event) => {
    if (event.target === $('graphDocsLayer')) closeDocs();
  });
  $('graphDocsOfficial').addEventListener('click', async () => {
    const url = $('graphDocsOfficial').dataset.url;
    if (!url) return;
    try {
      await bridge.invoke('open_url', { url });
    } catch (error) {
      toast('打不开官方文档：' + String(error && error.message ? error.message : error));
    }
  });
}

document.addEventListener('keydown', (event) => {
  if (event.key !== 'Escape') return;
  if ($('graphDocsLayer') && !$('graphDocsLayer').classList.contains('hidden')) {
    event.preventDefault();
    closeDocs();
    return;
  }
  if ($('graphCenterLayer') && !$('graphCenterLayer').classList.contains('hidden')) {
    event.preventDefault();
    closeCenter();
    return;
  }
  if ($('graphModalLayer') && !$('graphModalLayer').classList.contains('hidden')) {
    event.preventDefault();
    finishGraphModal(null);
  }
});

bindEvents();
window.NuitkaGraph = {
  enterFromChooser,
  enterFromStandard,
  enterFromStandardNow: enterFromStandard,
};
