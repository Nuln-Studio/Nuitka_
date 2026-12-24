//! 依赖闭包：用 Python 自己的 AST 扫描入口脚本与所有可达模块。
//!
//! 闭包只是删除候选的输入，不直接改文件。动态导入无法静态确定时**不删**
//! 相关候选，并把盲区写进 `dynamic_unresolved`。

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};

use super::atomic;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct ModuleInfo {
    /// source / extension / builtin / namespace / frozen
    pub kind: String,
    #[serde(default)]
    pub source: String,
    pub package: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Closure {
    pub schema: String,
    pub roots: Vec<String>,
    /// 模块名 → 来源信息。BTreeMap 保证 closure.json 顺序稳定，便于审计和 diff。
    pub modules: BTreeMap<String, ModuleInfo>,
    pub edges: BTreeMap<String, Vec<String>>,
    /// 字符串拼接、配置表驱动的动态导入点；出现任何一条时不按闭包做整包删除。
    pub dynamic_unresolved: Vec<String>,
    /// 其中来自应用/第三方源码的导入点（标准库内部动态加载不算）。
    #[serde(default)]
    pub dynamic_blocking: Vec<String>,
    /// 明确写了名字但当前解释器找不到的 import（不算动态盲区，但会列出）。
    pub unresolved_imports: Vec<String>,
}

impl Closure {
    pub(crate) fn contains(&self, module: &str) -> bool {
        self.modules.contains_key(module)
    }

    pub(crate) fn can_prune_by_closure(&self) -> bool {
        // 标准库内部的动态加载点（例如 encodings 按名字加载编码表）由永不触碰清单
        // 单独保护，不应该让所有第三方包都失去闭包裁剪资格。应用和第三方模块里的
        // 非字面量动态导入仍然一律阻断；静态扫描偶尔拖进来的构建工具链除外。
        self.dynamic_blocking
            .iter()
            .all(|item| is_build_only_dynamic(item))
    }

    /// 只把常见的纯可选链交给 Nuitka 的 `--nofollow-import-to`。
    /// 不认识的包不猜，避免“闭包没扫到但运行时明明要用”的误伤。
    pub(crate) fn suggested_nofollow(&self) -> Vec<String> {
        const OPTIONAL: &[&str] = &[
            "pytest",
            "_pytest",
            "setuptools",
            "pkg_resources",
            "distutils",
            "unittest",
            "pydoc",
            "idlelib",
            "ensurepip",
            "lib2to3",
            "tkinter",
            "_tkinter",
        ];
        OPTIONAL
            .iter()
            .filter(|name| !self.contains(name))
            .map(|name| (*name).to_string())
            .collect()
    }
}

fn is_build_only_dynamic(item: &str) -> bool {
    const BUILD_ONLY: &[&str] = &[
        "setuptools.",
        "pkg_resources.",
        "pip.",
        "wheel.",
        "test.",
        "distutils.",
    ];
    let origin = item.split(':').next().unwrap_or(item);
    BUILD_ONLY
        .iter()
        .any(|prefix| origin == prefix.trim_end_matches('.') || origin.starts_with(prefix))
}

#[derive(Debug, Serialize)]
struct GraphRequest<'a> {
    script: &'a str,
    include_packages: &'a [String],
    include_modules: &'a [String],
    plugin_roots: Vec<String>,
}

