//! 打包预设：内置几套参数，以 JSON 落在 exe 同目录的 `presets/` 下。
//!
//! 预设就是一份普通的导出配置（和图形界面「导出配置」同格式），所以套用预设
//! 走的就是导入链路；用户可以直接编辑这些 JSON，改坏了再「重置」回内置版本。

use std::path::{Path, PathBuf};

use super::settings::{self, Bundle};

pub(crate) const BUILTINS: &[(&str, &str)] = &[
    (
        "console-tool.json",
        include_str!("../../presets/console-tool.json"),
    ),
    (
        "gui-pyside6.json",
        include_str!("../../presets/gui-pyside6.json"),
    ),
    (
        "gui-pyqt6.json",
        include_str!("../../presets/gui-pyqt6.json"),
    ),
    (
        "gui-tkinter.json",
        include_str!("../../presets/gui-tkinter.json"),
    ),
    (
        "pygame-game.json",
        include_str!("../../presets/pygame-game.json"),
    ),
    (
        "debug-standalone.json",
        include_str!("../../presets/debug-standalone.json"),
    ),
    (
        "gui-data-files.json",
        include_str!("../../presets/gui-data-files.json"),
    ),
    (
        "windows-admin.json",
        include_str!("../../presets/windows-admin.json"),
    ),
    (
        "desktop-release.json",
        include_str!("../../presets/desktop-release.json"),
    ),
];

#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct Preset {
    /// 文件名去掉 .json，命令行 `--preset` 也认它
    pub name: String,
    /// 给人看的中文名（JSON 里的 name 字段），没有就退回文件名
    pub title: String,
    pub file: String,
    pub path: String,
    pub description: String,
    /// 给界面和检索用的标签
    pub tags: Vec<String>,
    /// 适用平台，例如 windows
    pub platforms: Vec<String>,
    /// 继承的预设名；空表示独立预设
    pub extends: String,
    /// 能否被当成配置读出来
    pub valid: bool,
    pub error: String,
}

fn dir_in(root: &Path) -> PathBuf {
    root.join("presets")
}

pub(crate) fn dir() -> Option<PathBuf> {
    settings::program_dir().map(|root| dir_in(&root))
}

pub(crate) fn dir_string() -> String {
    dir()
        .map(|path| path.display().to_string())
        .unwrap_or_default()
}

/// 先写临时文件再改名，和 settings 的写入方式一致。
fn write_file(path: &Path, body: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("创建预设目录失败：{error}"))?;
    }
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, body).map_err(|error| format!("写入预设失败：{error}"))?;
    if path.exists() {
        std::fs::remove_file(path).map_err(|error| format!("替换旧预设失败：{error}"))?;
    }
    std::fs::rename(&temp, path).map_err(|error| format!("保存预设失败：{error}"))
}

/// 只补齐缺的文件，不覆盖用户改过的预设。
pub(crate) fn seed_in(root: &Path) -> Result<usize, String> {
    let dir = dir_in(root);
    std::fs::create_dir_all(&dir).map_err(|error| format!("创建预设目录失败：{error}"))?;
    let mut written = 0;
    for (file, body) in BUILTINS {
        let path = dir.join(file);
        if !path.exists() {
            write_file(&path, body)?;
            written += 1;
        }
    }
    Ok(written)
}

pub(crate) fn seed() -> Result<usize, String> {
    let root = settings::program_dir().ok_or_else(|| "定位不到程序目录".to_string())?;
    seed_in(&root)
}

fn name_of(file: &str) -> String {
    file.strip_suffix(".json").unwrap_or(file).to_string()
}

const PRESET_TOP_FIELDS: &[&str] = &[
    "tool",
    "version",
    "saved_unix",
    "name",
    "description",
    "tags",
    "platforms",
    "extends",
    "form",
    "python",
    "compiler",
];

const PRESET_FORM_FIELDS: &[&str] = &[
    "script",
    "out_dir",
    "name",
    "icon",
    "mode",
    "console",
    "progress",
    "download",
    "smoke",
    "python_hint",
    "degrade",
    "ascii_retry",
    "extra",
    "plugins",
    "include_packages",
    "include_modules",
    "include_data_dirs",
    "include_data_files",
    "uac_admin",
    "uac_uiaccess",
    "company_name",
    "product_name",
    "file_version",
    "product_version",
    "copyright",
    "jobs",
    "no_compression",
    "lto",
];

