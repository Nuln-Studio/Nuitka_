//! 极端模式的审计产物：体积归因、删除清单与最终报告。

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::atomic;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct VolumeBucket {
    pub name: String,
    pub bytes: u64,
    pub percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct VolumeAttribution {
    pub schema: String,
    pub artifact: String,
    /// directory / file
    pub kind: String,
    pub total_bytes: u64,
    /// 按顶层包/目录聚合，字节从大到小。
    pub buckets: Vec<VolumeBucket>,
    pub generated_unix: u64,
}

impl VolumeAttribution {
    pub(crate) fn from_files(artifact: &Path, kind: &str, files: &[(String, u64)]) -> Self {
        let mut map: BTreeMap<String, u64> = BTreeMap::new();
        let mut total = 0u64;
        for (relative, bytes) in files {
            total = total.saturating_add(*bytes);
            let name = relative.split('/').next().unwrap_or(relative).to_string();
            *map.entry(name).or_default() += *bytes;
        }
        let mut buckets: Vec<VolumeBucket> = map
            .into_iter()
            .map(|(name, bytes)| VolumeBucket {
                percent: if total == 0 {
                    0.0
                } else {
                    (bytes as f64 * 100.0 / total as f64 * 10.0).round() / 10.0
                },
                name,
                bytes,
            })
            .collect();
        buckets.sort_by(|left, right| {
            right
                .bytes
                .cmp(&left.bytes)
                .then(left.name.cmp(&right.name))
        });
        Self {
            schema: "nuitka-rs.forbidden.volume".to_string(),
            artifact: artifact.display().to_string(),
            kind: kind.to_string(),
            total_bytes: total,
            buckets,
            generated_unix: now_unix(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct DeletionEntry {
    pub path: String,
    pub bytes: u64,
    /// 只能是闭包判据、构建元数据、环境声明三类之一。
    pub why: String,
    pub risk: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(crate) struct DeletionManifest {
    pub schema: String,
    pub artifact: String,
    pub profile: String,
    pub entries: Vec<DeletionEntry>,
    pub total_bytes: u64,
    #[serde(default)]
    pub deduplicated: Vec<DedupEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct DedupEntry {
    pub path: String,
    pub linked_to: String,
    pub bytes_saved: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(crate) struct StartupTimes {
    pub cold_ms: u64,
    pub warm_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(crate) struct SizeAndStartup {
    pub bytes: u64,
    pub startup: StartupTimes,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct GateReport {
    pub structure: String,
    pub startup: String,
    pub capability: String,
    pub environment: String,
}

impl Default for GateReport {
    fn default() -> Self {
        Self {
            structure: "skipped".to_string(),
            startup: "skipped".to_string(),
            capability: "skipped".to_string(),
            environment: "skipped".to_string(),
        }
    }
}

impl GateReport {
    pub(crate) fn all_hard_pass(&self) -> bool {
        [
            &self.structure,
            &self.startup,
            &self.capability,
            &self.environment,
        ]
        .iter()
        .all(|status| *status == "pass" || *status == "skipped")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ForbiddenReport {
    pub schema: String,
    pub goal: String,
    pub profile_requested: String,
    pub profile_applied: String,
    pub agreement_version: u32,
    pub target_declared: serde_json::Value,
    pub before: SizeAndStartup,
    pub after: SizeAndStartup,
    pub deleted: Vec<DeletionEntry>,
    pub dynamic_unresolved: Vec<String>,
    pub licenses_touched: Vec<String>,
    pub gate: GateReport,
    pub rolled_back: Vec<String>,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub compile_flags: Vec<String>,
    #[serde(default)]
    pub deduplicated: Vec<DedupEntry>,
    #[serde(default)]
    pub postprocess: String,
    #[serde(default)]
    pub notes: Vec<String>,
    pub summary: String,
}

impl ForbiddenReport {
    pub(crate) fn summary_text(&self) -> String {
        let goal = match self.goal.as_str() {
            "size" => "压体积",
            "speed" => "加速度",
            "balanced" => "均衡",
            other => other,
        };
        let applied = if self.profile_applied == "off" {
            "未生效（已回滚）"
        } else {
            self.profile_applied.as_str()
        };
        let before = self.before.bytes.max(1) as f64;
        let delta = (self.before.bytes as f64 - self.after.bytes as f64) / before * 100.0;
        let mut text = format!(
            "极端模式（目标 {goal} · 请求 {}，实际生效 {applied}）\n体积 {:.1}MB → {:.1}MB（{:+.1}%）· 启动 冷 {}→{}ms / 热 {}→{}ms",
            self.profile_requested,
            self.before.bytes as f64 / 1_048_576.0,
            self.after.bytes as f64 / 1_048_576.0,
            -delta,
            self.before.startup.cold_ms,
            self.after.startup.cold_ms,
            self.before.startup.warm_ms,
            self.after.startup.warm_ms
        );
        if !self.rolled_back.is_empty() {
            text.push_str(&format!(
                "\n{} 未通过门禁，已整档回滚（{}）",
                self.rolled_back.join(" / "),
                self.gate
                    .capability
                    .strip_prefix("fail:")
                    .or_else(|| self.gate.startup.strip_prefix("fail:"))
                    .or_else(|| self.gate.environment.strip_prefix("fail:"))
                    .or_else(|| self.gate.structure.strip_prefix("fail:"))
                    .unwrap_or("见报告")
            ));
        }
        text
    }
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or(0)
}

pub(crate) fn write_report(
    out_dir: &Path,
    name: &str,
    value: &impl Serialize,
) -> Result<(), String> {
    atomic::write_json(&out_dir.join(name), value)
}

pub(crate) fn file_sha256(path: &Path) -> Result<String, String> {
    let bytes =
        std::fs::read(path).map_err(|error| format!("读取 {} 失败：{error}", path.display()))?;
    Ok(super::extreme::sha256_hex(&bytes))
}
