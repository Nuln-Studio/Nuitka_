//! 当前工程的自动恢复快照。
//!
//! 这里不管理多工程，也不替代用户主动导出的配置：整个程序只维护一个恢复槽。
//! 前端每次有效编辑提交完整快照，后端串行、原子地替换；菜单正常退出不参与保存时机。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::settings::Form;
use super::{atomic, log, paths};

pub(crate) const PROJECT_SCHEMA: &str = "nuitka-rs.project";
/// v2 开始保存图形模式的完整选中积木及值；v1 只有顺序，仍须能读回来恢复。
pub(crate) const PROJECT_VERSION: u32 = 2;
const OLDEST_SUPPORTED_VERSION: u32 = 1;
pub(crate) const CLOSE_FLUSH_EVENT: &str = "project:flush-before-close";

static QUARANTINE_SERIAL: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct GraphBlock {
    pub id: String,
    /// 开关是布尔值，文本/路径是字符串，列表是数组；保留空字符串，不能按空值丢弃。
    #[serde(default)]
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub(crate) struct GraphSnapshot {
    /// 图形模式搭建区里的积木顺序。只保存影响命令拼接顺序的已有积木 id。
    #[serde(default)]
    pub order: Vec<String>,
    /// 选中积木的完整值。表单装不下的图形专有积木、空值积木都靠这里还原。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<GraphBlock>,
}

/// 前端提交的工程内容。版本号、修订号和保存时间由后端填写。
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ProjectInput {
    pub form: Form,
    #[serde(default)]
    pub graph: GraphSnapshot,
}

/// 正式文件里的完整记录。导出配置的 Bundle 保持独立，互不混用。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ProjectSnapshot {
    pub schema: String,
    pub version: u32,
    /// 每次成功提交递增。只允许大于已提交修订号的写入。
    pub revision: u64,
    /// Unix 秒，仅供显示和排查，不参与新旧判断。
    pub saved_unix: u64,
    pub form: Form,
    #[serde(default)]
    pub graph: GraphSnapshot,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct LoadedProject {
    pub project: Option<ProjectSnapshot>,
    /// loaded / legacy / empty / recovered / blocked
    pub state: String,
    pub notice: Option<String>,
    /// 为 true 时禁止自动保存，避免覆盖读不懂或读不到的原文件。
    pub blocked: bool,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SaveReceipt {
    pub revision: u64,
    pub saved_unix: u64,
}

pub(crate) fn default_path() -> Option<PathBuf> {
    paths::private_root().map(|root| root.join("recovery").join("current-project.json"))
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

fn blocked(path: &Path, state: &str, notice: String) -> LoadedProject {
    LoadedProject {
        project: None,
        state: state.to_string(),
        notice: Some(notice),
        blocked: true,
        path: path.display().to_string(),
    }
}

fn legacy_snapshot(form: Form) -> ProjectSnapshot {
    ProjectSnapshot {
        schema: PROJECT_SCHEMA.to_string(),
        version: PROJECT_VERSION,
        revision: 0,
        saved_unix: 0,
        form,
        graph: GraphSnapshot::default(),
    }
}

fn parse_snapshot(bytes: &[u8]) -> Result<ProjectSnapshot, String> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|error| format!("JSON 格式错误：{error}"))?;
    let schema = value.get("schema").and_then(|item| item.as_str());
    if schema != Some(PROJECT_SCHEMA) {
        return Err("不是 Nuitka++ 的工程快照".to_string());
    }
    let version = value.get("version").and_then(|item| item.as_u64());
    if !matches!(version, Some(version) if (u64::from(OLDEST_SUPPORTED_VERSION)..=u64::from(PROJECT_VERSION)).contains(&version))
    {
        return Err("工程快照版本不是当前支持的版本".to_string());
    }
    serde_json::from_value(value).map_err(|error| format!("工程字段不完整：{error}"))
}

fn quarantine(path: &Path) -> Result<PathBuf, String> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let now = unix_now();
    for _ in 0..128 {
        let serial = QUARANTINE_SERIAL.fetch_add(1, Ordering::Relaxed);
        let backup = parent.join(format!("current-project.corrupt-{now}-{serial}.json"));
        if backup.exists() {
            continue;
        }
        fs::rename(path, &backup)
            .map_err(|error| format!("另存损坏快照失败（{}）：{error}", backup.display()))?;
        return Ok(backup);
    }
    Err("找不到可用的损坏快照备份文件名".to_string())
}

