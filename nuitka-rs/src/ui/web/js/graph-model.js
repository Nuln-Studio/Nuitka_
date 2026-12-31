// 图形模式的纯数据层：不碰 DOM、不调 Tauri，方便单独验证“标准表单 ⇄ 积木”的互转。

function splitArgs(text) {
  const tokens = [];
  let current = '';
  let inQuotes = false;
  let started = false;
  for (const ch of String(text || '')) {
    if (ch === '"') {
      inQuotes = !inQuotes;
      started = true;
    } else if (/\s/.test(ch) && !inQuotes) {
      if (started) {
        tokens.push(current);
        current = '';
        started = false;
      }
    } else {
      current += ch;
      started = true;
    }
  }
  if (started) tokens.push(current);
  return tokens;
}

export const DEFAULT_FORM = {
  script: '',
  out_dir: '',
  name: '',
  icon: '',
  mode: 'onefile',
  console: 'force',
  progress: true,
  download: true,
  smoke: true,
  python_hint: true,
  degrade: true,
  ascii_retry: false,
  extra: '',
  plugins: [],
  include_packages: [],
  include_modules: [],
  include_data_dirs: [],
  include_data_files: [],
  uac_admin: false,
  uac_uiaccess: false,
  company_name: '',
  product_name: '',
  file_version: '',
  product_version: '',
  copyright: '',
  jobs: 0,
  no_compression: false,
  lto: '',
};

const LIST_FIELDS = ['plugins', 'include_packages', 'include_modules', 'include_data_dirs', 'include_data_files'];

function textArray(value) {
  if (!Array.isArray(value)) return [];
  return value.map((item) => String(item)).filter((item) => item.trim() !== '');
}

/** 数值积木统一存成 '' 或 1..128 的整数；空值表示“选中了但还没填”。 */
export function normalizeNumberValue(value) {
  if (value === undefined || value === null || String(value).trim() === '') return '';
  const number = Number(value);
  if (!Number.isFinite(number) || number <= 0) return '';
  return Math.min(128, Math.floor(number));
}

export function normalizeForm(raw) {
  const form = { ...DEFAULT_FORM };
  const input = raw && typeof raw === 'object' ? raw : {};
  for (const key of Object.keys(DEFAULT_FORM)) {
    const fallback = DEFAULT_FORM[key];
    if (key === 'mode') {
      form.mode = input.mode === 'standalone' ? 'standalone' : 'onefile';
    } else if (key === 'console') {
      form.console = input.console === 'disable' ? 'disable' : 'force';
    } else if (Array.isArray(fallback)) {
      form[key] = textArray(input[key]);
    } else if (typeof fallback === 'boolean') {
      form[key] = input[key] === undefined ? fallback : input[key] === true;
    } else if (key === 'jobs') {
      const jobs = Number(input.jobs);
      form[key] = Number.isFinite(jobs) && jobs > 0 ? Math.min(128, Math.floor(jobs)) : 0;
    } else {
      form[key] = input[key] === undefined || input[key] === null ? fallback : String(input[key]);
    }
  }
  if (!['', 'yes', 'no'].includes(form.lto)) form.lto = '';
  return form;
}

export function createModel(form) {
  return {
    form: normalizeForm(form),
    selected: new Map(),
    order: [],
    rawExtraTokens: [],
  };
}

export function selectedOptionId(option) {
  return option ? option.id : '';
}

function baseName(path) {
  const parts = String(path || '').split(/[\\/]/);
  return parts[parts.length - 1] || '';
}

function defaultActivationValue(option, model) {
  if (option.bindKind === 'mode') return true;
  if (option.fixedValue !== undefined && option.valueKind === 'none') return true;
  switch (option.valueKind) {
    case 'switch':
      return true;
    case 'list':
      return Array.isArray(option.defaultValue) ? option.defaultValue.slice() : [];
    case 'number':
      return normalizeNumberValue(option.defaultValue === undefined || option.defaultValue === ''
        ? '4'
        : option.defaultValue);
    case 'choice':
      return option.defaultValue || (option.choices && option.choices[0]) || '';
    case 'text':
    case 'path': {
      if (option.field === 'name' && !option.defaultValue) {
        const stem = baseName(model.form.script).replace(/\.py$/i, '');
        return stem || 'app';
      }
      return option.defaultValue === undefined ? '' : String(option.defaultValue);
    }
    default:
      return true;
  }
}

