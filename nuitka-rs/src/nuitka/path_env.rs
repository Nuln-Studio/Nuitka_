use std::path::Path;

/// 用户 PATH 的一条记录：值本身 + 原始类型（REG_SZ / REG_EXPAND_SZ）。
/// 类型必须原样写回：把 REG_EXPAND_SZ 写成 REG_SZ，PATH 里的 `%USERPROFILE%` 就变成了死字符串。
pub(crate) struct Entry {
    pub value: String,
    pub expand: bool,
}

impl Entry {
    fn new(value: String, expand: bool) -> Self {
        Self { value, expand }
    }
}

pub(crate) struct Status {
    pub dir: String,
    pub registered: bool,
    pub expand: bool,
    pub entries: usize,
    pub length: usize,
    pub changed: bool,
}

pub(crate) fn normalize(dir: &str) -> String {
    dir.trim()
        .trim_matches('"')
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

fn parts(value: &str) -> Vec<&str> {
    value
        .split(';')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .collect()
}

pub(crate) fn contains(value: &str, dir: &str) -> bool {
    let target = normalize(dir);
    parts(value)
        .iter()
        .any(|item| normalize(item) == target)
}

pub(crate) fn with_entry(value: &str, dir: &str) -> String {
    if contains(value, dir) {
        return value.to_string();
    }
    let mut items = parts(value);
    items.push(dir);
    items.join(";")
}

pub(crate) fn without_entry(value: &str, dir: &str) -> String {
    let target = normalize(dir);
    parts(value)
        .into_iter()
        .filter(|item| normalize(item) != target)
        .collect::<Vec<_>>()
        .join(";")
}

pub(crate) fn status(dir: &Path) -> Result<Status, String> {
    status_with(dir, false)
}

fn status_with(dir: &Path, changed: bool) -> Result<Status, String> {
    let entry = read()?;
    let text = dir.display().to_string();
    Ok(Status {
        dir: text.clone(),
        registered: contains(&entry.value, &text),
        expand: entry.expand,
        entries: parts(&entry.value).len(),
        length: entry.value.chars().count(),
        changed,
    })
}

pub(crate) fn add(dir: &Path) -> Result<Status, String> {
    let text = dir.display().to_string();
    let entry = read()?;
    if contains(&entry.value, &text) {
        return status(dir);
    }
    let merged = with_entry(&entry.value, &text);
    write(&merged, entry.expand)?;
    status_with(dir, true)
}

pub(crate) fn remove(dir: &Path) -> Result<Status, String> {
    let text = dir.display().to_string();
    let entry = read()?;
    if !contains(&entry.value, &text) {
        return status(dir);
    }
    let trimmed = without_entry(&entry.value, &text);
    write(&trimmed, entry.expand)?;
    status_with(dir, true)
}

#[cfg(windows)]
fn read() -> Result<Entry, String> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_SZ, REG_VALUE_TYPE,
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::w;

    unsafe {
        let mut key = HKEY::default();
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Environment"),
            Some(0),
            KEY_QUERY_VALUE,
            &mut key,
        )
        .ok()
        .map_err(|error| format!("打不开 HKCU\\Environment：{error}"))?;

        let mut kind = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        let probe = RegQueryValueExW(key, w!("Path"), None, Some(&mut kind), None, Some(&mut size));
        if probe == ERROR_FILE_NOT_FOUND {
            let _ = RegCloseKey(key);
            return Ok(Entry::new(String::new(), true));
        }
        probe
            .ok()
            .map_err(|error| format!("读不了 Path：{error}"))?;

        let mut buffer = vec![0u16; (size as usize / 2) + 1];
        let mut bytes = (buffer.len() * 2) as u32;
        let result = RegQueryValueExW(
            key,
            w!("Path"),
            None,
            Some(&mut kind),
            Some(buffer.as_mut_ptr() as *mut u8),
            Some(&mut bytes),
        );
        let _ = RegCloseKey(key);
        result.ok().map_err(|error| format!("读不了 Path：{error}"))?;

        let used = bytes as usize / 2;
        let text = String::from_utf16_lossy(&buffer[..used.min(buffer.len())]);
        Ok(Entry::new(
            text.trim_end_matches('\0').to_string(),
            kind != REG_SZ,
        ))
    }
}

#[cfg(windows)]
fn write(value: &str, expand: bool) -> Result<(), String> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SZ, RegCloseKey, RegOpenKeyExW,
        RegSetValueExW,
    };
    use windows::core::w;

    let mut wide: Vec<u16> = value.encode_utf16().collect();
    wide.push(0);
    let bytes = unsafe {
        std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * std::mem::size_of::<u16>())
    };

    unsafe {
        let mut key = HKEY::default();
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Environment"),
            Some(0),
            KEY_SET_VALUE,
            &mut key,
        )
        .ok()
        .map_err(|error| format!("打不开 HKCU\\Environment（写权限）：{error}"))?;
        let kind = if expand { REG_EXPAND_SZ } else { REG_SZ };
        let result = RegSetValueExW(key, w!("Path"), None, kind, Some(bytes));
        let _ = RegCloseKey(key);
        result.ok().map_err(|error| format!("写 Path 失败：{error}"))?;
    }

    broadcast();
    Ok(())
}

/// 改完 PATH 通知一下资源管理器，新开的终端才看得到；已经开着的窗口不会更新。
#[cfg(windows)]
fn broadcast() {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };

    let mut name: Vec<u16> = "Environment".encode_utf16().collect();
    name.push(0);
    let mut result = 0usize;
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(name.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            3000,
            Some(&mut result),
        );
    }
}

#[cfg(not(windows))]
fn read() -> Result<Entry, String> {
    Err("PATH 自注册只在 Windows 上可用".to_string())
}

#[cfg(not(windows))]
fn write(_value: &str, _expand: bool) -> Result<(), String> {
    Err("PATH 自注册只在 Windows 上可用".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_keeps_the_rest_and_appends_once() {
        let current = r"C:\Windows;C:\Program Files\Git\cmd;";
        let merged = with_entry(current, r"D:\Tools\Nuitka++");
        assert_eq!(
            merged,
            r"C:\Windows;C:\Program Files\Git\cmd;D:\Tools\Nuitka++"
        );
        assert_eq!(with_entry(&merged, r"D:\Tools\Nuitka++"), merged);
    }

    #[test]
    fn matches_case_and_trailing_slash() {
        assert!(contains(r"C:\Windows;D:\Tools\Nuitka++\", r"d:\tools\nuitka++"));
        assert!(contains(r#"C:\Windows;"D:\My Tools\Nk""#, r"D:\My Tools\Nk"));
        assert!(!contains(r"C:\Windows", r"D:\Tools\Nuitka++"));
    }

    #[test]
    fn empty_path_still_works() {
        assert_eq!(with_entry("", r"D:\Nk"), r"D:\Nk");
        assert_eq!(without_entry(r"D:\Nk", r"D:\Nk"), "");
    }

    #[test]
    fn removing_only_drops_our_entry() {
        let current = r"C:\Windows;D:\Tools\Nuitka++;C:\Program Files\Git\cmd";
        assert_eq!(
            without_entry(current, r"D:\Tools\Nuitka++"),
            r"C:\Windows;C:\Program Files\Git\cmd"
        );
        assert_eq!(without_entry(current, r"D:\Other"), current);
    }
}