fn inspect(path: &Path, legacy: Option<Form>) -> LoadedProject {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return match legacy {
                Some(form) => LoadedProject {
                    project: Some(legacy_snapshot(form)),
                    state: "legacy".to_string(),
                    notice: None,
                    blocked: false,
                    path: path.display().to_string(),
                },
                None => LoadedProject {
                    project: None,
                    state: "empty".to_string(),
                    notice: None,
                    blocked: false,
                    path: path.display().to_string(),
                },
            };
        }
        Err(error) => {
            return blocked(
                path,
                "blocked",
                format!(
                    "读取工程快照失败（{}）。为避免覆盖原文件，自动保存已暂停。",
                    error
                ),
            );
        }
    };

    // 先只判断版本：较新程序写的文件，旧程序既不解析，也不得改名或覆盖。
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes)
        && value.get("schema").and_then(|item| item.as_str()) == Some(PROJECT_SCHEMA)
        && let Some(version) = value.get("version").and_then(|item| item.as_u64())
        && version > u64::from(PROJECT_VERSION)
    {
        return blocked(
            path,
            "blocked",
            format!(
                "工程快照来自更新版本（v{version}，当前只支持 v{PROJECT_VERSION}）。原文件保持不动，自动保存已暂停，请升级 Nuitka++ 后再打开。"
            ),
        );
    }

    match parse_snapshot(&bytes) {
        Ok(project) => LoadedProject {
            project: Some(project),
            state: "loaded".to_string(),
            notice: None,
            blocked: false,
            path: path.display().to_string(),
        },
        Err(reason) => {
            let backup = match quarantine(path) {
                Ok(backup) => backup,
                Err(error) => {
                    return blocked(
                        path,
                        "blocked",
                        format!(
                            "工程快照损坏（{reason}），且无法另存原文件（{error}）。自动保存已暂停，原文件没有被覆盖。"
                        ),
                    );
                }
            };
            log::error(&format!(
                "工程快照不可用（{reason}），原文件已另存为 {}",
                backup.display()
            ));
            let tail = format!("受损的原文件已保留为 {}", backup.display());
            match legacy {
                Some(form) => LoadedProject {
                    project: Some(legacy_snapshot(form)),
                    state: "recovered".to_string(),
                    notice: Some(format!(
                        "工程快照无法读取（{reason}），{tail}；这次先恢复旧版记住的项目配置。"
                    )),
                    blocked: false,
                    path: path.display().to_string(),
                },
                None => LoadedProject {
                    project: None,
                    state: "recovered".to_string(),
                    notice: Some(format!(
                        "工程快照无法读取（{reason}），{tail}；这次从空白工程开始。"
                    )),
                    blocked: false,
                    path: path.display().to_string(),
                },
            }
        }
    }
}

struct StoreState {
    loaded: LoadedProject,
    path: Option<PathBuf>,
    committed_revision: u64,
    blocked_reason: Option<String>,
}

pub(crate) struct ProjectStore {
    inner: Mutex<StoreState>,
    closing: AtomicU8,
}