function ensureGroups(model, catalog) {
  for (const group of ['mode', 'console']) {
    const members = catalog.options.filter((option) => option.group === group);
    if (!members.length) continue;
    const has = [...model.selected.keys()].some((id) => catalog.byId.get(id)?.group === group);
    if (!has) {
      const fallback = members.find((option) => option.always) || members[0];
      model.selected.set(fallback.id, true);
      if (!model.order.includes(fallback.id)) model.order.push(fallback.id);
    }
  }
}

function valueFromForm(option, form) {
  if (option.bindKind === 'mode') {
    return { active: form.mode === option.fixedValue, value: true };
  }
  if (option.fixedValue !== undefined && option.valueKind === 'none') {
    return { active: String(form[option.field]) === String(option.fixedValue), value: true };
  }
  const raw = form[option.field];
  switch (option.valueKind) {
    case 'switch':
      return { active: raw === true, value: true };
    case 'list': {
      const list = textArray(raw);
      return { active: list.length > 0, value: list };
    }
    case 'number': {
      const number = Number(raw);
      const normalized = normalizeNumberValue(raw);
      return { active: normalized !== '', value: normalized === '' ? 0 : normalized };
    }
    case 'choice':
      return { active: raw === 'yes' || raw === 'no', value: raw || '' };
    default: {
      const text = raw === undefined || raw === null ? '' : String(raw);
      return { active: text.trim() !== '', value: text };
    }
  }
}

function rawTokenCandidates(catalog, flag) {
  return (catalog.byFlag.get(flag) || []).filter((option) => option.available);
}

function requiresInlineValue(option) {
  if (option.fixedValue !== undefined && option.flag.includes('=')) return true;
  return !['none', 'switch'].includes(option.valueKind);
}

function acceptsBare(option) {
  if (option.fixedValue !== undefined && option.flag.includes('=')) return false;
  return option.valueKind === 'none' || option.valueKind === 'switch' || option.bindKind === 'mode';
}

function setParsedValue(model, catalog, option, value) {
  if (option.group) {
    const peers = [];
    for (const otherId of [...model.order]) {
      if (otherId === option.id) continue;
      const other = catalog.byId.get(otherId);
      if (other && other.group === option.group) {
        peers.push(otherId);
      }
    }
    removeWithDependents(model, catalog, peers);
  }

  if (option.valueKind === 'list') {
    const existing = model.selected.get(option.id);
    const list = Array.isArray(existing) ? existing.slice() : [];
    const pieces = Array.isArray(value) ? value : [value];
    for (const piece of pieces) {
      const text = String(piece);
      if (text !== '' && !list.includes(text)) list.push(text);
    }
    model.selected.set(option.id, list);
  } else if (option.valueKind === 'switch' || option.valueKind === 'none' || option.bindKind === 'mode') {
    model.selected.set(option.id, true);
  } else if (option.valueKind === 'number') {
    model.selected.set(option.id, normalizeNumberValue(value));
  } else {
    model.selected.set(option.id, value);
  }
  if (!model.order.includes(option.id)) model.order.push(option.id);

  // 从标准模式切进来时，extra 里可能同时有单文件专属参数和 --standalone；
  // 以显式模式为准，清掉已经不可能生效的积木，避免把无效组合继续传下去。
  if (option.group === 'mode') {
    const mode = option.fixedValue;
    const incompatible = [];
    for (const id of [...model.order]) {
      if (id === option.id) continue;
      const other = catalog.byId.get(id);
      if (other && other.requiresMode && other.requiresMode !== mode) {
        incompatible.push(id);
      }
    }
    removeWithDependents(model, catalog, incompatible);
  }
}

