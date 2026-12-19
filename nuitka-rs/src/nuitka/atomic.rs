//! 小型 JSON 文件的原子替换。
//!
//! 调用者先在同一目录把完整内容写入临时文件并刷盘，再替换正式文件。任何时刻
//! 都不删除正式文件，也不把半截内容直接写进正式路径。失败时正式文件保持原样。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SERIAL: AtomicU64 = AtomicU64::new(0);

pub(crate) fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let bytes =
        serde_json::to_vec_pretty(value).map_err(|error| format!("编码 JSON 失败：{error}"))?;
    write_bytes(path, &bytes)
}

pub(crate) fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_bytes_using(path, bytes, replace_file)
}

fn write_bytes_using<F>(path: &Path, bytes: &[u8], replace: F) -> Result<(), String>
where
    F: FnOnce(&Path, &Path) -> Result<(), String>,
{
    if path.file_name().is_none() {
        return Err(format!("保存路径没有文件名：{}", path.display()));
    }
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|error| format!("创建保存目录失败（{}）：{error}", parent.display()))?;

    let (temp, mut file) = create_temp(parent)
        .map_err(|error| format!("创建临时文件失败（{}）：{error}", parent.display()))?;
    let temp_for_replace = temp.clone();
    let outcome = (move || -> Result<(), String> {
        file.write_all(bytes)
            .map_err(|error| format!("写入临时文件失败：{error}"))?;
        file.sync_all()
            .map_err(|error| format!("临时文件刷盘失败：{error}"))?;
        // Windows 的替换要求临时文件和正式文件均不再被本进程占用。
        drop(file);
        replace(&temp_for_replace, path)
    })();

    if outcome.is_err() {
        let _ = fs::remove_file(&temp);
    }
    outcome
}

fn create_temp(parent: &Path) -> std::io::Result<(PathBuf, fs::File)> {
    let pid = std::process::id();
    for _ in 0..128 {
        let serial = TEMP_SERIAL.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".nuitka-save-{pid}-{serial}.tmp"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "找不到可用的临时文件名",
    ))
}