fn string_array(value: &serde_json::Value, field: &str) -> Result<Vec<String>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| format!("{field} 必须是字符串数组"))?;
    let mut out = Vec::new();
    for item in items {
        let text = item
            .as_str()
            .ok_or_else(|| format!("{field} 必须是字符串数组"))?;
        if text.trim().is_empty() {
            return Err(format!("{field} 不能包含空值"));
        }
        out.push(text.to_string());
    }
    Ok(out)
}

fn validate_preset_value(value: &serde_json::Value) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| "预设 JSON 顶层必须是对象".to_string())?;
    for key in object.keys() {
        if !PRESET_TOP_FIELDS.contains(&key.as_str()) {
            return Err(format!("预设包含未知字段：{key}"));
        }
    }
    for key in [
        "tool",
        "saved_unix",
        "name",
        "description",
        "extends",
        "python",
        "compiler",
    ] {
        if let Some(item) = object.get(key) {
            if !item.is_string() {
                return Err(format!("{key} 必须是字符串"));
            }
        }
    }
    if let Some(item) = object.get("version") {
        if !item.is_u64() {
            return Err("version 必须是整数".to_string());
        }
    }
    if let Some(item) = object.get("tags") {
        string_array(item, "tags")?;
    }
    if let Some(item) = object.get("platforms") {
        string_array(item, "platforms")?;
    }
    if let Some(item) = object.get("extends") {
        if item.as_str().unwrap_or_default().trim().is_empty() {
            return Err("extends 不能为空".to_string());
        }
    }

    let Some(form_value) = object.get("form") else {
        return Ok(());
    };
    let form = form_value
        .as_object()
        .ok_or_else(|| "form 必须是对象".to_string())?;
    for key in form.keys() {
        if !PRESET_FORM_FIELDS.contains(&key.as_str()) {
            return Err(format!("预设 form 包含未知字段：{key}"));
        }
    }
    for key in [
        "plugins",
        "include_packages",
        "include_modules",
        "include_data_dirs",
        "include_data_files",
    ] {
        if let Some(item) = form.get(key) {
            string_array(item, key)?;
        }
    }
    for (key, allowed) in [
        ("mode", &["onefile", "standalone"][..]),
        ("console", &["force", "disable"][..]),
        ("lto", &["", "yes", "no"][..]),
    ] {
        if let Some(item) = form.get(key) {
            let text = item
                .as_str()
                .ok_or_else(|| format!("{key} 必须是字符串"))?;
            if !allowed.contains(&text) {
                return Err(format!("{key} 的取值不合法：{text}"));
            }
        }
    }
    if let Some(item) = form.get("jobs") {
        let jobs = item
            .as_u64()
            .ok_or_else(|| "jobs 必须是非负整数".to_string())?;
        if jobs > 128 {
            return Err("jobs 不能超过 128".to_string());
        }
    }
    Ok(())
}

fn validate_form_semantics(form: &settings::Form) -> Result<(), String> {
    if !matches!(form.mode.as_str(), "onefile" | "standalone") {
        return Err(format!("mode 的取值不合法：{}", form.mode));
    }
    if !matches!(form.console.as_str(), "force" | "disable") {
        return Err(format!("console 的取值不合法：{}", form.console));
    }
    if !matches!(form.lto.as_str(), "" | "yes" | "no") {
        return Err(format!("lto 的取值不合法：{}", form.lto));
    }
    if form.jobs > 128 {
        return Err("jobs 不能超过 128".to_string());
    }
    if form.mode == "standalone" && form.no_compression {
        return Err("单目录模式不能启用单文件禁压缩（no_compression）".to_string());
    }
    Ok(())
}

fn bundle_from_value(value: serde_json::Value) -> Result<Bundle, String> {
    validate_preset_value(&value)?;
    let bundle: Bundle =
        serde_json::from_value(value).map_err(|error| format!("不是合法的配置 JSON：{error}"))?;
    validate_form_semantics(&bundle.form)?;
    Ok(bundle)
}