function dropIncompatibleModes(model, catalog) {
  const mode = currentMode(model, catalog);
  const incompatible = [];
  for (const id of [...model.order]) {
    const option = catalog.byId.get(id);
    if (option && option.requiresMode && option.requiresMode !== mode) {
      incompatible.push(id);
    }
  }
  // 被模式淘汰的积木如果还有依赖它的积木，也要一并递归摘掉，
  // 不能留下“必选条件已经不存在”的孤儿积木。
  if (incompatible.length) removeWithDependents(model, catalog, incompatible);
}

function parseTokenList(model, catalog, tokens) {
  const raw = [];
  let index = 0;
  while (index < tokens.length) {
    const token = tokens[index];
    index += 1;
    if (!token.startsWith('--')) {
      raw.push(token);
      continue;
    }

    const eq = token.indexOf('=');
    const flag = eq >= 0 ? token.slice(0, eq) : token;
    const inline = eq >= 0 ? token.slice(eq + 1) : null;
    const candidates = rawTokenCandidates(catalog, flag);
    if (!candidates.length) {
      raw.push(token);
      continue;
    }

    let picked = null;
    let parsedValue = null;

    if (inline !== null) {
      picked = candidates.find((option) => requiresInlineValue(option)
        && (option.fixedValue === undefined || option.fixedValue === inline));
      if (!picked) {
        raw.push(token);
        continue;
      }
      parsedValue = inline;
    } else {
      picked = candidates.find((option) => acceptsBare(option));
      if (!picked) {
        const next = index < tokens.length ? tokens[index] : null;
        if (next !== null && !next.startsWith('--')) {
          picked = candidates.find((option) => requiresInlineValue(option)
            && (option.fixedValue === undefined || option.fixedValue === next));
          if (picked) {
            parsedValue = next;
            index += 1;
          }
        }
      }
      if (!picked) {
        raw.push(token);
        continue;
      }
      if (parsedValue === null) parsedValue = true;
    }

    setParsedValue(model, catalog, picked, parsedValue);
  }
  return raw;
}

/** 把一整段标准模式的 extra 解析进模型：认得出来的成为积木，认不出的原样保留。 */
export function applyExtraText(model, catalog, text) {
  // 附加参数文本是这部分积木的唯一事实来源：先摘掉旧的 extra 积木再重解析，
  // 否则从文本里删掉的参数仍会作为已选积木留在搭建区里。
  const extraIds = [...model.order].filter((id) => {
    const option = catalog.byId.get(id);
    return option && option.bindKind === 'extra' && model.selected.has(id);
  });
  removeWithDependents(model, catalog, extraIds);
  const tokens = splitArgs(text || '');
  const raw = parseTokenList(model, catalog, tokens);
  model.rawExtraTokens = raw;
  return raw;
}

export function applyFormToModel(model, form, catalog) {
  model.form = normalizeForm(form);
  model.selected.clear();
  model.order = [];
  model.rawExtraTokens = [];

  for (const option of catalog.options) {
    if (option.bindKind === 'extra') continue;
    const checked = valueFromForm(option, model.form);
    if (checked.active) {
      model.selected.set(option.id, checked.value);
      model.order.push(option.id);
    }
  }
  ensureGroups(model, catalog);
  // 标准表单里可能留着“单目录模式 + 单文件禁压缩”这种组合（后端对单目录不会发这个参数）。
  // 图形模式把它当无效积木清掉，免得一进来就背着一个根本没生效的冲突。
  dropIncompatibleModes(model, catalog);
  if (model.form.extra) {
    applyExtraText(model, catalog, model.form.extra);
  }
  dropIncompatibleModes(model, catalog);
  return model;
}

function sameFormValue(left, right) {
  if (Array.isArray(left) || Array.isArray(right)) {
    if (!Array.isArray(left) || !Array.isArray(right) || left.length !== right.length) return false;
    return left.every((item, index) => String(item) === String(right[index]));
  }
  return left === right;
}

/**
 * 只同步表单里真正变化的字段：设置面板关闭时用它，图形模式独有的空值积木
 * 和搭建顺序不会因为一次无关的开关切换被清掉。
 */
