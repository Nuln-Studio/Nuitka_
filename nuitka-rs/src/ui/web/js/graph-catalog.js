// Nuitka 参数目录：内置中文目录 + 本机 `nuitka --help` 动态补全。
// 不联网抓官网；help 拿不到时退到内置目录，拿得到时以 help 决定当前版本认不认这个参数。

const EXCLUDED_FLAGS = new Set([
  '--help', '--version', '--help-plugins',
  // 这是 Nuitka++ 自己的工程入口，不是积木参数
  '--mode', '--main', '--project', '--output-dir',
  // 这些是“列清单然后退出”的动作，不适合作为打包参数
  '--plugin-list', '--list-package-data', '--list-distribution-metadata',
  '--list-package-dlls', '--list-package-exe',
  // 编译器由工作台的环境设置决定，避免和自动传入的 --msvc / --mingw64 打架
  '--clang', '--mingw64', '--zig', '--msvc',
]);

const SKIP_CATEGORIES = new Set([
  'macOS specific controls',
  'Linux specific controls',
]);

export const CATEGORY_ORDER = [
  '模式与输出', '单文件选项', '模块与包', '数据文件', 'Windows 资源', '版本信息',
  '插件', '插件选项', '编译与性能', '缓存', 'PGO', '警告与日志', '日志与报告',
  '运行后行为', '部署', '运行时', '调试与开发', 'Python 运行', '系统', '交叉编译', '其他',
];

const CATEGORY_MAP = {
  '': 'Python 运行',
  'Control the inclusion of modules and packages in result': '模块与包',
  'Control the following into imported modules': '模块与包',
  'Onefile options': '单文件选项',
  'Data files': '数据文件',
  'Metadata support': '数据文件',
  'DLL files': 'Windows 资源',
  'Control the warnings to be given by Nuitka': '警告与日志',
  'Immediate execution after compilation': '运行后行为',
  'Compilation choices': '编译与性能',
  'Output choices': '模式与输出',
  'Deployment control': '部署',
  'Environment control': '运行时',
  'Debug features': '调试与开发',
  'Nuitka Development features': '调试与开发',
  'Backend C compiler choice': '编译与性能',
  'Cache Control': '缓存',
  'PGO compilation choices': 'PGO',
  'Tracing features': '日志与报告',
  'General OS controls': '系统',
  'Windows specific controls': 'Windows 资源',
  'Binary Version Information': '版本信息',
  'Plugin control': '插件',
  'Cross compilation': '交叉编译',
};

export function mapCategory(raw) {
  if (!raw) return 'Python 运行';
  if (CATEGORY_MAP[raw]) return CATEGORY_MAP[raw];
  if (raw.startsWith('Plugin options')) return '插件选项';
  return '其他';
}

/**
 * 解析 `python -m nuitka --help`。
 * 顶层选项是 2 个空格缩进，分类后的选项是 4 个空格；描述继续缩进 24 个空格。
 */
export function parseHelp(text) {
  const lines = String(text || '').split(/\r?\n/);
  const entries = [];
  const categoryRe = /^  ([A-Za-z].*):\s*$/;
  const optionRe = /^ {2,4}(--[a-z0-9-]+)(?:=([^\s]+))?(?:\s{2,}(.*))?$/;
  let category = '';
  let index = 0;

  while (index < lines.length) {
    const line = lines[index];
    const categoryMatch = categoryRe.exec(line);
    if (categoryMatch) {
      category = categoryMatch[1].trim();
      index += 1;
      continue;
    }
    const optionMatch = optionRe.exec(line);
    if (!optionMatch) {
      index += 1;
      continue;
    }

    const flag = optionMatch[1];
    const metavar = optionMatch[2] || '';
    const descParts = optionMatch[3] ? [optionMatch[3].trim()] : [];
    index += 1;

    while (index < lines.length) {
      const next = lines[index];
      if (categoryRe.test(next) || optionRe.test(next)) break;
      if (/^ {24}\S/.test(next)) {
        descParts.push(next.trim());
        index += 1;
        continue;
      }
      if (!next.trim()) {
        let look = index + 1;
        while (look < lines.length && !lines[look].trim()) look += 1;
        if (look < lines.length && /^ {24}\S/.test(lines[look])) {
          index = look;
          continue;
        }
      }
      break;
    }

    entries.push({
      flag,
      metavar,
      category,
      desc: descParts.join(' ').trim(),
    });
  }
  return entries;
}

export async function loadCatalogSource() {
  const response = await fetch('js/data/nuitka-options.json');
  if (!response.ok) throw new Error('无法加载内置 Nuitka 参数目录；点击“刷新”或重试');
  return response.json();
}

function optionKeys(option) {
  const keys = new Set();
  if (option.flag && option.flag.startsWith('--') && !option.flag.includes('=')) keys.add(option.flag);
  if (option.helpFlag) keys.add(option.helpFlag);
  if (Array.isArray(option.aliasFlags)) option.aliasFlags.forEach((flag) => keys.add(flag));
  return Array.from(keys);
}

function baseFlag(flag) {
  return String(flag || '').split('=')[0];
}