impl ProjectStore {
    pub(crate) fn open(path: Option<PathBuf>, legacy: Option<Form>) -> Self {
        let (loaded, path, committed_revision, blocked_reason) = match path {
            Some(path) => {
                if let Some(parent) = path.parent() {
                    atomic::cleanup_stale_temps(parent);
                }
                let loaded = inspect(&path, legacy);
                let committed_revision = loaded
                    .project
                    .as_ref()
                    .map(|item| item.revision)
                    .unwrap_or(0);
                let blocked_reason = loaded
                    .blocked
                    .then(|| loaded.notice.clone().unwrap_or_default());
                (loaded, Some(path), committed_revision, blocked_reason)
            }
            None => {
                let notice =
                    "找不到本机的应用数据目录（LOCALAPPDATA），无法自动保存工程。".to_string();
                let loaded = LoadedProject {
                    project: None,
                    state: "blocked".to_string(),
                    notice: Some(notice.clone()),
                    blocked: true,
                    path: String::new(),
                };
                (loaded, None, 0, Some(notice))
            }
        };
        Self {
            inner: Mutex::new(StoreState {
                loaded,
                path,
                committed_revision,
                blocked_reason,
            }),
            closing: AtomicU8::new(0),
        }
    }

    pub(crate) fn load(&self) -> LoadedProject {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .loaded
            .clone()
    }

    /// 修订号必须严格递增；只有原子替换完成后才推进已提交修订号。
    /// 保存失败时修订号保持不动，因此同一修订号可以直接重试。
    pub(crate) fn save(&self, revision: u64, input: ProjectInput) -> Result<SaveReceipt, String> {
        let mut state = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(reason) = state.blocked_reason.as_deref() {
            return Err(reason.to_string());
        }
        if revision < state.committed_revision {
            return Err(format!(
                "忽略了过期的工程快照（提交 {}，已保存 {}）",
                revision, state.committed_revision
            ));
        }
        // 上一次其实已经提交成功，只是确认消息在途中丢失：同一修订号的幂等重试
        // 直接返回原回执，既不重写，也不让前端把已经保存的内容一直当成失败。
        if revision == state.committed_revision {
            let saved_unix = state
                .loaded
                .project
                .as_ref()
                .map(|snapshot| snapshot.saved_unix)
                .unwrap_or(0);
            return Ok(SaveReceipt {
                revision,
                saved_unix,
            });
        }
        let Some(path) = state.path.as_ref() else {
            return Err("找不到工程恢复文件的位置".to_string());
        };
        let saved_unix = unix_now();
        let snapshot = ProjectSnapshot {
            schema: PROJECT_SCHEMA.to_string(),
            version: PROJECT_VERSION,
            revision,
            saved_unix,
            form: input.form,
            graph: input.graph,
        };
        atomic::write_json(path, &snapshot)
            .map_err(|error| format!("写入工程快照失败：{error}"))?;
        state.committed_revision = revision;
        state.loaded.project = Some(snapshot);
        state.loaded.state = "loaded".to_string();
        state.loaded.blocked = false;
        Ok(SaveReceipt {
            revision,
            saved_unix,
        })
    }