export function applyFormChanges(model, form, catalog) {
  // model.form 是标准表单上一次同步过来的值，图形模式里的改值、删除积木不会回写它。
  // 设置面板打开时看到的是 composeForm 的结果，所以比较基准也必须是当前积木快照；
  // 否则“什么都没改就关掉设置”会被误判成表单变了，清空的路径甚至会被重新删掉。
  const previous = normalizeForm(composeForm(model, catalog));
  const next = normalizeForm(form);
  const changed = new Set(
    Object.keys(DEFAULT_FORM).filter((key) => !sameFormValue(previous[key], next[key]))
  );
  model.form = next;
  if (!changed.size) return [];

  for (const option of catalog.options) {
    if (option.bindKind === 'extra') continue;
    const key = option.bindKind === 'mode' ? 'mode' : option.field;
    if (!key || !changed.has(key)) continue;
    const checked = valueFromForm(option, next);
    if (checked.active) {
      const existing = model.selected.has(option.id);
      model.selected.set(option.id, checked.value);
      if (!existing) model.order.push(option.id);
    } else if (model.selected.has(option.id)) {
      removeWithDependents(model, catalog, [option.id]);
    }
  }
  if (changed.has('extra')) applyExtraText(model, catalog, next.extra);
  dropIncompatibleModes(model, catalog);
  return Array.from(changed);
}

function sanitizeList(value) {
  if (!Array.isArray(value)) return textArray(value);
  return value.map((item) => String(item)).filter((item) => item.trim() !== '');
}

export function composeExtra(model, catalog) {
  const tokens = model.rawExtraTokens.slice();
  for (const id of model.order) {
    const option = catalog.byId.get(id);
    if (!option || option.bindKind !== 'extra' || !model.selected.has(id)) continue;
    const value = model.selected.get(id);
    if (option.valueKind === 'switch') {
      tokens.push(option.flag);
      continue;
    }
    const values = option.valueKind === 'list'
      ? (Array.isArray(value) ? value : [value])
      : [value];
    for (const item of values) {
      const text = item === undefined || item === null ? '' : String(item).trim();
      if (text === '') continue;
      tokens.push(option.flag + '=' + text);
    }
  }
  return tokens.map((token) => (/\s/.test(token) ? '"' + token + '"' : token)).join(' ');
}

export function composeForm(model, catalog) {
  const form = { ...DEFAULT_FORM };
  form.script = model.form.script;
  form.out_dir = model.form.out_dir;
  form.smoke = model.form.smoke !== false;
  form.python_hint = model.form.python_hint !== false;
  form.degrade = model.form.degrade !== false;
  form.ascii_retry = model.form.ascii_retry === true;
  form.progress = false;
  // 「允许自动下载组件」是一个真实的可移除积木：缺省由表单的 download=true
  // 映射成已选积木；用户把它从搭建区删掉，就必须真的关掉，不能在合成时又强行打开。
  // （新工程的表单默认开着，所以首次进入仍然会带上这一块。）
  form.download = false;

  for (const id of model.order) {
    const option = catalog.byId.get(id);
    if (!option || !model.selected.has(id)) continue;
    const value = model.selected.get(id);
    if (option.bindKind === 'mode') {
      form.mode = option.fixedValue;
      continue;
    }
    if (option.bindKind !== 'form') continue;
    if (option.fixedValue !== undefined && option.valueKind === 'none') {
      form[option.field] = option.fixedValue;
      continue;
    }
    switch (option.valueKind) {
      case 'switch':
        form[option.field] = true;
        break;
      case 'list':
        form[option.field] = sanitizeList(value);
        break;
      case 'number': {
        const number = Number(value);
        form[option.field] = Number.isFinite(number) && number > 0 ? Math.min(128, Math.floor(number)) : 0;
        break;
      }
      case 'choice':
      case 'text':
      case 'path':
        form[option.field] = value === undefined || value === null ? '' : String(value).trim();
        break;
      default:
        break;
    }
  }
  form.extra = composeExtra(model, catalog);
  return form;
}

