//! 产物裁剪：体积归因、候选计划、备份、删除、去重与整档恢复。
//!
//! 这一层是唯一真正碰产物文件的地方。任何删除都必须带 `why`，并且永远跳过
//! 「永不触碰清单」以及仍被存活 PE 导入表引用的 DLL。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use super::extreme::{Goal, Profile};
use super::graph::Closure;
use super::report::{DedupEntry, DeletionEntry, DeletionManifest, VolumeAttribution};

static BACKUP_SERIAL: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct TargetDeclared {
    #[serde(default)]
    pub windows_min: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default = "default_encoding")]
    pub console_encoding: String,
    #[serde(default = "yes")]
    pub non_ascii_paths: bool,
    #[serde(default = "yes")]
    pub network: bool,
    #[serde(default = "yes")]
    pub bundled_certificates: bool,
}

fn yes() -> bool {
    true
}

fn default_encoding() -> String {
    "936".to_string()
}

impl Default for TargetDeclared {
    fn default() -> Self {
        Self {
            windows_min: String::new(),
            arch: String::new(),
            console_encoding: default_encoding(),
            non_ascii_paths: true,
            network: true,
            bundled_certificates: true,
        }
    }
}

pub(crate) fn read_target_declared(out_dir: &Path) -> Result<Option<TargetDeclared>, String> {
    let path = super::extreme::target_declared_path(out_dir);
    match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|error| format!("`forbidden.target.json` 格式错误：{error}")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("读取 `forbidden.target.json` 失败：{error}")),
    }
}