#[cfg(test)]
fn parse_preset(text: &str) -> Result<Bundle, String> {
    let value: serde_json::Value = serde_json::from_str(settings::trim_bom(text))
        .map_err(|error| format!("预设不是合法的 JSON：{error}"))?;
    bundle_from_value(value)
}

fn find_preset_file(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("extends 不能为空".to_string());
    }
    if name.contains('/') || name.contains('\\') {
        return Err(format!("extends 不能带路径：{raw}"));
    }
    let file = if name.to_ascii_lowercase().ends_with(".json") {
        name.to_string()
    } else {
        format!("{name}.json")
    };
    let path = dir_in(root).join(file);
    if path.is_file() {
        return Ok(path);
    }
    if let Ok(entries) = std::fs::read_dir(dir_in(root)) {
        for entry in entries.flatten() {
            let candidate = entry.path();
            let is_json = candidate
                .extension()
                .map(|ext| ext.eq_ignore_ascii_case("json"))
                .unwrap_or(false);
            if !candidate.is_file() || !is_json {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&candidate) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<serde_json::Value>(settings::trim_bom(&text))
            else {
                continue;
            };
            if value
                .get("name")
                .and_then(|item| item.as_str())
                .map(str::trim)
                == Some(name)
            {
                return Ok(candidate);
            }
        }
    }
    Err(format!("extends 找不到预设：{raw}"))
}

fn merge_presets(base: serde_json::Value, child: serde_json::Value) -> serde_json::Value {
    let mut merged = base.as_object().cloned().unwrap_or_default();
    let Some(child_object) = child.as_object() else {
        return child;
    };
    for (key, value) in child_object {
        if key == "form" {
            let mut form = merged
                .get("form")
                .and_then(|item| item.as_object())
                .cloned()
                .unwrap_or_default();
            if let Some(overrides) = value.as_object() {
                for (field, field_value) in overrides {
                    form.insert(field.clone(), field_value.clone());
                }
            }
            merged.insert("form".to_string(), serde_json::Value::Object(form));
        } else {
            merged.insert(key.clone(), value.clone());
        }
    }
    merged.remove("extends");
    serde_json::Value::Object(merged)
}

fn load_document(
    root: &Path,
    path: &Path,
    stack: &mut Vec<String>,
) -> Result<serde_json::Value, String> {
    let key = std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string();
    if stack.iter().any(|item| item == &key) {
        return Err(format!("预设继承形成循环：{key}"));
    }
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("读不了这个文件：{error}"))?;
    let value: serde_json::Value = serde_json::from_str(settings::trim_bom(&text))
        .map_err(|error| format!("预设不是合法的 JSON：{error}"))?;
    validate_preset_value(&value)?;
    let extends = value
        .get("extends")
        .and_then(|item| item.as_str())
        .unwrap_or_default()
        .trim()
        .to_string();
    if extends.is_empty() {
        return Ok(value);
    }
    let base_path = find_preset_file(root, &extends)?;
    stack.push(key);
    let base = load_document(root, &base_path, stack);
    stack.pop();
    Ok(merge_presets(base?, value))
}

fn load_in(root: &Path, name: &str) -> Result<settings::Imported, String> {
    let path = resolve_in(root, name)?;
    let merged = load_document(root, &path, &mut Vec::new())?;
    let _ = bundle_from_value(merged.clone())?;
    let text = serde_json::to_string(&merged)
        .map_err(|error| format!("序列化预设失败：{error}"))?;
    settings::import_text(&text)
}