export function buildRequest(form, env) {
  return {
    python: env.pythonPath || '',
    script: form.script,
    out_dir: form.out_dir,
    name: form.name,
    icon: form.icon,
    onefile: form.mode === 'onefile',
    console: form.console === 'force',
    show_progress: form.progress === true,
    download: form.download === true,
    smoke: form.smoke !== false,
    degrade: form.degrade !== false,
    ascii_retry: form.ascii_retry === true,
    compiler: env.compilerKind || '',
    extra: form.extra || '',
    plugins: form.plugins || [],
    include_packages: form.include_packages || [],
    include_modules: form.include_modules || [],
    include_data_dirs: form.include_data_dirs || [],
    include_data_files: form.include_data_files || [],
    uac_admin: form.uac_admin === true,
    uac_uiaccess: form.uac_uiaccess === true,
    company_name: form.company_name || '',
    product_name: form.product_name || '',
    file_version: form.file_version || '',
    product_version: form.product_version || '',
    copyright: form.copyright || '',
    jobs: Number(form.jobs) > 0 ? Number(form.jobs) : 0,
    no_compression: form.no_compression === true,
    lto: form.lto === 'yes' || form.lto === 'no' ? form.lto : '',
    // 极端模式本次的目标：size / speed / balanced；没开就是空串。
    goal: form.goal || '',
  };
}

function currentMode(model, catalog) {
  for (const id of model.order) {
    const option = catalog.byId.get(id);
    if (option && option.group === 'mode' && model.selected.has(id)) return option.fixedValue;
  }
  return 'onefile';
}

/**
 * 左侧积木为什么不能选。switchable 表示它是同一个互斥组的另一个选项，
 * 点了会用“切换”的方式替换当前选中项，而不是真的不可用。
 */
export function blockedInfo(model, catalog, option) {
  if (!option) return { reason: '目录里找不到这个参数', switchable: false };
  if (model.selected.has(option.id)) return { reason: '', switchable: false };
  if (option.available === false) {
    return { reason: '当前 Nuitka 版本不支持此参数', switchable: false };
  }

  const mode = currentMode(model, catalog);
  if (option.requiresMode && option.requiresMode !== mode) {
    return {
      reason: '仅' + (option.requiresMode === 'onefile' ? '单文件' : '单目录') + '模式可用',
      switchable: false,
    };
  }

  // 互斥关系只要有一边声明就算。目录里可能出现只写在 A.conflicts 里、B 没回写的
  // 单向声明；只查 option.conflicts 会让“先选 A 再点 B”绕过拦截。
  const conflicts = [];
  for (const conflictId of option.conflicts || []) {
    if (model.selected.has(conflictId)) conflicts.push(conflictId);
  }
  for (const otherId of selectedIds(model)) {
    if (otherId === option.id || conflicts.includes(otherId)) continue;
    const other = catalog.byId.get(otherId);
    if (other && (other.conflicts || []).includes(option.id)) conflicts.push(otherId);
  }
  for (const otherId of selectedIds(model)) {
    if (otherId === option.id || conflicts.includes(otherId)) continue;
    const other = catalog.byId.get(otherId);
    if (option.group && other && other.group === option.group) conflicts.push(otherId);
  }
  if (conflicts.length) {
    const conflictId = conflicts[0];
    const selected = catalog.byId.get(conflictId);
    // 同组只可能是互斥的另一个选项；此时点击是切换，不是真的不可用。
    const sameGroup = option.group && selected && selected.group === option.group;
    return {
      reason: '与「' + (selected ? selected.title : conflictId) + '」互斥'
        + (sameGroup ? '，点击切换' : '，请先移除它'),
      switchable: !!sameGroup,
    };
  }

  for (const needId of option.requires || []) {
    if (!model.selected.has(needId)) {
      const needed = catalog.byId.get(needId);
      return { reason: '需要先启用「' + (needed ? needed.title : needId) + '」', switchable: false };
    }
  }
  return { reason: '', switchable: false };
}

function removeInternal(model, id) {
  model.selected.delete(id);
  model.order = model.order.filter((item) => item !== id);
}