/// 上次进程在写临时文件时被杀死留下的残片。正式文件没有被碰过，残片只会占地方；
/// 单实例启动后由恢复槽调用，清理范围严格限定在它自己的目录和文件名前缀。
pub(crate) fn cleanup_stale_temps(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(".nuitka-save-") && name.ends_with(".tmp") {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(windows)]
fn replace_file(temp: &Path, path: &Path) -> Result<(), String> {
    use windows::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    use windows::core::{HSTRING, PCWSTR};

    let source = HSTRING::from(temp.as_os_str());
    let target = HSTRING::from(path.as_os_str());
    // 同卷的 MoveFileExW 用一次重命名覆盖目标，不经过删除动作。这里不用
    // ReplaceFileW：它可能在替换瞬间让目标路径短暂不可见，并发读取会撞到 NotFound；
    // 工程恢复槽自己的 ACL 也不需要继承。
    //
    // 外部程序恰好打开正式文件时，Windows 可能短暂返回共享冲突。此时旧文件仍完整
    // 留在原处，稍后重试同一次替换即可，不做“删掉再新建”。
    let mut attempt = 0;
    loop {
        let result = unsafe {
            MoveFileExW(
                PCWSTR(source.as_ptr()),
                PCWSTR(target.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        match result {
            Ok(()) => return Ok(()),
            Err(error)
                if attempt < 50
                    && (error.code()
                        == windows::core::HRESULT::from_win32(
                            windows::Win32::Foundation::ERROR_ACCESS_DENIED.0,
                        )
                        || error.code()
                            == windows::core::HRESULT::from_win32(
                                windows::Win32::Foundation::ERROR_SHARING_VIOLATION.0,
                            )
                        || error.code()
                            == windows::core::HRESULT::from_win32(
                                windows::Win32::Foundation::ERROR_LOCK_VIOLATION.0,
                            )) =>
            {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Err(error) => return Err(format!("原子替换正式文件失败：{error}")),
        }
    }
}

#[cfg(not(windows))]
fn replace_file(temp: &Path, path: &Path) -> Result<(), String> {
    fs::rename(temp, path).map_err(|error| format!("原子替换正式文件失败：{error}"))?;
    if let Some(parent) = path.parent()
        && let Ok(dir) = fs::File::open(parent)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nuitka-atomic-{tag}-{}-{}",
            std::process::id(),
            TEMP_SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).expect("建测试目录");
        dir
    }

    fn temp_files(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .expect("读测试目录")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "tmp"))
            .collect()
    }

    #[test]
    fn replaces_existing_file_and_round_trips_json() {
        let dir = temp_dir("replace");
        let path = dir.join("project.json");
        write_json(&path, &json!({"revision": 1, "text": "旧内容"})).expect("首次保存");
        write_json(&path, &json!({"revision": 2, "text": "新内容"})).expect("覆盖保存");
        let value: Value =
            serde_json::from_slice(&fs::read(&path).expect("读文件")).expect("合法 JSON");
        assert_eq!(value, json!({"revision": 2, "text": "新内容"}));
        assert!(temp_files(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn replacement_failure_keeps_old_file_and_removes_temp() {
        let dir = temp_dir("injected-failure");
        let path = dir.join("project.json");
        write_json(&path, &json!({"revision": 1})).expect("写旧版本");
        let error = write_bytes_using(path.as_path(), br#"{"revision":2}"#, |temp, target| {
            // 替换前正式文件仍然存在，临时文件包含了完整的新版本。
            assert_eq!(
                fs::read_to_string(target).expect("旧文件还在"),
                "{\n  \"revision\": 1\n}"
            );
            assert_eq!(
                fs::read_to_string(temp).expect("临时文件完整"),
                r#"{"revision":2}"#
            );
            Err("模拟替换失败".to_string())
        })
        .expect_err("替换失败要向上报错");
        assert!(error.contains("模拟替换失败"));
        let old: Value = serde_json::from_slice(&fs::read(&path).expect("旧文件可读"))
            .expect("旧文件仍是完整 JSON");
        assert_eq!(old, json!({"revision": 1}));
        assert!(temp_files(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn serialization_failure_does_not_touch_existing_file() {
        use std::collections::BTreeMap;
        let dir = temp_dir("serialize-failure");
        let path = dir.join("project.json");
        write_json(&path, &json!({"revision": 1})).expect("写旧版本");
        let mut bad = BTreeMap::new();
        bad.insert(vec![1_u8, 2], "JSON 对象的键必须是字符串");
        assert!(write_json(&path, &bad).is_err());
        let old: Value =
            serde_json::from_slice(&fs::read(&path).expect("读旧文件")).expect("旧文件完整");
        assert_eq!(old, json!({"revision": 1}));
        assert!(temp_files(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_reader_sees_only_complete_snapshots() {
        let dir = temp_dir("reader-stress");
        let path = dir.join("project.json");
        write_json(&path, &json!({"revision": 0, "text": "x".repeat(8192)})).expect("初始版本");
        let stop = Arc::new(AtomicBool::new(false));
        let reader_stop = Arc::clone(&stop);
        let reader_path = path.clone();
        let reader = thread::spawn(move || {
            let mut reads = 0_u32;
            while !reader_stop.load(Ordering::Relaxed) {
                let value: Value = serde_json::from_slice(
                    &fs::read(&reader_path).expect("正式文件不应在替换中短暂消失"),
                )
                .expect("读者不应看到半截 JSON");
                assert!(value["revision"].is_u64());
                assert_eq!(value["text"].as_str().map(str::len), Some(8192));
                reads += 1;
            }
            reads
        });
        for revision in 1..=120_u64 {
            write_json(
                &path,
                &json!({"revision": revision, "text": "x".repeat(8192)}),
            )
            .expect("连续保存");
        }
        stop.store(true, Ordering::Relaxed);
        assert!(reader.join().expect("读者线程不应 panic") > 0);
        assert!(temp_files(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cleanup_only_removes_own_stale_temp_files() {
        let dir = temp_dir("cleanup");
        let old_temp = dir.join(".nuitka-save-999999-7.tmp");
        let keep_project = dir.join("current-project.json");
        let keep_other = dir.join("notes.tmp");
        fs::write(&old_temp, b"half written").expect("写残留临时文件");
        fs::write(&keep_project, b"{}").expect("写正式文件");
        fs::write(&keep_other, "不是本模块的临时文件").expect("写无关文件");
        cleanup_stale_temps(&dir);
        assert!(!old_temp.exists());
        assert!(keep_project.exists());
        assert!(keep_other.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    /// 子进程只负责不停保存；父测试在写入过程中的不同时间点直接终止它。
    #[test]
    fn kill_child_writer() {
        let Some(path) = std::env::var_os("NUITKA_ATOMIC_KILL_TARGET") else {
            return;
        };
        let path = PathBuf::from(path);
        fs::write(path.with_extension("ready"), b"ready").expect("通知父进程孩子已开始写盘");
        let payload = "完整的工程内容-".repeat(40_000);
        let first_revision = std::env::var("NUITKA_ATOMIC_KILL_BASE")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        let mut revision = first_revision;
        loop {
            write_json(
                &path,
                &json!({"revision": revision, "text": payload, "padding": "x".repeat(8192)}),
            )
            .expect("孩子进程保存");
            revision = revision.wrapping_add(1);
        }
    }

    #[test]
    fn force_killing_writer_process_never_exposes_partial_snapshot() {
        use std::process::{Command, Stdio};
        use std::time::Duration;

        let dir = temp_dir("kill-process");
        let path = dir.join("project.json");
        let payload = "完整的工程内容-".repeat(40_000);
        write_json(
            &path,
            &json!({"revision": 0, "text": payload, "padding": "x".repeat(8192)}),
        )
        .expect("写初始快照");
        let exe = std::env::current_exe().expect("定位测试程序");
        let ready = path.with_extension("ready");
        let mut observed_revisions = std::collections::BTreeSet::new();
        for (iteration, delay) in [0_u64, 1, 2, 4, 7, 11, 17, 23].into_iter().enumerate() {
            let base = (iteration as u64 + 1) * 1_000_000;
            let previous_max = observed_revisions.last().copied().unwrap_or(0);
            let _ = fs::remove_file(&ready);
            let mut child = Command::new(&exe)
                .args([
                    "--exact",
                    "nuitka::atomic::tests::kill_child_writer",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env("NUITKA_ATOMIC_KILL_TARGET", &path)
                .env("NUITKA_ATOMIC_KILL_BASE", base.to_string())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("启动保存子进程");
            let started = std::time::Instant::now();
            while !ready.exists() && started.elapsed() < Duration::from_secs(5) {
                thread::sleep(Duration::from_millis(1));
            }
            assert!(ready.exists(), "保存子进程没有开始执行测试循环");
            let writer_started = std::time::Instant::now();
            loop {
                let current: Option<u64> = fs::read(&path).ok().and_then(|bytes| {
                    serde_json::from_slice::<Value>(&bytes)
                        .ok()
                        .and_then(|value| value["revision"].as_u64())
                });
                if current.is_some_and(|revision| revision > previous_max && revision >= base) {
                    break;
                }
                assert!(
                    writer_started.elapsed() < Duration::from_secs(5),
                    "子进程没有提交出可观察的新版本"
                );
                thread::sleep(Duration::from_millis(1));
            }
            thread::sleep(Duration::from_millis(delay));
            child.kill().expect("强制终止子进程");
            let _ = child.wait();
            let value: Value =
                serde_json::from_slice(&fs::read(&path).expect("强制终止后正式文件仍应存在"))
                    .expect("强制终止后不得留下半截 JSON");
            assert_eq!(value["text"].as_str().map(str::len), Some(payload.len()));
            assert_eq!(value["padding"].as_str().map(str::len), Some(8192));
            observed_revisions.insert(value["revision"].as_u64().expect("修订号"));
        }
        assert!(
            observed_revisions.iter().any(|revision| *revision > 0),
            "必须有子进程在终止前真的提交过新版本，才能覆盖写盘途中被杀的情况：{observed_revisions:?}"
        );
        // 子进程刚退出时可能残留只写了一半的临时文件，下一次启动会清掉它们。
        cleanup_stale_temps(&dir);
        assert!(temp_files(&dir).is_empty());
        let final_value: Value =
            serde_json::from_slice(&fs::read(&path).expect("最终正式文件")).expect("最终合法 JSON");
        assert_eq!(
            final_value["text"].as_str().map(str::len),
            Some(payload.len())
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