pub(crate) fn list_in(root: &Path) -> Vec<Preset> {
    let dir = dir_in(root);
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_json = path
            .extension()
            .map(|ext| ext.eq_ignore_ascii_case("json"))
            .unwrap_or(false);
        if !is_json {
            continue;
        }
        let file = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        let name = name_of(&file);
        let mut preset = Preset {
            title: name.clone(),
            name,
            file,
            path: path.display().to_string(),
            description: String::new(),
            tags: Vec::new(),
            platforms: Vec::new(),
            extends: String::new(),
            valid: false,
            error: String::new(),
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let text = settings::trim_bom(&text);
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(text) {
                    let title = value
                        .get("name")
                        .and_then(|item| item.as_str())
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    if !title.is_empty() {
                        preset.title = title;
                    }
                    preset.description = value
                        .get("description")
                        .and_then(|item| item.as_str())
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    preset.tags = value
                        .get("tags")
                        .and_then(|item| item.as_array())
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|item| item.as_str())
                                .map(|item| item.trim().to_string())
                                .filter(|item| !item.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    preset.platforms = value
                        .get("platforms")
                        .and_then(|item| item.as_array())
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|item| item.as_str())
                                .map(|item| item.trim().to_string())
                                .filter(|item| !item.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    preset.extends = value
                        .get("extends")
                        .and_then(|item| item.as_str())
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                }
                match load_document(root, &path, &mut Vec::new()).and_then(bundle_from_value) {
                    Ok(_) => preset.valid = true,
                    Err(error) => preset.error = error,
                }
            }
            Err(error) => preset.error = format!("读不了：{error}"),
        }
        out.push(preset);
    }
    out.sort_by(|left, right| left.name.cmp(&right.name));
    out
}

pub(crate) fn list() -> Vec<Preset> {
    settings::program_dir()
        .map(|root| list_in(&root))
        .unwrap_or_default()
}

pub(crate) fn resolve_in(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("预设名不能为空".to_string());
    }
    if Path::new(name).is_file() {
        return Ok(PathBuf::from(name));
    }
    if name.contains('/') || name.contains('\\') {
        return Err(format!("预设名不能带路径：{raw}"));
    }
    let file = if name.to_ascii_lowercase().ends_with(".json") {
        name.to_string()
    } else {
        format!("{name}.json")
    };
    let path = dir_in(root).join(file);
    if path.is_file() {
        return Ok(path);
    }
    let presets = list_in(root);
    if let Some(item) = presets.iter().find(|item| item.title == name) {
        return Ok(PathBuf::from(&item.path));
    }
    let available: Vec<String> = presets.iter().map(|item| item.title.clone()).collect();
    Err(format!(
        "没有这个预设：{raw}。可用：{}",
        if available.is_empty() {
            "（还没有，先运行一次程序生成内置预设）".to_string()
        } else {
            available.join("、")
        }
    ))
}

pub(crate) fn load(name: &str) -> Result<settings::Imported, String> {
    let root = settings::program_dir().ok_or_else(|| "定位不到程序目录".to_string())?;
    load_in(&root, name)
}

pub(crate) fn reset(name: &str) -> Result<PathBuf, String> {
    let root = settings::program_dir().ok_or_else(|| "定位不到程序目录".to_string())?;
    reset_in(&root, name)
}

pub(crate) fn reset_in(root: &Path, name: &str) -> Result<PathBuf, String> {
    let wanted = if name.to_ascii_lowercase().ends_with(".json") {
        name.to_string()
    } else {
        format!("{name}.json")
    };
    let (file, body) = BUILTINS
        .iter()
        .find(|(file, _)| *file == wanted)
        .ok_or_else(|| format!("不是内置预设：{name}"))?;
    let path = dir_in(root).join(file);
    write_file(&path, body)?;
    Ok(path)
}

/// 把一份外部 JSON 复制进预设目录（界面的「导入预设」）。
/// 先按配置格式读一遍，避免把坏文件塞进去让列表变灰。
pub(crate) fn import_file(root: &Path, source: &Path) -> Result<String, String> {
    load_document(root, source, &mut Vec::new())
        .and_then(bundle_from_value)
        .map_err(|error| format!("这个 JSON 不能当预设：{error}"))?;
    settings::import_from(source).map_err(|error| format!("这个 JSON 不能当预设：{error}"))?;
    let dir = dir_in(root);
    std::fs::create_dir_all(&dir).map_err(|error| format!("创建预设目录失败：{error}"))?;
    let file = source
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .ok_or_else(|| format!("源文件没有文件名：{}", source.display()))?;
    let dest = dir.join(&file);
    if dest.exists() {
        return Err(format!("预设目录里已经有同名文件：{file}"));
    }
    std::fs::copy(source, &dest).map_err(|error| format!("复制预设失败：{error}"))?;
    Ok(file)
}