/** 移除这些积木，并递归摘掉依赖它们的已选积木。 */
function removeWithDependents(model, catalog, ids) {
  const queue = Array.isArray(ids) ? ids.slice() : [ids];
  const removed = [];
  while (queue.length) {
    const id = queue.shift();
    if (!model.selected.has(id)) continue;
    removeInternal(model, id);
    removed.push(id);
    for (const otherId of [...model.order]) {
      const other = catalog.byId.get(otherId);
      if (other && (other.requires || []).includes(id)) queue.push(otherId);
    }
  }
  return removed;
}

export function activateOption(model, catalog, id) {
  const option = catalog.byId.get(id);
  if (!option) return { ok: false, reason: '目录里找不到这个参数', removed: [] };
  if (model.selected.has(id)) return { ok: true, focus: true, removed: [] };
  const blocked = blockedInfo(model, catalog, option);
  if (blocked.reason && !blocked.switchable) {
    return { ok: false, reason: blocked.reason, removed: [] };
  }

  const removed = [];
  if (option.group) {
    const peers = [];
    for (const otherId of [...model.order]) {
      if (otherId === id) continue;
      const other = catalog.byId.get(otherId);
      if (other && other.group === option.group) {
        peers.push(otherId);
      }
    }
    removed.push(...removeWithDependents(model, catalog, peers));
  }

  model.selected.set(id, defaultActivationValue(option, model));
  model.order.push(id);

  if (option.group === 'mode') {
    const incompatible = [];
    for (const otherId of [...model.order]) {
      if (otherId === id) continue;
      const other = catalog.byId.get(otherId);
      if (other && other.requiresMode && other.requiresMode !== option.fixedValue) {
        incompatible.push(otherId);
      }
    }
    removed.push(...removeWithDependents(model, catalog, incompatible));
  }

  return { ok: true, focus: false, removed };
}

export function removeOption(model, catalog, id) {
  const option = catalog.byId.get(id);
  if (!option || option.fixed || !model.selected.has(id)) return { ok: false, removed: [] };
  return { ok: true, removed: removeWithDependents(model, catalog, [id]) };
}

export function clearOptional(model, catalog) {
  const removed = [];
  for (const id of [...model.order]) {
    const option = catalog.byId.get(id);
    if (option && !option.fixed) {
      removeInternal(model, id);
      removed.push(id);
    }
  }
  return removed;
}

export function selectedIds(model) {
  return model.order.filter((id) => model.selected.has(id));
}

/**
 * 快照恢复后按保存的积木顺序重排。已经失效或重复的 id 忽略；
 * 新版目录新增、旧快照里没有的已选积木保持在末尾，仍能正常组成命令。
 */
export function restoreModelOrder(model, savedOrder) {
  const existing = [...new Set(model.order)];
  const active = new Set(existing);
  const ordered = [];
  for (const id of Array.isArray(savedOrder) ? savedOrder : []) {
    const text = String(id || '');
    if (active.has(text) && !ordered.includes(text)) ordered.push(text);
  }
  model.order = ordered.concat(existing.filter((id) => !ordered.includes(id)));
  return model.order;
}

/** 保存搭建区的完整事实：哪些积木被选中、各自的值，以及顺序。空字符串也必须保留。 */
export function captureGraphModel(model) {
  const blocks = [];
  for (const id of model.order) {
    if (!model.selected.has(id)) continue;
    blocks.push({ id, value: JSON.parse(JSON.stringify(model.selected.get(id))) });
  }
  return { order: blocks.map((block) => block.id), blocks };
}

function normalizedSavedValue(option, value, model) {
  if (value === undefined || value === null) return defaultActivationValue(option, model);
  switch (option.valueKind) {
    case 'switch':
    case 'none':
      return true;
    case 'list':
      return Array.isArray(value) ? value.map((item) => String(item)) : [];
    case 'number':
      // 空值是合法的“选中但还没填”：用户清空数值积木后保存，重开必须还是空的，
      // 不能因为 Number('') === 0 就悄悄回填成默认 4。
      return normalizeNumberValue(value);
    default:
      return String(value);
  }
}

/**
 * 恢复图形工程。
 * - v2：以完整积木值恢复，所以空的路径、空的可选参数和图形专有开关不会消失。
 * - v1：旧快照只有顺序；表单重建时漏掉的已知积木通过目录默认为“已选中但尚未填写”。
 * - 表单模式保存后 blocks 为空且不是 legacy：只排序表单能表达的积木，不凭空补回旧积木。
 */