#[derive(Debug, Clone)]
struct FileNode {
    relative: String,
    path: PathBuf,
    bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Plan {
    pub schema: String,
    pub profile: String,
    pub goal: String,
    pub artifact: String,
    pub entries: Vec<DeletionEntry>,
    pub deduplicated: Vec<DedupEntry>,
    pub total_bytes: u64,
    pub notes: Vec<String>,
}

impl Plan {
    pub(crate) fn manifest(&self) -> DeletionManifest {
        DeletionManifest {
            schema: "nuitka-rs.forbidden.deletions".to_string(),
            artifact: self.artifact.clone(),
            profile: self.profile.clone(),
            entries: self.entries.clone(),
            total_bytes: self.total_bytes,
            deduplicated: self.deduplicated.clone(),
            notes: self.notes.clone(),
        }
    }
}

#[derive(Debug, Clone)]
struct Candidate {
    path: String,
    bytes: u64,
    why: String,
    risk: String,
    license: Option<String>,
    min_profile: Profile,
    zero_startup_safe: bool,
}

fn normalize_relative(path: &Path) -> String {
    path.components()
        .filter_map(|part| match part {
            std::path::Component::Normal(value) => Some(value.to_string_lossy().to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn walk_files(root: &Path) -> Result<Vec<FileNode>, String> {
    fn visit(root: &Path, dir: &Path, out: &mut Vec<FileNode>) -> Result<(), String> {
        let entries = fs::read_dir(dir)
            .map_err(|error| format!("读取目录 {} 失败：{error}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("读取目录项失败：{error}"))?;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path)
                .map_err(|error| format!("读取 {} 失败：{error}", path.display()))?;
            if metadata.is_dir() {
                visit(root, &path, out)?;
            } else {
                let relative = path.strip_prefix(root).unwrap_or(&path);
                out.push(FileNode {
                    relative: normalize_relative(relative),
                    path: path.clone(),
                    bytes: metadata.len(),
                });
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    if root.is_dir() {
        visit(root, root, &mut files)?;
        files.sort_by(|left, right| left.relative.cmp(&right.relative));
    }
    Ok(files)
}

pub(crate) fn list_files(target: &Path) -> Result<Vec<(String, u64)>, String> {
    if target.is_file() {
        let bytes = fs::metadata(target)
            .map_err(|error| format!("读取产物大小失败：{error}"))?
            .len();
        let name = target
            .file_name()
            .map(|item| item.to_string_lossy().to_string())
            .unwrap_or_default();
        return Ok(vec![(name, bytes)]);
    }
    Ok(walk_files(target)?
        .into_iter()
        .map(|file| (file.relative, file.bytes))
        .collect())
}

pub(crate) fn zero_length_files(target: &Path) -> Result<Vec<String>, String> {
    Ok(list_files(target)?
        .into_iter()
        .filter(|(_, bytes)| *bytes == 0)
        .map(|(relative, _)| relative)
        .collect())
}

pub(crate) fn volume_attribution(target: &Path) -> Result<VolumeAttribution, String> {
    if target.is_file() {
        let name = target
            .file_name()
            .map(|item| item.to_string_lossy().to_string())
            .unwrap_or_else(|| target.display().to_string());
        let bytes = fs::metadata(target)
            .map_err(|error| format!("读取产物大小失败：{error}"))?
            .len();
        return Ok(VolumeAttribution::from_files(
            target,
            "file",
            &[(name, bytes)],
        ));
    }
    let files = walk_files(target)?
        .into_iter()
        .map(|file| (file.relative, file.bytes))
        .collect::<Vec<_>>();
    Ok(VolumeAttribution::from_files(target, "directory", &files))
}

pub(crate) fn total_bytes(target: &Path) -> Result<u64, String> {
    if target.is_file() {
        return fs::metadata(target)
            .map(|item| item.len())
            .map_err(|error| format!("读取产物大小失败：{error}"));
    }
    Ok(walk_files(target)?.iter().map(|file| file.bytes).sum())
}

fn stem_lower(name: &str) -> String {
    name.split('.').next().unwrap_or(name).to_ascii_lowercase()
}

fn extension_lower(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|value| value.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn is_encodings_core(relative_lower: &str) -> bool {
    let Some(rest) = relative_lower.strip_prefix("encodings/") else {
        return false;
    };
    if rest.contains('/') {
        return false;
    }
    let stem = stem_lower(rest);
    matches!(
        stem.as_str(),
        "__init__" | "aliases" | "utf_8" | "utf_8_sig" | "latin_1" | "ascii"
    ) || stem.starts_with("utf_16")
        || stem.starts_with("utf_32")
}

fn is_never_touch(relative: &str, is_dir: bool) -> bool {
    let lower = relative.trim_end_matches('/').to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let top = lower.split('/').next().unwrap_or(&lower);
    let top_stem = stem_lower(top);
    if is_dir {
        if matches!(
            top_stem.as_str(),
            "_socket"
                | "codecs"
                | "io"
                | "abc"
                | "site"
                | "collections"
                | "functools"
                | "importlib"
        ) {
            return true;
        }
        if lower == "encodings" {
            return true;
        }
        return false;
    }
    if name.ends_with(".dll")
        && (name.starts_with("python")
            || name.starts_with("vcruntime140")
            || name == "ucrtbase.dll")
    {
        return true;
    }
    if name.ends_with(".exe") && !lower.contains('/') {
        return true;
    }
    if is_encodings_core(&lower) {
        return true;
    }
    if matches!(
        top_stem.as_str(),
        "_socket" | "codecs" | "io" | "abc" | "site" | "collections" | "functools" | "importlib"
    ) {
        return true;
    }
    if (lower.starts_with("forbidden") || lower == "closure.json") && lower.ends_with(".json") {
        return true;
    }
    false
}

fn prefix_bytes(files: &[FileNode], prefix: &str) -> u64 {
    files
        .iter()
        .filter(|file| file.relative == prefix || file.relative.starts_with(&format!("{prefix}/")))
        .map(|file| file.bytes)
        .sum()
}

fn covered_by_dir(entries: &BTreeMap<String, Candidate>, relative: &str) -> bool {
    let mut cursor = relative;
    while let Some((parent, _)) = cursor.rsplit_once('/') {
        if entries.contains_key(&format!("{parent}/")) {
            return true;
        }
        cursor = parent;
    }
    false
}

fn add_file(
    entries: &mut BTreeMap<String, Candidate>,
    files: &[FileNode],
    relative: &str,
    why: &str,
    risk: &str,
    min_profile: Profile,
    zero_startup_safe: bool,
) {
    if covered_by_dir(entries, relative) || entries.contains_key(relative) {
        return;
    }
    if is_never_touch(relative, false) {
        return;
    }
    let Some(file) = files.iter().find(|item| item.relative == relative) else {
        return;
    };
    let license = extract_license(files, relative);
    entries.insert(
        relative.to_string(),
        Candidate {
            path: relative.to_string(),
            bytes: file.bytes,
            why: why.to_string(),
            risk: risk.to_string(),
            license,
            min_profile,
            zero_startup_safe,
        },
    );
}

fn add_dir(
    entries: &mut BTreeMap<String, Candidate>,
    files: &[FileNode],
    relative: &str,
    why: &str,
    risk: &str,
    min_profile: Profile,
    zero_startup_safe: bool,
) -> bool {
    let lower = relative.to_ascii_lowercase();
    if is_never_touch(&format!("{lower}/"), true) {
        return false;
    }
    // 目录内只要含永不触碰的模块，就不整目录删；宁可少删。
    let prefix = format!("{relative}/");
    if files
        .iter()
        .any(|file| file.relative.starts_with(&prefix) && is_never_touch(&file.relative, false))
    {
        return false;
    }
    let bytes = prefix_bytes(files, relative);
    if bytes == 0 {
        return false;
    }
    // 更大的目录已经覆盖它。
    if covered_by_dir(entries, &format!("{relative}/")) {
        return false;
    }
    let key = format!("{relative}/");
    let children: Vec<String> = entries
        .keys()
        .filter(|key| key.starts_with(&format!("{relative}/")))
        .cloned()
        .collect();
    for child in children {
        entries.remove(&child);
    }
    let license = extract_license(files, relative);
    entries.insert(
        key.clone(),
        Candidate {
            path: key,
            bytes,
            why: why.to_string(),
            risk: risk.to_string(),
            license,
            min_profile,
            zero_startup_safe,
        },
    );
    true
}

fn extract_license(files: &[FileNode], relative: &str) -> Option<String> {
    let prefix = format!("{}/", relative.trim_end_matches('/'));
    let prefix_lower = prefix.to_ascii_lowercase();
    let metadata = files.iter().find(|file| {
        let rel = file.relative.to_ascii_lowercase();
        rel.ends_with(".dist-info/metadata")
            && rel.starts_with(&prefix_lower)
            && !rel[prefix_lower.len()..].contains('/')
    })?;
    let text = fs::read_to_string(&metadata.path).ok()?;
    let mut license = None;
    let mut classifier = None;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("License:") {
            let value = value.trim();
            if !value.is_empty() && !value.eq_ignore_ascii_case("UNKNOWN") {
                license = Some(value.to_string());
            }
        }
        if let Some(value) = line.strip_prefix("Classifier: License ::")
            && classifier.is_none()
        {
            classifier = value
                .rsplit("::")
                .next()
                .map(|item| item.trim().to_string());
        }
    }
    // 走到这里说明确实命中了 dist-info/METADATA；即使上游没写许可证，也要在
    // 审计里留下「这个组件的元数据被删了」，不能静默当成无风险文件。
    Some(
        license
            .or(classifier)
            .unwrap_or_else(|| "未声明许可证".to_string()),
    )
}

fn module_name_from_relative(relative: &str) -> Option<String> {
    let extension = extension_lower(relative);
    if !matches!(extension.as_str(), "py" | "pyc" | "pyd") {
        return None;
    }
    // Python 模块名区分大小写，包目录也可能带大写（PyQt6、PIL 等），不能整体转小写。
    let mut parts: Vec<String> = relative.split('/').map(|part| part.to_string()).collect();
    let file = parts.pop()?;
    let stem = file.split('.').next().unwrap_or(&file);
    if stem.eq_ignore_ascii_case("__init__") {
        // 包目录自身就是模块名。
    } else {
        parts.push(stem.to_string());
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("."))
}

fn closure_contains(closure: Option<&Closure>, name: &str) -> bool {
    closure.is_some_and(|value| value.contains(name))
}

pub(crate) fn build_plan(
    target: &Path,
    profile: Profile,
    goal: Goal,
    closure: Option<&Closure>,
    declared: Option<&TargetDeclared>,
) -> Result<Plan, String> {
    let mut notes = Vec::new();
    if target.is_file() {
        notes
            .push("单文件产物是封闭二进制，构建后文件裁剪不适用；仅编译期参数可生效。".to_string());
        return Ok(Plan {
            schema: "nuitka-rs.forbidden.prune-plan".to_string(),
            profile: profile.as_str().to_string(),
            goal: goal.as_str().to_string(),
            artifact: target.display().to_string(),
            entries: Vec::new(),
            deduplicated: Vec::new(),
            total_bytes: 0,
            notes,
        });
    }
    if profile == Profile::Bespoke && declared.is_none() {
        return Err("bespoke 档没有 `forbidden.target.json` 环境声明".to_string());
    }
    let files = walk_files(target)?;
    let mut entries: BTreeMap<String, Candidate> = BTreeMap::new();
    let speed = goal == Goal::Speed;

    // ---- safe：构建元数据与测试/文档目录 ----
    for file in &files {
        let lower = file.relative.to_ascii_lowercase();
        let extension = extension_lower(&lower);
        let name = lower.rsplit('/').next().unwrap_or(&lower);
        if matches!(
            extension.as_str(),
            "pyi" | "h" | "lib" | "exp" | "pdb" | "iobj" | "ipdb"
        ) {
            // include/**.h 和任意位置的类型存根/调试符号；不把 .lib 当 Python 模块。
            add_file(
                &mut entries,
                &files,
                &file.relative,
                "build_metadata",
                "low",
                Profile::Safe,
                true,
            );
        } else if name == "metadata" && lower.contains(".dist-info/") {
            // 由下面的 dist-info 目录整块处理，避免重复条目。
        }
    }

    let mut test_dirs = BTreeSet::new();
    for file in &files {
        let parts: Vec<&str> = file.relative.split('/').collect();
        if parts.len() < 2 {
            continue;
        }
        // 只把目录部分作为候选，最后一个路径片段是文件名。
        for depth in 1..parts.len() {
            let component = parts[depth - 1].to_ascii_lowercase();
            let top = parts[0].to_ascii_lowercase();
            let is_test = component == "test" || component == "tests";
            let is_stdlib_doc = depth == 1
                && matches!(
                    top.as_str(),
                    "unittest" | "pydoc_data" | "idlelib" | "ensurepip" | "distutils"
                );
            if is_test || is_stdlib_doc {
                test_dirs.insert(parts[..depth].join("/"));
            }
        }
    }
    // 浅层优先：整个 top-level tests 覆盖子目录。
    let mut sorted_dirs: Vec<String> = test_dirs.into_iter().collect();
    sorted_dirs.sort_by_key(|item| (item.matches('/').count(), item.clone()));
    for dir in sorted_dirs {
        add_dir(
            &mut entries,
            &files,
            &dir,
            "closure_criterion",
            "low",
            Profile::Safe,
            true,
        );
    }

    if profile >= Profile::Aggressive {
        // dist-info 是运行时 importlib.metadata 会读的元数据，能力门禁会过全量 import。
        let mut metadata_dirs = BTreeSet::new();
        for file in &files {
            let mut path = Vec::new();
            for part in file.relative.split('/') {
                path.push(part);
                if part.to_ascii_lowercase().ends_with(".dist-info") {
                    metadata_dirs.insert(path.join("/"));
                    break;
                }
            }
        }
        let mut dirs: Vec<String> = metadata_dirs.into_iter().collect();
        dirs.sort_by_key(|item| (item.matches('/').count(), item.clone()));
        for dir in dirs {
            add_dir(
                &mut entries,
                &files,
                &dir,
                "build_metadata",
                "metadata_api",
                Profile::Aggressive,
                true,
            );
        }
    }

    // ---- aggressive：闭包包名兜底与 tk/ssl/sqlite 清理 ----
    if profile >= Profile::Aggressive && !speed {
        for file in &files {
            let lower = file.relative.to_ascii_lowercase();
            let name = lower.rsplit('/').next().unwrap_or(&lower);
            let stem = stem_lower(name);
            let top = lower.split('/').next().unwrap_or(&lower);
            let top_stem = stem_lower(top);
            let (hit, module) = if stem == "_tkinter" || top_stem == "tkinter" {
                (true, "tkinter")
            } else if stem == "_ssl" || stem == "_hashlib" {
                (true, "ssl")
            } else if stem == "_sqlite3" || top_stem == "sqlite3" {
                (true, "sqlite3")
            } else if (name.starts_with("libssl-") || name.starts_with("libcrypto-"))
                && name.ends_with(".dll")
            {
                (true, "ssl")
            } else {
                (false, "")
            };
            if !hit || closure_contains(closure, module) {
                continue;
            }
            if lower.starts_with("tcl/")
                || lower.starts_with("tk/")
                || lower.starts_with("sqlite3/")
            {
                let dir = lower.split('/').next().unwrap_or(&lower).to_string();
                add_dir(
                    &mut entries,
                    &files,
                    &dir,
                    "package_not_in_closure",
                    "medium",
                    Profile::Aggressive,
                    false,
                );
            } else {
                add_file(
                    &mut entries,
                    &files,
                    &file.relative,
                    "package_not_in_closure",
                    "medium",
                    Profile::Aggressive,
                    false,
                );
            }
        }
    }

    // ---- aggressive：按依赖闭包删整包/子包/C 扩展 ----
    if profile >= Profile::Aggressive
        && !speed
        && let Some(closure) = closure
    {
        if closure.can_prune_by_closure() {
            // 整包：产物内有 Python 模块，但根包不在闭包。
            let mut top_dirs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            for file in &files {
                if let Some(module) = module_name_from_relative(&file.relative) {
                    let top = module.split('.').next().unwrap_or(&module).to_string();
                    top_dirs.entry(top).or_default().insert(module);
                }
            }
            for (top, modules) in &top_dirs {
                if modules.iter().any(|module| closure.contains(module)) {
                    continue;
                }
                if !files
                    .iter()
                    .any(|file| file.relative.starts_with(&format!("{top}/")))
                {
                    continue;
                }
                add_dir(
                    &mut entries,
                    &files,
                    top,
                    "package_not_in_closure",
                    "medium",
                    Profile::Aggressive,
                    false,
                );
            }
            // 子包：浅层 __init__ 对应的目录。
            let mut init_dirs: Vec<(usize, String)> = Vec::new();
            for file in &files {
                if let Some((dir, name)) = file.relative.rsplit_once('/')
                    && matches!(extension_lower(&file.relative).as_str(), "py" | "pyc" | "pyd")
                    && stem_lower(name) == "__init__"
                    && dir.contains('/')
                {
                    init_dirs.push((dir.matches('/').count(), dir.to_string()));
                }
            }
            init_dirs.sort();
            init_dirs.dedup();
            for (_, dir) in init_dirs {
                // 已经被删除/覆盖的目录不再加。
                if entries.contains_key(&format!("{dir}/")) || entries.contains_key(&dir) {
                    continue;
                }
                let prefix = format!("{dir}/");
                let modules: Vec<String> = files
                    .iter()
                    .filter(|file| file.relative.to_ascii_lowercase().starts_with(&prefix))
                    .filter_map(|file| module_name_from_relative(&file.relative))
                    .collect();
                if modules.is_empty() {
                    continue;
                }
                if modules.iter().any(|module| closure.contains(module)) {
                    continue;
                }
                add_dir(
                    &mut entries,
                    &files,
                    &dir,
                    "subpackage_not_in_closure",
                    "medium",
                    Profile::Aggressive,
                    false,
                );
            }
            // 单 C 扩展：同名 .pyd 不在闭包。
            for file in &files {
                if extension_lower(&file.relative) != "pyd" {
                    continue;
                }
                let Some(module) = module_name_from_relative(&file.relative) else {
                    continue;
                };
                if closure.contains(&module) {
                    continue;
                }
                add_file(
                    &mut entries,
                    &files,
                    &file.relative,
                    "module_not_in_closure",
                    "medium",
                    Profile::Aggressive,
                    false,
                );
            }
        } else {
            notes.push(format!(
                "闭包存在 {} 个无法静态解析的动态导入点，本次跳过整包/子包裁剪。",
                closure.dynamic_unresolved.len()
            ));
        }
    }

    // ---- extreme：未触达顶层 DLL、Qt 翻译、资源去重 ----
    if profile >= Profile::Extreme && !speed {
        // 保守：只碰顶层的随包 DLL；包目录内的 Qt 插件、backend 一律不猜。
        for file in &files {
            let lower = file.relative.to_ascii_lowercase();
            if lower.contains('/') || extension_lower(&lower) != "dll" {
                continue;
            }
            if is_never_touch(&lower, false) {
                continue;
            }
            add_file(
                &mut entries,
                &files,
                &file.relative,
                "dll_not_referenced_by_remaining_pe",
                "high",
                Profile::Extreme,
                false,
            );
        }
        for file in &files {
            let lower = file.relative.to_ascii_lowercase();
            if !lower.ends_with(".qm") || !lower.contains("/translations/") {
                continue;
            }
            let name = lower.rsplit('/').next().unwrap_or(&lower);
            let keep = name.contains("zh_cn")
                || name.contains("zh_tw")
                || name.contains("_en_")
                || name.contains("_en.")
                || name.starts_with("qt_zh")
                || name.starts_with("qtbase_en");
            if !keep {
                add_file(
                    &mut entries,
                    &files,
                    &file.relative,
                    "qt_translation_not_in_target_locale",
                    "high",
                    Profile::Extreme,
                    true,
                );
            }
        }
    }

    // ---- bespoke：只按用户显式声明删 ----
    if profile == Profile::Bespoke
        && let Some(declared) = declared
    {
        if !declared.non_ascii_paths {
            for file in &files {
                let lower = file.relative.to_ascii_lowercase();
                if !lower.starts_with("encodings/") || lower.matches('/').count() != 1 {
                    continue;
                }
                let stem = stem_lower(lower.rsplit('/').next().unwrap_or(&lower));
                let keep_core = matches!(
                    stem.as_str(),
                    "__init__" | "aliases" | "utf_8" | "utf_8_sig" | "latin_1" | "ascii" | "mbcs"
                ) || stem.starts_with("utf_16")
                    || stem.starts_with("utf_32");
                let keep_console = matches!(stem.as_str(), "cp936" | "gbk" | "gb2312")
                    && declared.console_encoding == "936";
                if keep_core || keep_console {
                    continue;
                }
                add_file(
                    &mut entries,
                    &files,
                    &file.relative,
                    "environment_declaration",
                    "high",
                    Profile::Bespoke,
                    false,
                );
            }
        }
        if !declared.network {
            for file in &files {
                let lower = file.relative.to_ascii_lowercase();
                let name = lower.rsplit('/').next().unwrap_or(&lower);
                let stem = stem_lower(name);
                let delete = stem == "_ssl"
                    || stem == "_hashlib"
                    || (name.starts_with("libssl-") && name.ends_with(".dll"))
                    || (name.starts_with("libcrypto-") && name.ends_with(".dll"));
                if delete {
                    add_file(
                        &mut entries,
                        &files,
                        &file.relative,
                        "environment_declaration",
                        "high",
                        Profile::Bespoke,
                        false,
                    );
                }
            }
        }
        if !declared.bundled_certificates || !declared.network {
            for file in &files {
                let lower = file.relative.to_ascii_lowercase();
                if lower.ends_with("certifi/cacert.pem") {
                    add_file(
                        &mut entries,
                        &files,
                        &file.relative,
                        "environment_declaration",
                        "high",
                        Profile::Bespoke,
                        false,
                    );
                }
            }
        }
    }

    // 按档位/目标决策，最后补齐目录总字节与 PE 依赖保护。
    let mut selected: Vec<Candidate> = entries
        .into_values()
        .filter(|item| item.min_profile <= profile)
        .filter(|item| !speed || item.zero_startup_safe)
        .collect();
    selected.sort_by(|left, right| left.path.cmp(&right.path));
    protect_referenced_dlls(target, &files, &mut selected);

    let mut manifest_entries: Vec<DeletionEntry> = Vec::new();
    for item in &selected {
        manifest_entries.push(DeletionEntry {
            path: item.path.clone(),
            bytes: item.bytes,
            why: item.why.clone(),
            risk: item.risk.clone(),
            license: item.license.clone(),
        });
    }

    // 静态资源去重：只处理未删除、>=4KB 的已知静态格式；极不常见的格式宁可不去重。
    let mut dedup = Vec::new();
    if profile >= Profile::Extreme && !speed {
        let covered = |relative: &str| {
            manifest_entries.iter().any(|entry| {
                entry.path == relative
                    || entry.path.ends_with('/') && relative.starts_with(&entry.path)
            })
        };
        let static_extensions = [
            "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico", "ttf", "otf", "woff",
            "woff2", "mp3", "ogg", "wav", "qm", "zip",
        ];
        let mut groups: BTreeMap<String, Vec<&FileNode>> = BTreeMap::new();
        for file in &files {
            if file.bytes < 4096
                || covered(&file.relative)
                || is_never_touch(&file.relative, false)
                || !static_extensions.contains(&extension_lower(&file.relative).as_str())
            {
                continue;
            }
            if let Ok(bytes) = fs::read(&file.path) {
                let digest = super::extreme::sha256_hex(&bytes);
                groups.entry(digest).or_default().push(file);
            }
        }
        for files in groups.values() {
            if files.len() < 2 {
                continue;
            }
            let first = files[0];
            for duplicate in &files[1..] {
                dedup.push(DedupEntry {
                    path: duplicate.relative.clone(),
                    linked_to: first.relative.clone(),
                    bytes_saved: duplicate.bytes,
                });
            }
        }
    }

    let total_bytes = manifest_entries.iter().map(|entry| entry.bytes).sum();
    Ok(Plan {
        schema: "nuitka-rs.forbidden.prune-plan".to_string(),
        profile: profile.as_str().to_string(),
        goal: goal.as_str().to_string(),
        artifact: target.display().to_string(),
        entries: manifest_entries,
        deduplicated: dedup,
        total_bytes,
        notes,
    })
}

fn protect_referenced_dlls(target: &Path, files: &[FileNode], entries: &mut Vec<Candidate>) {
    let deleted = |relative: &str| {
        entries.iter().any(|entry| {
            entry.path == relative
                || (entry.path.ends_with('/') && relative.starts_with(&entry.path))
        })
    };
    let mut referenced: BTreeSet<String> = BTreeSet::new();
    // 先看所有不会被删除的 PE，再迭代保护被引用的随包 DLL，直到收敛。
    let mut scan: Vec<PathBuf> = files
        .iter()
        .filter(|file| {
            !deleted(&file.relative)
                && matches!(
                    extension_lower(&file.relative).as_str(),
                    "exe" | "dll" | "pyd"
                )
        })
        .map(|file| file.path.clone())
        .collect();
    let mut scanned: BTreeSet<PathBuf> = BTreeSet::new();
    while let Some(path) = scan.pop() {
        if !scanned.insert(path.clone()) {
            continue;
        }
        let Ok(imports) = pe_imports(&path) else {
            continue;
        };
        for name in imports {
            let lower = name.to_ascii_lowercase();
            if !referenced.insert(lower.clone()) {
                continue;
            }
            for file in files {
                if file
                    .path
                    .file_name()
                    .is_some_and(|value| value.to_string_lossy().eq_ignore_ascii_case(&name))
                    && !scanned.contains(&file.path)
                {
                    scan.push(file.path.clone());
                }
            }
        }
    }
    entries.retain(|entry| {
        if entry.path.ends_with('/') {
            // 只要目录里有一个 DLL 被存活的 PE 引用，就不能整目录删除；
            // 宁可这一档少裁，也不能让「永不触碰」被整目录操作绕过。
            return !files.iter().any(|file| {
                file.relative.starts_with(&entry.path)
                    && extension_lower(&file.relative) == "dll"
                    && referenced.contains(
                        &file
                            .relative
                            .rsplit('/')
                            .next()
                            .unwrap_or(&file.relative)
                            .to_ascii_lowercase(),
                    )
            });
        }
        let name = entry
            .path
            .rsplit('/')
            .next()
            .unwrap_or(&entry.path)
            .to_ascii_lowercase();
        !(name.ends_with(".dll") && referenced.contains(&name))
    });
    let _ = target;
}

/// 读取 PE（exe/dll/pyd）导入表里的 DLL 名字。解析失败时返回错误，调用方会保留 DLL。
pub(crate) fn pe_imports(path: &Path) -> Result<Vec<String>, String> {
    let mut file = fs::File::open(path).map_err(|error| format!("打开 PE 失败：{error}"))?;
    let mut data = Vec::new();
    file.read_to_end(&mut data)
        .map_err(|error| format!("读取 PE 失败：{error}"))?;
    pe_imports_from_bytes(&data)
}

fn read_u16(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn read_u32(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

pub(crate) fn pe_imports_from_bytes(data: &[u8]) -> Result<Vec<String>, String> {
    if data.len() < 64 || &data[..2] != b"MZ" {
        return Err("不是 MZ/PE 文件".to_string());
    }
    let pe = read_u32(data, 0x3c).ok_or("DOS 头不完整")? as usize;
    if data.get(pe..pe + 4) != Some(b"PE\0\0") {
        return Err("缺少 PE 签名".to_string());
    }
    let coff = pe + 4;
    let sections = read_u16(data, coff + 2).ok_or("COFF 头不完整")? as usize;
    let optional_size = read_u16(data, coff + 16).ok_or("COFF 头不完整")? as usize;
    let optional = coff + 20;
    let magic = read_u16(data, optional).ok_or("可选头不完整")?;
    let (data_dirs, import_dir_offset) = match magic {
        0x10b => (optional + 96, optional + 104),
        0x20b => (optional + 112, optional + 120),
        _ => return Err(format!("未知的可选头 magic：{magic:#x}")),
    };
    let import_rva = read_u32(data, import_dir_offset).unwrap_or(0);
    if import_rva == 0 {
        return Ok(Vec::new());
    }
    let section_table = optional + optional_size;
    let mut section_ranges = Vec::new();
    for index in 0..sections {
        let offset = section_table + index * 40;
        let virtual_size = read_u32(data, offset + 8).unwrap_or(0);
        let virtual_address = read_u32(data, offset + 12).ok_or("节表不完整")?;
        let raw_size = read_u32(data, offset + 16).unwrap_or(0);
        let raw_pointer = read_u32(data, offset + 20).ok_or("节表不完整")?;
        section_ranges.push((
            virtual_address,
            virtual_size.max(raw_size),
            raw_pointer,
            raw_size,
        ));
    }
    let rva_to_offset = |rva: u32| -> Option<usize> {
        for &(virtual_address, span, raw_pointer, raw_size) in &section_ranges {
            if rva >= virtual_address && rva < virtual_address.saturating_add(span) {
                let delta = rva - virtual_address;
                if delta < raw_size {
                    return Some((raw_pointer + delta) as usize);
                }
            }
        }
        None
    };
    let mut names = BTreeSet::new();
    let mut descriptor = rva_to_offset(import_rva).ok_or("导入表 RVA 不在任何节内")?;
    for _ in 0..4096 {
        let original = read_u32(data, descriptor).unwrap_or(0);
        let timestamp = read_u32(data, descriptor + 4).unwrap_or(0);
        let forwarder = read_u32(data, descriptor + 8).unwrap_or(0);
        let name_rva = read_u32(data, descriptor + 12).unwrap_or(0);
        let first_thunk = read_u32(data, descriptor + 16).unwrap_or(0);
        if original == 0 && timestamp == 0 && forwarder == 0 && name_rva == 0 && first_thunk == 0 {
            break;
        }
        if name_rva != 0
            && let Some(offset) = rva_to_offset(name_rva)
        {
            let end = data[offset..]
                .iter()
                .position(|byte| *byte == 0)
                .map(|length| offset + length)
                .unwrap_or(data.len());
            if let Ok(name) = std::str::from_utf8(&data[offset..end])
                && !name.is_empty()
            {
                names.insert(name.to_string());
            }
        }
        descriptor += 20;
    }
    let _ = data_dirs;
    Ok(names.into_iter().collect())
}

// ---------------- 备份与整档恢复 ----------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct BackupFile {
    pub relative: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub(crate) struct Backup {
    pub root: PathBuf,
    pub payload: PathBuf,
    pub target: PathBuf,
    pub files: Vec<BackupFile>,
}

fn copy_file(source: &Path, destination: &Path) -> Result<(), String> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("创建备份目录 {} 失败：{error}", parent.display()))?;
    }
    fs::copy(source, destination)
        .map(|_| ())
        .map_err(|error| format!("复制 {} 失败：{error}", source.display()))
}

fn copy_tree(source: &Path, destination: &Path) -> Result<(), String> {
    if source.is_dir() {
        fs::create_dir_all(destination)
            .map_err(|error| format!("创建目录 {} 失败：{error}", destination.display()))?;
        for entry in fs::read_dir(source)
            .map_err(|error| format!("读取目录 {} 失败：{error}", source.display()))?
        {
            let entry = entry.map_err(|error| format!("读取目录项失败：{error}"))?;
            copy_tree(&entry.path(), &destination.join(entry.file_name()))?;
        }
    } else {
        copy_file(source, destination)?;
    }
    Ok(())
}

pub(crate) fn copy_tree_public(source: &Path, destination: &Path) -> Result<(), String> {
    copy_tree(source, destination)
}

fn manifest_of(root: &Path) -> Result<Vec<BackupFile>, String> {
    if root.is_file() {
        let bytes = fs::metadata(root)
            .map_err(|error| format!("读取 {} 失败：{error}", root.display()))?
            .len();
        let sha256 = super::report::file_sha256(root)?;
        return Ok(vec![BackupFile {
            // 原件和备份副本的文件名不同（副本统一叫 artifact），单文件比较内容即可。
            relative: String::new(),
            bytes,
            sha256,
        }]);
    }
    let mut files = Vec::new();
    for file in walk_files(root)? {
        files.push(BackupFile {
            relative: file.relative,
            bytes: file.bytes,
            sha256: super::report::file_sha256(&file.path)?,
        });
    }
    Ok(files)
}

// 这里只处理产物文件的只读属性，和 project.rs 的临时文件同理。
#[allow(clippy::permissions_set_readonly_false)]
fn make_writable(path: &Path) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return;
    };
    let mut permissions = metadata.permissions();
    if permissions.readonly() {
        permissions.set_readonly(false);
        let _ = fs::set_permissions(path, permissions);
    }
    if metadata.is_dir()
        && let Ok(entries) = fs::read_dir(path)
    {
        for entry in entries.flatten() {
            make_writable(&entry.path());
        }
    }
}

fn remove_path(path: &Path) -> Result<(), String> {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    make_writable(path);
    if metadata.is_dir() {
        fs::remove_dir_all(path)
            .map_err(|error| format!("删除目录 {} 失败：{error}", path.display()))
    } else {
        fs::remove_file(path).map_err(|error| format!("删除文件 {} 失败：{error}", path.display()))
    }
}

pub(crate) fn remove_path_public(path: &Path) -> Result<(), String> {
    remove_path(path)
}

/// 在改动任何产物文件之前先做完整备份，并校验副本与原件逐文件一致。
pub(crate) fn create_backup(target: &Path, out_dir: &Path) -> Result<Backup, String> {
    let original = manifest_of(target)?;
    fs::create_dir_all(out_dir).map_err(|error| format!("创建输出目录失败：{error}"))?;
    // 产物目录本身必须可写，否则宁可不动。
    let probe_dir = if target.is_dir() { target } else { out_dir };
    let probe = probe_dir.join(format!(
        ".nuitka-forbidden-write-{}.tmp",
        std::process::id()
    ));
    fs::write(&probe, b"ok").map_err(|error| format!("产物目录不可写，未做任何修改：{error}"))?;
    let _ = fs::remove_file(&probe);

    let serial = BACKUP_SERIAL.fetch_add(1, Ordering::Relaxed);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis())
        .unwrap_or(0);
    let root = out_dir
        .join(".nuitka-forbidden-backup")
        .join(format!("{}-{stamp}-{serial}", std::process::id()));
    let payload = root.join("artifact");
    fs::create_dir_all(&root)
        .map_err(|error| format!("创建备份目录失败，未做任何修改：{error}"))?;
    let outcome = (|| -> Result<Backup, String> {
        copy_tree(target, &payload)?;
        let copied = manifest_of(&payload)?;
        if copied != original {
            return Err("备份副本与原件不一致，已放弃本次裁剪".to_string());
        }
        Ok(Backup {
            root: root.clone(),
            payload,
            target: target.to_path_buf(),
            files: original,
        })
    })();
    if outcome.is_err() {
        let _ = remove_path(&root);
    }
    outcome
}

pub(crate) fn backup_intact(backup: &Backup) -> Result<bool, String> {
    let current = manifest_of(&backup.payload)?;
    Ok(current == backup.files)
}

/// 从备份整档恢复，不做任何增量补文件。
pub(crate) fn restore_backup(backup: &Backup) -> Result<(), String> {
    remove_path(&backup.target)?;
    copy_tree(&backup.payload, &backup.target)?;
    let restored = manifest_of(&backup.target)?;
    if restored != backup.files {
        return Err("从备份恢复后校验仍不一致".to_string());
    }
    Ok(())
}

pub(crate) fn remove_backup(backup: &Backup) {
    let _ = remove_path(&backup.root);
    if let Some(parent) = backup.root.parent() {
        // 只在它是空的 .nuitka-forbidden-backup 容器时顺手收走；有别的备份时 remove_dir 会失败。
        if parent
            .file_name()
            .is_some_and(|name| name == ".nuitka-forbidden-backup")
        {
            let _ = fs::remove_dir(parent);
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Applied {
    pub deleted: Vec<DeletionEntry>,
    pub deduplicated: Vec<DedupEntry>,
}

/// 执行计划。调用方保证已经创建可校验的备份；失败时由调用方整档恢复。
pub(crate) fn apply_plan(target: &Path, plan: &Plan) -> Result<Applied, String> {
    if target.is_file() {
        return Ok(Applied {
            deleted: Vec::new(),
            deduplicated: Vec::new(),
        });
    }
    let mut deleted = Vec::new();
    for entry in &plan.entries {
        let path = target.join(entry.path.trim_end_matches('/'));
        if !path.exists() && fs::symlink_metadata(&path).is_err() {
            continue;
        }
        remove_path(&path)?;
        deleted.push(entry.clone());
    }
    let mut deduplicated = Vec::new();
    for item in &plan.deduplicated {
        let duplicate = target.join(&item.path);
        let original = target.join(&item.linked_to);
        if !duplicate.is_file() || !original.is_file() {
            continue;
        }
        let Ok(left) = fs::read(&original) else {
            continue;
        };
        let Ok(right) = fs::read(&duplicate) else {
            continue;
        };
        if left != right {
            continue;
        }
        let previous = fs::metadata(&duplicate)
            .ok()
            .map(|item| item.len())
            .unwrap_or(0);
        let temp = duplicate.with_extension("nuitka-dedup-tmp");
        let _ = remove_path(&temp);
        make_writable(&duplicate);
        // 先删再硬链接；不支持硬链接的文件系统会失败，此时保持原件缺失不可接受，
        // 所以先把副本写到临时文件，失败时恢复，绝不把文件删丢。
        if fs::rename(&duplicate, &temp).is_err() {
            continue;
        }
        match fs::hard_link(&original, &duplicate) {
            Ok(()) => {
                let _ = remove_path(&temp);
                deduplicated.push(DedupEntry {
                    bytes_saved: previous,
                    ..item.clone()
                });
            }
            Err(_) => {
                let _ = fs::rename(&temp, &duplicate);
            }
        }
    }
    Ok(Applied {
        deleted,
        deduplicated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nuitka::graph::ModuleInfo;

    fn workspace(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nuitka-prune-{tag}-{}-{}",
            std::process::id(),
            BACKUP_SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn closure_with(names: &[&str]) -> Closure {
        let mut modules = BTreeMap::new();
        for name in names {
            modules.insert(
                (*name).to_string(),
                ModuleInfo {
                    kind: "source".to_string(),
                    source: String::new(),
                    package: false,
                },
            );
        }
        Closure {
            schema: "test".to_string(),
            roots: vec!["__main__".to_string()],
            modules,
            edges: BTreeMap::new(),
            dynamic_unresolved: Vec::new(),
            dynamic_blocking: Vec::new(),
            unresolved_imports: Vec::new(),
        }
    }

    #[test]
    fn safe_profile_deletes_metadata_but_keeps_core_and_dlls() {
        let dir = workspace("safe");
        let product = dir.join("demo.dist");
        fs::create_dir_all(product.join("pkg/tests")).unwrap();
        fs::create_dir_all(product.join("encodings")).unwrap();
        fs::write(product.join("demo.exe"), b"MZ").unwrap();
        fs::write(product.join("python312.dll"), b"dll").unwrap();
        fs::write(product.join("pkg/__init__.pyi"), b"stub").unwrap();
        fs::write(product.join("pkg/tests/test_a.py"), b"test").unwrap();
        fs::write(product.join("encodings/utf_8.py"), b"core").unwrap();
        fs::write(product.join("encodings/gbk.py"), b"gbk").unwrap();
        let plan = build_plan(&product, Profile::Safe, Goal::Balanced, None, None).unwrap();
        let paths: Vec<&str> = plan
            .entries
            .iter()
            .map(|entry| entry.path.as_str())
            .collect();
        assert!(paths.contains(&"pkg/__init__.pyi"));
        assert!(paths.contains(&"pkg/tests/"));
        assert!(!paths.iter().any(|path| path.contains("encodings")));
        assert!(!paths.iter().any(|path| path.contains("python312")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dynamic_import_disables_closure_pruning() {
        let dir = workspace("dynamic");
        let product = dir.join("demo.dist");
        fs::create_dir_all(product.join("unused")).unwrap();
        fs::write(product.join("unused/__init__.pyd"), b"x").unwrap();
        fs::write(product.join("main.exe"), b"MZ").unwrap();
        let mut closure = closure_with(&["__main__"]);
        closure
            .dynamic_unresolved
            .push("main:1 import_module".to_string());
        closure
            .dynamic_blocking
            .push("main:1 import_module".to_string());
        let plan = build_plan(
            &product,
            Profile::Aggressive,
            Goal::Balanced,
            Some(&closure),
            None,
        )
        .unwrap();
        assert!(plan.entries.is_empty(), "{:?}", plan.entries);
        assert!(!plan.notes.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn backup_restore_is_byte_exact() {
        let dir = workspace("backup");
        let product = dir.join("demo.dist");
        fs::create_dir_all(product.join("pkg")).unwrap();
        fs::write(product.join("keep.txt"), b"keep").unwrap();
        fs::write(product.join("pkg/delete.pyi"), b"stub").unwrap();
        let backup = create_backup(&product, &dir).unwrap();
        assert!(backup_intact(&backup).unwrap());
        let plan = build_plan(&product, Profile::Safe, Goal::Balanced, None, None).unwrap();
        apply_plan(&product, &plan).unwrap();
        assert!(!product.join("pkg/delete.pyi").exists());
        restore_backup(&backup).unwrap();
        assert_eq!(fs::read(product.join("pkg/delete.pyi")).unwrap(), b"stub");
        assert!(backup_intact(&backup).unwrap());
        remove_backup(&backup);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn closure_prunes_whole_and_sub_packages_but_keeps_reachable_modules() {
        let dir = workspace("closure");
        let product = dir.join("demo.dist");
        fs::create_dir_all(product.join("used/sub")).unwrap();
        fs::create_dir_all(product.join("unused")).unwrap();
        fs::write(product.join("main.exe"), b"MZ").unwrap();
        fs::write(product.join("used/__init__.pyd"), b"used").unwrap();
        fs::write(product.join("used/sub/__init__.pyd"), b"sub").unwrap();
        fs::write(product.join("used/keep.pyd"), b"keep").unwrap();
        fs::write(product.join("unused/__init__.pyd"), b"unused").unwrap();
        let closure = closure_with(&["__main__", "used", "used.keep"]);
        let plan = build_plan(
            &product,
            Profile::Aggressive,
            Goal::Balanced,
            Some(&closure),
            None,
        )
        .unwrap();
        let paths: Vec<&str> = plan
            .entries
            .iter()
            .map(|entry| entry.path.as_str())
            .collect();
        assert!(paths.contains(&"unused/"), "{paths:?}");
        assert!(paths.contains(&"used/sub/"), "{paths:?}");
        assert!(!paths.contains(&"used/"), "{paths:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn closure_pruning_is_case_sensitive_and_keeps_used_uppercase_extensions() {
        let dir = workspace("case");
        let product = dir.join("Demo.dist");
        fs::create_dir_all(product.join("CasePkg")).unwrap();
        fs::create_dir_all(product.join("UnusedPkg")).unwrap();
        fs::create_dir_all(product.join("Pillow-10.0.0.dist-info")).unwrap();
        fs::write(product.join("main.exe"), b"MZ").unwrap();
        fs::write(product.join("CasePkg/__init__.pyd"), b"init").unwrap();
        fs::write(product.join("CasePkg/Keep.pyd"), b"keep").unwrap();
        fs::write(product.join("CasePkg/Dead.pyd"), b"dead").unwrap();
        fs::write(product.join("UnusedPkg/__init__.pyd"), b"unused").unwrap();
        fs::write(
            product.join("Pillow-10.0.0.dist-info/METADATA"),
            b"Metadata-Version: 2.1\nName: Pillow\nLicense: MIT\n",
        )
        .unwrap();
        let closure = closure_with(&["__main__", "CasePkg", "CasePkg.Keep"]);
        let plan = build_plan(
            &product,
            Profile::Aggressive,
            Goal::Balanced,
            Some(&closure),
            None,
        )
        .unwrap();
        let paths: Vec<&str> = plan
            .entries
            .iter()
            .map(|entry| entry.path.as_str())
            .collect();
        assert!(paths.contains(&"UnusedPkg/"), "{paths:?}");
        assert!(paths.contains(&"CasePkg/Dead.pyd"), "{paths:?}");
        assert!(paths.contains(&"Pillow-10.0.0.dist-info/"), "{paths:?}");
        assert!(!paths.contains(&"CasePkg/"), "{paths:?}");
        assert!(!paths.contains(&"CasePkg/Keep.pyd"), "{paths:?}");
        assert!(!paths.contains(&"CasePkg/__init__.pyd"), "{paths:?}");
        let dist_info = plan
            .entries
            .iter()
            .find(|entry| entry.path == "Pillow-10.0.0.dist-info/")
            .expect("dist-info entry");
        assert_eq!(dist_info.license.as_deref(), Some("MIT"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bespoke_encoding_trim_keeps_never_touch_and_declared_console_codec() {
        let dir = workspace("bespoke");
        let product = dir.join("demo.dist");
        fs::create_dir_all(product.join("encodings")).unwrap();
        fs::write(product.join("main.exe"), b"MZ").unwrap();
        fs::write(product.join("encodings/utf_8.py"), b"u").unwrap();
        fs::write(product.join("encodings/cp936.py"), b"cn").unwrap();
        fs::write(product.join("encodings/koi8_r.py"), b"ru").unwrap();
        let declared = TargetDeclared {
            non_ascii_paths: false,
            ..TargetDeclared::default()
        };
        let plan = build_plan(
            &product,
            Profile::Bespoke,
            Goal::Balanced,
            None,
            Some(&declared),
        )
        .unwrap();
        let paths: Vec<&str> = plan
            .entries
            .iter()
            .map(|entry| entry.path.as_str())
            .collect();
        assert!(paths.contains(&"encodings/koi8_r.py"), "{paths:?}");
        assert!(
            !paths
                .iter()
                .any(|path| path.contains("utf_8") || path.contains("cp936"))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extreme_profile_deduplicates_identical_static_resources() {
        let dir = workspace("dedup");
        let product = dir.join("demo.dist");
        fs::create_dir_all(product.join("assets")).unwrap();
        fs::write(product.join("main.exe"), b"MZ").unwrap();
        let data = vec![7u8; 8192];
        fs::write(product.join("assets/a.png"), &data).unwrap();
        fs::write(product.join("assets/b.png"), &data).unwrap();
        let plan = build_plan(&product, Profile::Extreme, Goal::Balanced, None, None).unwrap();
        assert_eq!(plan.deduplicated.len(), 1, "{:?}", plan.deduplicated);
        assert!(plan.deduplicated[0].bytes_saved >= 8192);
        let applied = apply_plan(&product, &plan).unwrap();
        assert_eq!(applied.deduplicated.len(), 1);
        assert_eq!(
            fs::read(product.join("assets/a.png")).unwrap(),
            fs::read(product.join("assets/b.png")).unwrap()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pe_import_parser_reads_this_test_binary_when_available() {
        let exe = std::env::current_exe().unwrap();
        let imports = pe_imports(&exe).expect("测试二进制是 PE");
        assert!(!imports.is_empty());
    }
}