pub(crate) fn import_file_from(source: &Path) -> Result<String, String> {
    let root = settings::program_dir().ok_or_else(|| "定位不到程序目录".to_string())?;
    import_file(&root, source)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("nuitka-presets-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("建临时目录");
        root
    }

    #[test]
    fn every_builtin_is_a_valid_bundle_with_a_description() {
        for (file, body) in BUILTINS {
            let value: serde_json::Value = serde_json::from_str(body).expect("内置预设是合法 JSON");
            assert!(
                value
                    .get("description")
                    .and_then(|item| item.as_str())
                    .is_some_and(|text| !text.trim().is_empty()),
                "{file} 缺少 description"
            );
            assert!(
                value
                    .get("name")
                    .and_then(|item| item.as_str())
                    .is_some_and(|text| !text.trim().is_empty()),
                "{file} 缺少中文名 name"
            );
            let bundle: Bundle = serde_json::from_str(body).expect("内置预设是合法配置");
            assert_eq!(bundle.tool, "Nuitka++", "{file} tool 不对");
            assert!(bundle.form.script.is_empty(), "{file} 不该带脚本路径");
            assert!(bundle.python.is_empty(), "{file} 不该带 Python 路径");
            assert!(
                value
                    .get("tags")
                    .and_then(|item| item.as_array())
                    .is_some_and(|items| !items.is_empty()),
                "{file} 缺少 tags"
            );
            assert_eq!(
                value
                    .get("platforms")
                    .and_then(|item| item.as_array())
                    .map(|items| items.iter().filter_map(|item| item.as_str()).collect::<Vec<_>>()),
                Some(vec!["windows"]),
                "{file} platforms 不对"
            );
        }
    }

    #[test]
    fn every_builtin_form_lists_all_fields_and_plugins_are_structured() {
        let expected: Vec<String> = serde_json::to_value(settings::Form::default())
            .expect("表单元数据")
            .as_object()
            .expect("表单是对象")
            .keys()
            .cloned()
            .collect();
        for (file, body) in BUILTINS {
            let value: serde_json::Value = serde_json::from_str(body).expect("内置预设是合法 JSON");
            let form = value
                .get("form")
                .and_then(|item| item.as_object())
                .expect("form 是对象");
            let mut actual: Vec<String> = form.keys().cloned().collect();
            let mut expected = expected.clone();
            actual.sort();
            expected.sort();
            assert_eq!(actual, expected, "{file} 的 form 字段不完整");
        }

        for (file, plugin) in [
            ("gui-pyside6.json", "pyside6"),
            ("gui-pyqt6.json", "pyqt6"),
            ("gui-tkinter.json", "tk-inter"),
        ] {
            let body = BUILTINS
                .iter()
                .find(|(name, _)| *name == file)
                .map(|(_, body)| *body)
                .expect("内置预设存在");
            let value: serde_json::Value = serde_json::from_str(body).expect("合法 JSON");
            let form = value.get("form").expect("form");
            let plugins: Vec<&str> = form
                .get("plugins")
                .and_then(|item| item.as_array())
                .map(|items| items.iter().filter_map(|item| item.as_str()).collect())
                .unwrap_or_default();
            assert_eq!(
                plugins,
                vec![plugin],
                "{file} 应该用结构化 plugins"
            );
            assert!(
                !form
                    .get("extra")
                    .and_then(|item| item.as_str())
                    .unwrap_or_default()
                    .contains("--enable-plugin"),
                "{file} 不该再把插件塞进 extra"
            );
        }
    }

    #[test]
    fn seeding_writes_only_missing_files() {
        let root = temp_root("seed");
        assert_eq!(seed_in(&root).expect("首次写入"), BUILTINS.len());
        let dir = dir_in(&root);
        let edited = dir.join("console-tool.json");
        std::fs::write(&edited, "用户改动").expect("写文件");
        assert_eq!(seed_in(&root).expect("再次写入"), 0);
        assert_eq!(std::fs::read_to_string(&edited).expect("读文件"), "用户改动");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn list_reports_broken_files_without_hiding_the_rest() {
        let root = temp_root("list");
        seed_in(&root).expect("写入内置预设");
        let dir = dir_in(&root);
        std::fs::write(dir.join("broken.json"), "{ not json").expect("写坏文件");
        let presets = list_in(&root);
        assert_eq!(presets.len(), BUILTINS.len() + 1);
        let broken = presets
            .iter()
            .find(|item| item.name == "broken")
            .expect("坏预设也在列表里");
        assert!(!broken.valid);
        assert!(!broken.error.is_empty());
        assert!(presets.iter().any(|item| item.name == "console-tool" && item.valid));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn reset_restores_the_builtin_copy() {
        let root = temp_root("reset");
        seed_in(&root).expect("写入内置预设");
        let path = dir_in(&root).join("console-tool.json");
        std::fs::write(&path, "改坏了").expect("写坏");
        reset_in(&root, "console-tool").expect("重置");
        let text = std::fs::read_to_string(&path).expect("读文件");
        assert!(text.contains("控制台程序"));
        assert!(reset_in(&root, "custom")
            .expect_err("非内置")
            .contains("不是内置预设"));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn preset_with_utf8_bom_is_still_valid() {
        let root = temp_root("bom");
        let dir = dir_in(&root);
        std::fs::create_dir_all(&dir).expect("建目录");
        std::fs::write(
            dir.join("bom.json"),
            "\u{feff}{\"tool\":\"Nuitka++\",\"form\":{\"script\":\"\"}}",
        )
        .expect("写 BOM 预设");
        let presets = list_in(&root);
        let item = presets.iter().find(|item| item.name == "bom").expect("在列表里");
        assert!(item.valid, "{}", item.error);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn preset_validation_rejects_unknown_fields_and_bad_values() {
        for (text, needle) in [
            (
                r#"{"tool":"Nuitka++","form":{},"oops":1}"#,
                "未知字段",
            ),
            (
                r#"{"tool":"Nuitka++","form":{"script":"","oops":1}}"#,
                "未知字段",
            ),
            (
                r#"{"tool":"Nuitka++","form":{"mode":"zip"}}"#,
                "mode",
            ),
            (
                r#"{"tool":"Nuitka++","form":{"console":"hide"}}"#,
                "console",
            ),
            (
                r#"{"tool":"Nuitka++","form":{"jobs":999}}"#,
                "jobs",
            ),
            (
                r#"{"tool":"Nuitka++","form":{"plugins":"pyqt6"}}"#,
                "字符串数组",
            ),
            (
                r#"{"tool":"Nuitka++","form":{"mode":"standalone","no_compression":true}}"#,
                "单目录模式不能启用",
            ),
        ] {
            let error = parse_preset(text).expect_err("应该被拒绝");
            assert!(error.contains(needle), "错误信息缺少 {needle}：{error}");
        }
    }

    #[test]
    fn preset_metadata_is_exposed_to_the_ui() {
        let root = temp_root("metadata");
        let dir = dir_in(&root);
        std::fs::create_dir_all(&dir).expect("建目录");
        std::fs::write(
            dir.join("metadata.json"),
            r#"{
                "tool":"Nuitka++",
                "name":"带元数据",
                "description":"说明",
                "tags":["gui","data"],
                "platforms":["windows"],
                "form":{"script":""}
            }"#,
        )
        .expect("写预设");
        let presets = list_in(&root);
        let item = presets.iter().find(|item| item.name == "metadata").expect("在列表里");
        assert!(item.valid, "{}", item.error);
        assert_eq!(item.tags, vec!["gui", "data"]);
        assert_eq!(item.platforms, vec!["windows"]);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn preset_names_resolve_without_paths() {
        let root = temp_root("resolve");
        seed_in(&root).expect("写入内置预设");
        let found = resolve_in(&root, "console-tool").expect("找到");
        assert_eq!(found.file_name().unwrap(), "console-tool.json");
        assert!(resolve_in(&root, "console-tool.json").is_ok());
        // 中文名和文件名都能用
        assert!(resolve_in(&root, "控制台程序").is_ok());
        let missing = resolve_in(&root, "nope").expect_err("报错");
        assert!(missing.contains("没有这个预设"));
        assert!(missing.contains("控制台程序"));
        assert!(resolve_in(&root, "..\\console-tool").is_err());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_preset_can_extend_a_builtin_and_override_only_differences() {
        let root = temp_root("extends");
        seed_in(&root).expect("写入内置预设");
        let dir = dir_in(&root);
        std::fs::write(
            dir.join("my-pyqt.json"),
            r#"{
                "tool":"Nuitka++",
                "name":"我的 PyQt 工具",
                "description":"继承 PyQt6 预设",
                "extends":"gui-pyqt6",
                "form":{
                    "console":"force",
                    "plugins":["pyqt6","upx"],
                    "include_data_dirs":["assets=assets"]
                }
            }"#,
        )
        .expect("写继承预设");

        let presets = list_in(&root);
        let item = presets
            .iter()
            .find(|item| item.name == "my-pyqt")
            .expect("在列表里");
        assert!(item.valid, "{}", item.error);
        assert_eq!(item.extends, "gui-pyqt6");

        let imported = load_in(&root, "my-pyqt").expect("加载继承预设");
        assert_eq!(imported.form.console, "force");
        assert_eq!(imported.form.plugins, vec!["pyqt6", "upx"]);
        assert_eq!(imported.form.include_data_dirs, vec!["assets=assets"]);
        assert_eq!(imported.form.mode, "onefile");
        assert_eq!(imported.form.smoke, true);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn preset_inheritance_chains_and_cycle_detection_work() {
        let root = temp_root("extends-chain");
        seed_in(&root).expect("写入内置预设");
        let dir = dir_in(&root);
        std::fs::write(
            dir.join("middle.json"),
            r#"{"tool":"Nuitka++","extends":"console-tool","form":{"console":"disable"}}"#,
        )
        .expect("写中间预设");
        std::fs::write(
            dir.join("leaf.json"),
            r#"{"tool":"Nuitka++","name":"叶子预设","extends":"middle","form":{"mode":"standalone","smoke":false}}"#,
        )
        .expect("写叶子预设");
        let imported = load_in(&root, "leaf").expect("加载链式继承");
        assert_eq!(imported.form.mode, "standalone");
        assert_eq!(imported.form.console, "disable");
        assert_eq!(imported.form.smoke, false);

        std::fs::write(
            dir.join("cycle-a.json"),
            r#"{"tool":"Nuitka++","extends":"cycle-b"}"#,
        )
        .expect("写循环 A");
        std::fs::write(
            dir.join("cycle-b.json"),
            r#"{"tool":"Nuitka++","extends":"cycle-a"}"#,
        )
        .expect("写循环 B");
        let error = load_in(&root, "cycle-a").expect_err("循环必须拒绝");
        assert!(error.contains("循环"), "{error}");
        let presets = list_in(&root);
        assert!(
            presets
                .iter()
                .find(|item| item.name == "cycle-a")
                .is_some_and(|item| !item.valid)
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_missing_extends_base_makes_the_preset_invalid() {
        let root = temp_root("extends-missing");
        let dir = dir_in(&root);
        std::fs::create_dir_all(&dir).expect("建目录");
        std::fs::write(
            dir.join("orphan.json"),
            r#"{"tool":"Nuitka++","extends":"does-not-exist","form":{"mode":"standalone"}}"#,
        )
        .expect("写孤立预设");
        let error = load_in(&root, "orphan").expect_err("缺失基础预设必须拒绝");
        assert!(error.contains("extends"), "{error}");
        let presets = list_in(&root);
        assert!(presets.iter().any(|item| item.name == "orphan" && !item.valid));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn import_copies_a_valid_config_into_the_directory() {
        let root = temp_root("import");
        let dir = dir_in(&root);
        std::fs::create_dir_all(&dir).expect("建目录");
        let source = root.join("外部配置.json");
        std::fs::write(
            &source,
            "{\"tool\":\"Nuitka++\",\"version\":1,\"form\":{\"mode\":\"standalone\"}}",
        )
        .expect("写配置");
        let file = import_file(&root, &source).expect("导入");
        assert_eq!(file, "外部配置.json");
        assert!(dir.join(&file).is_file());
        let again = import_file(&root, &source).expect_err("重名要拦");
        assert!(again.contains("同名"), "{again}");
        let broken = root.join("broken.json");
        std::fs::write(&broken, "{").expect("写坏配置");
        assert!(import_file(&root, &broken).is_err());
        std::fs::remove_dir_all(&root).ok();
    }
}