function searchKeys(option) {
  const keys = new Set();
  for (const key of optionKeys(option)) keys.add(key);
  if (option.flag) keys.add(baseFlag(option.flag));
  if (option.helpFlag) keys.add(option.helpFlag);
  (option.aliasFlags || []).forEach((flag) => keys.add(flag));
  return Array.from(keys);
}

/**
 * 合并内置目录和帮助输出。
 * 返回对象里的 options 是全量（含当前版本不支持的，由 UI 决定是否显示）。
 */
export function buildCatalog(source, helpText) {
  const helpEntries = parseHelp(helpText || '');
  const helpAvailable = helpEntries.length > 0;
  const helpByFlag = new Map(helpEntries.map((entry) => [entry.flag, entry]));
  const consumed = new Set();
  const options = [];
  const sourceOptions = Array.isArray(source && source.options) ? source.options : [];
  const titles = (source && source.titles) || {};

  for (const raw of sourceOptions) {
    const keys = optionKeys(raw).filter((key) => helpByFlag.has(key));
    const helpEntry = keys.length ? helpByFlag.get(keys[0]) : null;
    keys.forEach((key) => consumed.add(key));
    const available = raw.always === true || !helpAvailable || Boolean(helpEntry);
    const valueKind = raw.valueKind || 'switch';
    const option = {
      ...raw,
      id: raw.id || raw.flag,
      flag: raw.flag,
      valueKind,
      available,
      source: 'builtin',
      uncurated: false,
      category: raw.cat || mapCategory(helpEntry && helpEntry.category),
      helpText: helpEntry ? helpEntry.desc : '',
      categoryRaw: helpEntry ? helpEntry.category : '',
      helpFlag: raw.helpFlag || null,
      aliases: raw.aliasFlags || [],
    };
    options.push(option);
  }

  helpEntries.forEach((entry, index) => {
    if (!entry.flag) return;
    if (EXCLUDED_FLAGS.has(entry.flag)) return;
    if (SKIP_CATEGORIES.has(entry.category)) return;
    if (consumed.has(entry.flag)) return;

    const info = titles[entry.flag];
    const hasChinese = Array.isArray(info) && info.length > 0;
    const title = hasChinese ? String(info[0]) : entry.flag;
    const desc = hasChinese && info[1]
      ? String(info[1])
      : (entry.desc || '这个参数来自本机 Nuitka 的 --help。');
    const repeatable = /can be given multiple times|specified multiple times|may be given multiple times/i.test(entry.desc || '');
    const valueKind = entry.metavar ? (repeatable ? 'list' : 'text') : 'switch';
    const option = {
      id: 'raw:' + entry.flag,
      flag: entry.flag,
      helpFlag: entry.flag,
      aliases: [],
      title,
      desc,
      cat: mapCategory(entry.category),
      category: mapCategory(entry.category),
      categoryRaw: entry.category,
      valueKind,
      bindKind: 'extra',
      helpText: entry.desc || '',
      defaultValue: '',
      available: true,
      source: 'help',
      uncurated: !hasChinese,
      always: false,
      requiresMode: entry.category === 'Onefile options' ? 'onefile' : '',
      conflicts: [],
      order: 1000 + index,
    };
    options.push(option);
  });

  const categoryIndex = new Map(CATEGORY_ORDER.map((name, index) => [name, index]));
  options.sort((a, b) => {
    const ac = categoryIndex.has(a.category) ? categoryIndex.get(a.category) : 999;
    const bc = categoryIndex.has(b.category) ? categoryIndex.get(b.category) : 999;
    if (ac !== bc) return ac - bc;
    const ao = Number.isFinite(Number(a.order)) ? Number(a.order) : 5000;
    const bo = Number.isFinite(Number(b.order)) ? Number(b.order) : 5000;
    return ao - bo;
  });

  const byId = new Map(options.map((option) => [option.id, option]));
  const byFlag = new Map();
  for (const option of options) {
    for (const key of searchKeys(option)) {
      if (!byFlag.has(key)) byFlag.set(key, []);
      const list = byFlag.get(key);
      if (!list.includes(option)) list.push(option);
    }
  }

  return {
    options,
    byId,
    byFlag,
    helpAvailable,
    meta: (source && source.meta) || {},
    categories: CATEGORY_ORDER.filter((name) => options.some((option) => option.category === name)),
  };
}

export function findOptionByFlag(catalog, flag) {
  return (catalog.byFlag.get(baseFlag(flag)) || []);
}

export function isOptionSearchMatch(option, query) {
  const needle = String(query || '').trim().toLowerCase();
  if (!needle) return true;
  const terms = needle.split(/\s+/).filter(Boolean);
  const haystack = [
    option.title,
    option.flag,
    option.helpFlag,
    ...(option.aliases || []),
    option.desc,
    option.helpText,
    option.category,
  ].join(' ').toLowerCase();
  return terms.every((term) => haystack.includes(term) || haystack.includes(term.replace(/^-+/, '')));
}

export function formatOptionFlag(option) {
  return option.flag || option.helpFlag || '';
}

export function shortFlag(flag) {
  return String(flag || '').replace(/^--?/, '');
}

/** 当前启用的 Nuitka 版本不支持但内置目录里有的参数数（用于设置里的说明）。 */
export function countUnavailable(catalog) {
  return catalog.options.filter((option) => option.available === false && option.source === 'builtin').length;
}