pub(crate) fn build_closure(
    python: &Path,
    script: &Path,
    include_packages: &[String],
    include_modules: &[String],
    plugins: &[String],
) -> Result<Closure, String> {
    let plugin_roots = plugin_roots(plugins);
    let request = GraphRequest {
        script: &script.to_string_lossy(),
        include_packages,
        include_modules,
        plugin_roots,
    };
    let payload =
        serde_json::to_vec(&request).map_err(|error| format!("编码闭包请求失败：{error}"))?;
    let mut child = crate::util::command(python)
        .args(["-X", "utf8", "-c", GRAPH_HELPER])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("启动 AST 扫描器失败：{error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(&payload)
            .map_err(|error| format!("把闭包请求交给 AST 扫描器失败：{error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("等待 AST 扫描器失败：{error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "AST 扫描器退出码 {:?}：{}",
            output.status.code(),
            stderr.trim()
        ));
    }
    serde_json::from_slice::<Closure>(&output.stdout)
        .map_err(|error| format!("解析 AST 扫描结果失败：{error}"))
}

/// 把闭包写到输出目录根部的 `closure.json`。
pub(crate) fn write_closure(out_dir: &Path, closure: &Closure) -> Result<PathBuf, String> {
    let path = out_dir.join("closure.json");
    atomic::write_json(&path, closure)?;
    Ok(path)
}

fn plugin_roots(plugins: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for plugin in plugins {
        let raw = plugin.trim();
        if raw.is_empty() {
            continue;
        }
        let lower = raw.to_ascii_lowercase();
        let mapped: &[&str] = match lower.as_str() {
            "pyside6" => &["PySide6"],
            "pyside2" => &["PySide2"],
            "pyqt6" => &["PyQt6"],
            "pyqt5" => &["PyQt5"],
            "tk-inter" | "tkinter" => &["tkinter"],
            "numpy" => &["numpy"],
            "scipy" => &["scipy"],
            "matplotlib" => &["matplotlib"],
            "pandas" => &["pandas"],
            "pytorch" | "torch" => &["torch"],
            "tensorflow" => &["tensorflow"],
            "transformers" => &["transformers"],
            "glfw" => &["glfw"],
            "dearpygui" => &["dearpygui"],
            _ => &[],
        };
        if mapped.is_empty() {
            // 有些插件名本身就是可导入模块（如 ssl、certifi）。
            if raw
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.')
            {
                out.push(raw.to_string());
            }
        } else {
            out.extend(mapped.iter().map(|name| (*name).to_string()));
        }
    }
    out.sort();
    out.dedup();
    out
}

const GRAPH_HELPER: &str = r#"
import ast, json, os, sys, sysconfig, tokenize
from collections import deque
from importlib.machinery import PathFinder

request = json.load(sys.stdin)
search_path = []
for entry in sys.path:
    if not entry:
        continue
    if os.path.isdir(entry) and entry not in search_path:
        search_path.append(entry)
script_dir = os.path.dirname(os.path.abspath(request['script']))
if os.path.isdir(script_dir) and script_dir not in search_path:
    search_path.insert(0, script_dir)

modules = {}
edges = {}
dynamic = []
blocking = []
unresolved = []
unresolved_seen = set()
limit = 20000
stdlib_dir = os.path.realpath(sysconfig.get_path('stdlib')).lower()

def is_stdlib_source(path):
    if not path:
        return False
    real = os.path.realpath(path).lower()
    inside = real == stdlib_dir or real.startswith(stdlib_dir + os.sep)
    return inside and 'site-packages' not in real and 'dist-packages' not in real

def mark_dynamic(text, source=None):
    dynamic.append(text)
    if source is None or not is_stdlib_source(source):
        blocking.append(text)

def find_spec(name):
    parts = name.split('.')
    locations = search_path
    spec = None
    for index, part in enumerate(parts):
        if not part or not part.isidentifier():
            return None
        full = '.'.join(parts[:index + 1])
        try:
            # 只传尾名，避免 PathFinder 为多级命名空间包查 sys.modules 时抛 KeyError。
            spec = PathFinder.find_spec(part, locations)
        except Exception:
            return None
        if spec is None:
            return None
        if index < len(parts) - 1:
            locations = list(spec.submodule_search_locations or [])
            if not locations:
                return None
    return spec

def info(name, spec):
    origin = getattr(spec, 'origin', None)
    locations = getattr(spec, 'submodule_search_locations', None)
    is_pkg = locations is not None
    if origin in (None, 'built-in', 'frozen'):
        kind = 'namespace' if origin is None and is_pkg else str(origin or 'namespace')
        source = ''
    else:
        source = os.path.abspath(str(origin))
        lower = source.lower()
        if lower.endswith(('.py', '.pyw')):
            kind = 'source'
        elif lower.endswith(('.pyd', '.dll', '.so', '.dylib')):
            kind = 'extension'
        else:
            kind = 'source'
    return {'kind': kind, 'source': source, 'package': bool(is_pkg)}

queue = deque()
seen = set()

def enqueue(name, spec=None, force=False, entry_source=None, entry_pkg=False):
    if not name or name in seen:
        return
    if len(seen) >= limit:
        note = f'模块数超过安全上限 {limit}，已停止展开'
        if note not in dynamic:
            mark_dynamic(note)
        return
    if entry_source is not None:
        seen.add(name)
        modules[name] = {'kind': 'source', 'source': os.path.abspath(entry_source), 'package': bool(entry_pkg)}
        queue.append((name, os.path.abspath(entry_source), bool(entry_pkg)))
        return
    if spec is None:
        spec = find_spec(name)
    if spec is None:
        if force and name not in unresolved_seen:
            unresolved_seen.add(name)
            unresolved.append(name)
        return
    seen.add(name)
    value = info(name, spec)
    modules[name] = value
    if value['kind'] == 'source' and value['source']:
        queue.append((name, value['source'], value['package']))

def ensure_ancestors(name):
    parts = name.split('.')
    for index in range(1, len(parts)):
        enqueue('.'.join(parts[:index]))

def add_import(name, force=True):
    if not name:
        return
    parts = name.split('.')
    for index in range(1, len(parts) + 1):
        full = '.'.join(parts[:index])
        enqueue(full, force=force and index == len(parts))

def resolve_relative(module, level, origin_module, is_package):
    if not level:
        return module or ''
    package = origin_module if is_package else origin_module.rpartition('.')[0]
    bits = package.split('.') if package else []
    if level > len(bits) + 1:
        return ''
    keep = len(bits) - (level - 1)
    base = '.'.join(bits[:keep])
    if module:
        return (base + '.' + module) if base else module
    return base

entry = os.path.abspath(request['script'])
enqueue('__main__', entry_source=entry)
roots = ['__main__']
for package in request.get('include_packages', []):
    name = package.strip()
    if name:
        roots.append(name)
        add_import(name, force=True)
for module in request.get('include_modules', []):
    name = module.strip()
    if name:
        roots.append(name)
        add_import(name, force=True)
for root in request.get('plugin_roots', []):
    roots.append(root)
    add_import(root, force=True)

count = 0
while queue:
    current, source, is_package = queue.popleft()
    count += 1
    if count > limit:
        mark_dynamic(f'扫描超过安全上限 {limit} 个模块')
        break
    targets = set()
    try:
        with tokenize.open(source) as handle:
            text = handle.read()
        tree = ast.parse(text, filename=source)
    except Exception as error:
        unresolved.append(f'{current}: 无法读取/解析源码：{type(error).__name__}: {error}')
        edges[current] = []
        continue
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            for alias in node.names:
                targets.add(alias.name)
        elif isinstance(node, ast.ImportFrom):
            base = resolve_relative(node.module or '', node.level or 0, current, is_package)
            if base:
                targets.add(base)
            for alias in node.names:
                if alias.name == '*':
                    continue
                child = (base + '.' + alias.name) if base else alias.name
                candidates = [child]
                if base and node.level:
                    candidates.append(base + '.' + alias.name)
                for candidate in candidates:
                    if find_spec(candidate) is not None:
                        targets.add(candidate)
                        break
        elif isinstance(node, ast.Call):
            func = node.func
            name = None
            if isinstance(func, ast.Name) and func.id in ('__import__', 'import_module'):
                name = func.id
            elif isinstance(func, ast.Attribute) and func.attr in ('import_module', '__import__'):
                name = func.attr
            if name is None or not node.args:
                continue
            first = node.args[0]
            literal = first.value if isinstance(first, ast.Constant) and isinstance(first.value, str) else None
            if literal is None:
                mark_dynamic(f'{current}:{getattr(node, "lineno", 0)} {name}（非字面量动态导入）', source)
                continue
            if literal.startswith('.'):
                package = ''
                if len(node.args) > 1:
                    second = node.args[1]
                    if isinstance(second, ast.Constant) and isinstance(second.value, str):
                        package = second.value
                    else:
                        mark_dynamic(f'{current}:{getattr(node, "lineno", 0)} {name}（相对导入的包名不是字面量）', source)
                        continue
                level = len(literal) - len(literal.lstrip('.'))
                target = resolve_relative(literal[level:], level, package, True)
            else:
                target = literal
            if target:
                targets.add(target)
    edges[current] = sorted(set(t for t in targets if t))
    for target in sorted(targets):
        if not target:
            continue
        add_import(target)

result = {
    'schema': 'nuitka-rs.forbidden.closure',
    'roots': sorted(set(roots)),
    'modules': dict(sorted(modules.items())),
    'edges': dict(sorted(edges.items())),
    'dynamic_unresolved': sorted(set(dynamic)),
    'dynamic_blocking': sorted(set(blocking)),
    'unresolved_imports': sorted(set(unresolved)),
}
json.dump(result, sys.stdout, ensure_ascii=False)
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closure_contains_only_reachable_modules_and_marks_dynamic_calls() {
        let dir = std::env::temp_dir().join(format!("nuitka-graph-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("helper.py"), "VALUE = 1\n").unwrap();
        let script = dir.join("main.py");
        std::fs::write(
            &script,
            "import helper\nimport importlib\nname = 'helper'\nimportlib.import_module(name)\n",
        )
        .unwrap();
        let python = PathBuf::from("python");
        if std::process::Command::new(&python)
            .arg("--version")
            .stdout(Stdio::null())
            .status()
            .is_err()
        {
            return;
        }
        let closure = build_closure(&python, &script, &[], &[], &[]).expect("闭包");
        assert!(closure.contains("__main__"));
        assert!(closure.contains("helper"), "{:?}", closure);
        assert!(!closure.dynamic_unresolved.is_empty());
        assert!(!closure.can_prune_by_closure());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