export function restoreModelGraph(model, catalog, graph) {
  const saved = graph && typeof graph === 'object' ? graph : {};
  const blocks = Array.isArray(saved.blocks) ? saved.blocks : [];
  const order = Array.isArray(saved.order) ? saved.order : [];
  if (blocks.length) {
    const seen = new Set();
    model.selected.clear();
    model.order = [];
    for (const block of blocks) {
      const id = String((block && block.id) || '');
      const option = catalog.byId.get(id);
      if (!option || seen.has(id)) continue;
      seen.add(id);
      model.selected.set(id, normalizedSavedValue(option, block.value, model));
      model.order.push(id);
    }
    // 保存过完整积木时，块数组本身就是搭建顺序；order 只用于旧快照。
    return model.order;
  }
  if (saved.legacy === true) {
    for (const id of order) {
      if (model.selected.has(id)) continue;
      const option = catalog.byId.get(id);
      if (!option) continue;
      model.selected.set(id, defaultActivationValue(option, model));
      model.order.push(id);
    }
  }
  return restoreModelOrder(model, order);
}

/** 设置里的“显示编译进度/自动下载”是同一组参数开关的另一个入口。 */
export function setOptionSelected(model, catalog, id, want) {
  if (want) {
    if (!model.selected.has(id)) return activateOption(model, catalog, id);
    return { ok: true, focus: false, removed: [] };
  }
  const option = catalog.byId.get(id);
  if (!option || !model.selected.has(id)) return { ok: true, removed: [] };
  return removeOption(model, catalog, id);
}

export function valueIsEmpty(value) {
  if (Array.isArray(value)) return value.length === 0;
  return value === undefined || value === null || String(value).trim() === '';
}

export function validateModel(model, catalog) {
  const issues = [];
  const selected = selectedIds(model);
  for (const id of selected) {
    const option = catalog.byId.get(id);
    if (!option) continue;
    if (option.available === false) {
      issues.push({ level: 'error', id, message: '当前 Nuitka 版本不支持「' + option.title + '」' });
    }
    if (option.requiresMode && option.requiresMode !== currentMode(model, catalog)) {
      issues.push({ level: 'error', id, message: '「' + option.title + '」仅' + (option.requiresMode === 'onefile' ? '单文件' : '单目录') + '模式可用' });
    }
    for (const needId of option.requires || []) {
      if (!model.selected.has(needId)) {
        const needed = catalog.byId.get(needId);
        issues.push({ level: 'error', id, message: '「' + option.title + '」需要先启用「' + (needed ? needed.title : needId) + '」' });
      }
    }
    if (option.valueKind !== 'switch' && option.valueKind !== 'none' && valueIsEmpty(model.selected.get(id))) {
      issues.push({ level: 'warn', id, message: '「' + option.title + '」还没有填写参数值，暂时不会出现在命令里' });
    }
  }

  for (let i = 0; i < selected.length; i += 1) {
    for (let j = i + 1; j < selected.length; j += 1) {
      const a = catalog.byId.get(selected[i]);
      const b = catalog.byId.get(selected[j]);
      if (!a || !b) continue;
      if ((a.conflicts || []).includes(b.id) || (b.conflicts || []).includes(a.id)
        || (a.group && a.group === b.group)) {
        issues.push({ level: 'error', id: b.id, message: '「' + a.title + '」与「' + b.title + '」互斥' });
      }
    }
  }

  // 同一个问题去重，避免列表里出现两遍
  const seen = new Set();
  return issues.filter((issue) => {
    const key = issue.level + '|' + issue.id + '|' + issue.message;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

export function findConflictsForSelection(model, catalog, id) {
  const option = catalog.byId.get(id);
  if (!option) return [];
  return selectedIds(model).map((otherId) => catalog.byId.get(otherId)).filter((other) => {
    if (!other || other.id === id) return false;
    return (option.conflicts || []).includes(other.id) || (other.conflicts || []).includes(id)
      || (option.group && option.group === other.group);
  });
}