    /// 0 = 可关闭，1 = 已请求前端提交最后一次并等待，2 = 本次放行。
    pub(crate) fn request_close(&self) -> CloseDecision {
        match self
            .closing
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => CloseDecision::Flush,
            Err(1) => CloseDecision::Wait,
            Err(_) => CloseDecision::Allow,
        }
    }

    /// 前端已经提交完毕（包括自动保存关闭或写入失败的情况）后放行关闭。
    pub(crate) fn confirm_close(&self) -> bool {
        self.closing.swap(2, Ordering::AcqRel) == 1
    }

    /// 渲染进程没有响应时不让窗口永远关不掉；已有的原子快照仍保持完整。
    pub(crate) fn timeout_allow_close(&self) -> bool {
        self.closing
            .compare_exchange(1, 2, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloseDecision {
    Flush,
    Wait,
    Allow,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nuitka-project-{tag}-{}-{}",
            std::process::id(),
            QUARANTINE_SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).expect("建测试目录");
        dir
    }

    fn input(script: &str, order: &[&str]) -> ProjectInput {
        ProjectInput {
            form: Form {
                script: script.to_string(),
                name: "演示工程".to_string(),
                extra: "--lto=no --demo-value".to_string(),
                jobs: 6,
                ..Form::default()
            },
            graph: GraphSnapshot {
                order: order.iter().map(|item| item.to_string()).collect(),
                blocks: Vec::new(),
            },
        }
    }

    #[test]
    fn saves_and_loads_complete_snapshot_with_graph_order() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("recovery").join("current-project.json");
        let store = ProjectStore::open(Some(path.clone()), None);
        let receipt = store
            .save(
                1,
                input("C:\\demo\\main.py", &["onefile", "lto", "include-pkg"]),
            )
            .expect("首次保存");
        assert_eq!(receipt.revision, 1);
        assert!(receipt.saved_unix > 0);

        let reopened = ProjectStore::open(Some(path.clone()), None).load();
        assert_eq!(reopened.state, "loaded");
        assert!(!reopened.blocked);
        let project = reopened.project.expect("读到工程");
        assert_eq!(project.revision, 1);
        assert_eq!(project.form.script, "C:\\demo\\main.py");
        assert_eq!(project.form.extra, "--lto=no --demo-value");
        assert_eq!(project.form.jobs, 6);
        assert_eq!(project.graph.order, vec!["onefile", "lto", "include-pkg"]);
        assert!(project.graph.blocks.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn v2_snapshot_keeps_graph_only_blocks_and_empty_values() {
        let dir = temp_dir("graph-blocks");
        let path = dir.join("recovery").join("current-project.json");
        let store = ProjectStore::open(Some(path.clone()), None);
        let mut project = input("C:\\demo\\main.py", &["icon", "raw:--exclude-dlls", "uac"]);
        project.graph.blocks = vec![
            GraphBlock {
                id: "icon".to_string(),
                value: json!(""),
            },
            GraphBlock {
                id: "raw:--exclude-dlls".to_string(),
                value: json!(""),
            },
            GraphBlock {
                id: "uac".to_string(),
                value: json!(true),
            },
        ];
        store.save(1, project).expect("保存完整图形工程");
        let loaded = ProjectStore::open(Some(path.clone()), None).load();
        let snapshot = loaded.project.expect("读回快照");
        assert_eq!(snapshot.version, PROJECT_VERSION);
        assert_eq!(snapshot.graph.blocks.len(), 3);
        assert_eq!(snapshot.graph.blocks[0].value, json!(""));
        assert_eq!(snapshot.graph.blocks[1].id, "raw:--exclude-dlls");
        assert_eq!(snapshot.graph.blocks[2].value, json!(true));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn v1_snapshot_without_blocks_remains_readable_and_upgrades_on_next_save() {
        let dir = temp_dir("v1-compat");
        let path = dir.join("recovery").join("current-project.json");
        fs::create_dir_all(path.parent().expect("父目录")).expect("建目录");
        let old = json!({
            "schema": PROJECT_SCHEMA,
            "version": 1,
            "revision": 8,
            "saved_unix": 123,
            "form": Form::default(),
            "graph": {
                "order": ["onefile", "icon", "raw:--follow-stdlib"]
            }
        });
        fs::write(&path, serde_json::to_vec_pretty(&old).expect("编码")).expect("写旧快照");
        let store = ProjectStore::open(Some(path.clone()), None);
        let loaded = store.load();
        assert_eq!(loaded.state, "loaded");
        let snapshot = loaded.project.expect("旧快照仍可读");
        assert_eq!(snapshot.version, 1);
        assert_eq!(
            snapshot.graph.order,
            vec!["onefile", "icon", "raw:--follow-stdlib"]
        );
        assert!(snapshot.graph.blocks.is_empty());

        let mut next = input("new.py", &["onefile", "icon", "raw:--follow-stdlib"]);
        next.graph.blocks = vec![
            GraphBlock {
                id: "onefile".to_string(),
                value: json!(true),
            },
            GraphBlock {
                id: "icon".to_string(),
                value: json!(""),
            },
            GraphBlock {
                id: "raw:--follow-stdlib".to_string(),
                value: json!(""),
            },
        ];
        store.save(9, next).expect("下一次保存升级为 v2");
        let saved: Value =
            serde_json::from_slice(&fs::read(&path).expect("读新快照")).expect("合法 JSON");
        assert_eq!(saved["version"], PROJECT_VERSION);
        assert_eq!(saved["graph"]["blocks"].as_array().map(Vec::len), Some(3));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_form_is_read_but_not_written_during_inspection() {
        let dir = temp_dir("legacy");
        let path = dir.join("recovery").join("current-project.json");
        let legacy = Form {
            script: "C:\\old\\main.py".to_string(),
            ..Form::default()
        };
        let store = ProjectStore::open(Some(path.clone()), Some(legacy));
        let loaded = store.load();
        assert_eq!(loaded.state, "legacy");
        assert_eq!(
            loaded.project.expect("读到旧工程").form.script,
            "C:\\old\\main.py"
        );
        assert!(!path.exists(), "只读加载不应立刻写新快照");

        // 迁移后的第一次修改才写入新恢复槽。
        store
            .save(1, input("C:\\old\\main.py", &["onefile"]))
            .expect("迁移保存");
        assert!(path.is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lower_revision_cannot_overwrite_newer_snapshot() {
        let dir = temp_dir("revision");
        let path = dir.join("recovery").join("current-project.json");
        let store = ProjectStore::open(Some(path.clone()), None);
        let first_receipt = store
            .save(4, input("first.py", &["onefile"]))
            .expect("保存新版本");
        let error = store
            .save(3, input("stale.py", &["onefile"]))
            .expect_err("旧修订必须被拒绝");
        assert!(error.contains("过期"), "{error}");
        let on_disk: ProjectSnapshot =
            serde_json::from_slice(&fs::read(&path).expect("读快照")).expect("解析快照");
        assert_eq!(on_disk.revision, 4);
        assert_eq!(on_disk.form.script, "first.py");

        let retried = store
            .save(4, input("first.py", &["onefile"]))
            .expect("同一修订号重试是幂等的");
        assert_eq!(retried.revision, first_receipt.revision);
        assert_eq!(retried.saved_unix, first_receipt.saved_unix);

        store
            .save(9, input("skipped.py", &["onefile"]))
            .expect("提交可以跳过中间修订号");
        let on_disk: ProjectSnapshot =
            serde_json::from_slice(&fs::read(&path).expect("读快照")).expect("解析快照");
        assert_eq!(on_disk.revision, 9);
        assert_eq!(on_disk.form.script, "skipped.py");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn newer_schema_is_left_untouched_and_blocks_writes() {
        let dir = temp_dir("newer");
        let path = dir.join("recovery").join("current-project.json");
        fs::create_dir_all(path.parent().expect("父目录")).expect("建目录");
        let original = json!({
            "schema": PROJECT_SCHEMA,
            "version": 99,
            "revision": 12,
            "future_field": " newer app wrote this "
        });
        let original_text = serde_json::to_string_pretty(&original).expect("编码");
        fs::write(&path, &original_text).expect("写未来版本");
        let legacy = Form {
            script: "old.py".to_string(),
            ..Form::default()
        };
        let store = ProjectStore::open(Some(path.clone()), Some(legacy));
        let loaded = store.load();
        assert!(loaded.blocked);
        assert_eq!(loaded.state, "blocked");
        assert!(loaded.project.is_none());
        assert!(loaded.notice.expect("有提示").contains("v99"));
        assert!(store.save(13, input("new.py", &[])).is_err());
        assert_eq!(
            fs::read_to_string(&path).expect("原文件可读"),
            original_text
        );
        assert_eq!(
            fs::read_dir(path.parent().expect("父目录"))
                .expect("列目录")
                .count(),
            1
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_snapshot_is_quarantined_before_legacy_fallback_can_save() {
        let dir = temp_dir("corrupt");
        let path = dir.join("recovery").join("current-project.json");
        fs::create_dir_all(path.parent().expect("父目录")).expect("建目录");
        fs::write(&path, b"{ definitely not json").expect("写坏快照");
        let legacy = Form {
            script: "C:\\legacy\\main.py".to_string(),
            ..Form::default()
        };
        let store = ProjectStore::open(Some(path.clone()), Some(legacy));
        let loaded = store.load();
        assert_eq!(loaded.state, "recovered");
        assert!(!loaded.blocked);
        assert_eq!(
            loaded.project.expect("回退旧配置").form.script,
            "C:\\legacy\\main.py"
        );
        assert!(loaded.notice.expect("有恢复提示").contains("保留"));

        let backups: Vec<PathBuf> = fs::read_dir(path.parent().expect("父目录"))
            .expect("列目录")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|entry| {
                entry.file_name().is_some_and(|name| {
                    name.to_string_lossy().ends_with(".json")
                        && name.to_string_lossy() != "current-project.json"
                })
            })
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(
            fs::read(&backups[0]).expect("备份可读"),
            b"{ definitely not json"
        );

        store
            .save(1, input("new.py", &["onefile"]))
            .expect("可写新的有效快照");
        let value: Value =
            serde_json::from_slice(&fs::read(&path).expect("读正式快照")).expect("合法 JSON");
        assert_eq!(value["version"], 2);
        assert_eq!(
            fs::read(&backups[0]).expect("备份仍在"),
            b"{ definitely not json"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn close_request_gets_one_flush_chance_and_a_timeout_release() {
        let store = ProjectStore::open(None, None);
        assert_eq!(store.request_close(), CloseDecision::Flush);
        assert_eq!(store.request_close(), CloseDecision::Wait);
        assert!(store.timeout_allow_close());
        assert_eq!(store.request_close(), CloseDecision::Allow);

        let confirmed = ProjectStore::open(None, None);
        assert_eq!(confirmed.request_close(), CloseDecision::Flush);
        assert!(confirmed.confirm_close());
        assert_eq!(confirmed.request_close(), CloseDecision::Allow);
    }

    #[test]
    fn startup_removes_only_crash_leftovers_in_recovery_directory() {
        let dir = temp_dir("cleanup-on-open");
        let recovery = dir.join("recovery");
        fs::create_dir_all(&recovery).expect("建恢复目录");
        let leftover = recovery.join(".nuitka-save-12345-9.tmp");
        fs::write(&leftover, b"truncated").expect("写残留临时文件");
        let path = recovery.join("current-project.json");
        let store = ProjectStore::open(Some(path.clone()), None);
        assert_eq!(store.load().state, "empty");
        assert!(!leftover.exists());
        store
            .save(1, input("clean.py", &["onefile"]))
            .expect("正常保存");
        assert!(path.is_file());
        assert_eq!(fs::read_dir(&recovery).expect("列目录").count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    // 这里要的就是“清掉只读属性”，clippy 担心的 ACL 场景在测试临时文件上不存在
    #[allow(clippy::permissions_set_readonly_false)]
    fn failed_commit_does_not_advance_revision_and_can_retry_the_same_snapshot() {
        let dir = temp_dir("write-failure");
        let path = dir.join("recovery").join("current-project.json");
        let store = ProjectStore::open(Some(path.clone()), None);
        store
            .save(1, input("good.py", &["onefile"]))
            .expect("先提交一个好版本");
        let mut permissions = fs::metadata(&path).expect("读权限").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions.clone()).expect("设置只读以模拟写盘失败");

        let error = store
            .save(2, input("not-saved.py", &["onefile"]))
            .expect_err("正式文件不可替换时必须报错");
        assert!(error.contains("写入工程快照失败"), "{error}");
        let old: ProjectSnapshot =
            serde_json::from_slice(&fs::read(&path).expect("旧版本仍可读")).expect("旧版本完整");
        assert_eq!(old.revision, 1);
        assert_eq!(old.form.script, "good.py");

        permissions.set_readonly(false);
        fs::set_permissions(&path, permissions).expect("恢复可写以重试");
        store
            .save(2, input("now-saved.py", &["onefile"]))
            .expect("同修订号可直接重试");
        let current: ProjectSnapshot =
            serde_json::from_slice(&fs::read(&path).expect("读新版本")).expect("新版本完整");
        assert_eq!(current.revision, 2);
        assert_eq!(current.form.script, "now-saved.py");
        assert_eq!(
            fs::read_dir(path.parent().expect("父目录"))
                .expect("列目录")
                .count(),
            1
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
