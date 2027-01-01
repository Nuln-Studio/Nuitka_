//! 检查更新：从 Gitee / GitHub 的 raw 链接读取仓库根目录的 `versions.json`。
//!
//! 两个地址都拿不到时直接返回错误，由界面提示检查网络并给出发布页入口。
//! 远程内容一律按不可信数据处理：只解析成结构体，不执行、不拼接命令。

use std::process::Stdio;

use semver::Version;

/// Gitee 的 raw 地址（国内访问更稳，先试这个）。
pub(crate) const GITEE_RAW: &str =
    "https://gitee.com/nuln-studio/Nuitka_/raw/master/versions.json";
/// GitHub 的 raw 地址。
pub(crate) const GITHUB_RAW: &str =
    "https://raw.githubusercontent.com/Nuln-Studio/Nuitka_/master/versions.json";

/// 清单格式版本，字段含义变化时递增。
const MANIFEST_SCHEMA: u32 = 1;

struct RawSource {
    id: &'static str,
    label: &'static str,
    raw: &'static str,
}

/// 读取顺序：Gitee → GitHub。
const SOURCES: &[RawSource] = &[
    RawSource {
        id: "gitee",
        label: "Gitee",
        raw: GITEE_RAW,
    },
    RawSource {
        id: "github",
        label: "GitHub",
        raw: GITHUB_RAW,
    },
];

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct RawLinks {
    #[serde(default)]
    pub github: String,
    #[serde(default)]
    pub gitee: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct DownloadLinks {
    #[serde(default)]
    pub github: String,
    #[serde(default)]
    pub gitee: String,
}

/// 已发布 Release 的额外信息：标签、发布页、安装包名和发布日期。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct ReleaseInfo {
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub asset: String,
    #[serde(default)]
    pub gitee: String,
    #[serde(default, rename = "publishedAt")]
    pub published_at: String,
}

/// 版本分类：正式版 / Beta 版是否发布过 Release，以及自编译的 Beta 调试版。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    ReleasePublished,
    ReleaseUnpublished,
    Beta,
    BetaDebug,
}

impl Category {
    fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "release-published" => Some(Self::ReleasePublished),
            "release-unpublished" => Some(Self::ReleaseUnpublished),
            "beta" => Some(Self::Beta),
            "beta-debug" => Some(Self::BetaDebug),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::ReleasePublished => "release-published",
            Self::ReleaseUnpublished => "release-unpublished",
            Self::Beta => "beta",
            Self::BetaDebug => "beta-debug",
        }
    }
}

/// 当前运行的构建类型：清单里带 Release tag 的是 tag 发布版，其余是自编译版。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CurrentKind {
    Release,
    SelfCompiled,
    Unknown,
}

impl CurrentKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::SelfCompiled => "self-compiled",
            Self::Unknown => "unknown",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Release => "tag 发布版",
            Self::SelfCompiled => "自编译版",
            Self::Unknown => "未收录版本",
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Release {
    pub version: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub channel: String,
    /// release-published / release-unpublished / beta / beta-debug
    #[serde(default)]
    pub category: String,
    /// 已发布版本的 Release 信息，未发布时为空
    #[serde(default)]
    pub release: ReleaseInfo,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub download: DownloadLinks,
}

#[derive(Debug, serde::Deserialize)]
struct Manifest {
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    recommended: String,
    #[serde(default)]
    recommendation: String,
    #[serde(default)]
    releases: Vec<Release>,
}

/// 返回给界面的完整检查结果。版本列表已按版本号从新到旧排好。
#[derive(Debug, serde::Serialize)]
pub(crate) struct UpdateCheck {
    pub current_version: String,
    pub latest_version: String,
    pub recommended_version: String,
    pub recommendation: String,
    pub update_available: bool,
    /// 当前版本在清单里识别出的通道：release / self-compiled / unknown
    pub current_kind: String,
    pub current_kind_label: String,
    /// 当前通道实际需要比较的版本：tag 发布版看 recommended，自编译版看 latest
    pub target_version: String,
    pub releases: Vec<Release>,
    /// `gitee` / `github`
    pub source: String,
    pub source_label: String,
    pub source_url: String,
    /// 回退或首个来源失败时的说明，正常时为空
    pub notice: String,
    pub raw: RawLinks,
}

#[derive(Debug)]
struct ParsedManifest {
    latest: String,
    recommended: String,
    recommendation: String,
    update_available: bool,
    current_kind: CurrentKind,
    target_version: String,
    releases: Vec<Release>,
}

fn parse_version(text: &str) -> Result<Version, String> {
    let trimmed = text.trim();
    Version::parse(trimmed).map_err(|_| format!("版本号不合法：{text}"))
}

fn has_release_info(release: &Release) -> bool {
    !release.release.url.trim().is_empty() || !release.release.tag.trim().is_empty()
}

/// 旧清单没写 category 时按版本号和 Release 信息推断，新清单直接校验显式分类。
fn resolve_category(release: &Release) -> Result<Category, String> {
    if !release.category.trim().is_empty() {
        return Category::parse(&release.category).ok_or_else(|| {
            format!(
                "版本 {} 的分类不合法：{}（可选 release-published / release-unpublished / beta / beta-debug）",
                release.version, release.category
            )
        });
    }

    let is_beta = release.channel.eq_ignore_ascii_case("beta")
        || release
            .version
            .to_ascii_lowercase()
            .ends_with("-beta");
    let has_release = has_release_info(release);
    Ok(if is_beta {
        if has_release {
            Category::Beta
        } else {
            Category::BetaDebug
        }
    } else if has_release {
        Category::ReleasePublished
    } else {
        Category::ReleaseUnpublished
    })
}

/// 解析并校验一份版本清单。清单里至少要有 `schema` 和 `releases`。
fn parse_manifest(text: &str, current: &str) -> Result<ParsedManifest, String> {
    let manifest: Manifest = serde_json::from_str(text)
        .map_err(|error| format!("版本清单不是合法的 JSON：{error}"))?;
    if manifest.schema != MANIFEST_SCHEMA {
        return Err(format!(
            "版本清单格式版本不支持：期望 {MANIFEST_SCHEMA}，实际 {}",
            manifest.schema
        ));
    }
    if manifest.releases.is_empty() {
        return Err("版本清单里没有任何版本".to_string());
    }

    let mut releases = manifest.releases;
    let mut parsed: Vec<Version> = Vec::with_capacity(releases.len());
    for release in &mut releases {
        let version = parse_version(&release.version)?;
        if parsed.contains(&version) {
            return Err(format!("版本清单里有重复的版本号：{}", release.version));
        }
        parsed.push(version);
        release.category = resolve_category(release)?.as_str().to_string();
    }

    // 按 semver 从新到旧排，预发布版本（-beta）按 semver 规则参与比较。
    releases.sort_by(|a, b| {
        let left = parse_version(&b.version).unwrap_or_else(|_| Version::new(0, 0, 0));
        let right = parse_version(&a.version).unwrap_or_else(|_| Version::new(0, 0, 0));
        left.cmp(&right)
    });

    let latest = releases[0].version.clone();
    // 推荐的版本必须在清单里；没写或写错时退回最新版。
    let recommended = if !manifest.recommended.trim().is_empty()
        && releases
            .iter()
            .any(|item| item.version == manifest.recommended.trim())
    {
        manifest.recommended.trim().to_string()
    } else {
        latest.clone()
    };
    let release_target = releases
        .iter()
        .find(|item| item.version == recommended && has_release_info(item))
        .map(|item| item.version.clone())
        .or_else(|| {
            releases
                .iter()
                .find(|item| has_release_info(item))
                .map(|item| item.version.clone())
        })
        .unwrap_or_else(|| latest.clone());

    let current_version = parse_version(current)?;
    let current_kind = releases
        .iter()
        .find(|item| item.version == current.trim())
        .map(|item| {
            if has_release_info(item) {
                CurrentKind::Release
            } else {
                CurrentKind::SelfCompiled
            }
        })
        .unwrap_or(CurrentKind::Unknown);
    let target_version = match current_kind {
        // tag 发布版只和最新已发布版比较，不能把源码里的 beta-debug 当成可升级版本。
        CurrentKind::Release => release_target,
        // 自编译版和清单里还没收录的版本看最新源码版。
        CurrentKind::SelfCompiled | CurrentKind::Unknown => latest.clone(),
    };
    let update_available = current_version < parse_version(&target_version)?;

    let recommendation = if manifest.recommendation.trim().is_empty() {
        if update_available {
            format!("推荐升级到 {recommended}：这是版本清单里的最新版本。")
        } else {
            format!("推荐继续使用 {recommended}：当前已是最新版本。")
        }
    } else {
        manifest.recommendation.trim().to_string()
    };

    Ok(ParsedManifest {
        latest,
        recommended,
        recommendation,
        update_available,
        current_kind,
        target_version,
        releases,
    })
}

/// 从远端读文本。用系统自带 curl，与项目其它下载保持同一入口。
fn fetch_remote(url: &str) -> Result<String, String> {
    let output = crate::util::curl()
        .args([
            "-L",
            "--fail",
            "-sS",
            "--max-time",
            "12",
            "--connect-timeout",
            "6",
            // Windows 的 curl 走 schannel，部分网络连不上吊销服务器时会报
            // CRYPT_E_NO_REVOCATION_CHECK（退出码 35）；版本清单只是只读文本，
            // 这里跳过吊销检查，避免明明能上网却读不到 GitHub raw。
            "--ssl-no-revoke",
            "--max-filesize",
            "1048576",
            "-H",
            "Accept: application/json",
            url,
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("无法启动 curl.exe：{error}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!("curl 退出码 {}", output.status.code().unwrap_or(-1))
        } else {
            shorten(detail, 160)
        });
    }

    String::from_utf8(output.stdout).map_err(|_| "远端版本清单不是 UTF-8 文本".to_string())
}

fn shorten(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= limit {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(limit).collect();
    out.push('…');
    out
}

fn finish(
    parsed: ParsedManifest,
    current: &str,
    source: &str,
    source_label: &str,
    source_url: &str,
    notice: String,
) -> UpdateCheck {
    UpdateCheck {
        current_version: current.to_string(),
        latest_version: parsed.latest,
        recommended_version: parsed.recommended,
        recommendation: parsed.recommendation,
        update_available: parsed.update_available,
        current_kind: parsed.current_kind.as_str().to_string(),
        current_kind_label: parsed.current_kind.label().to_string(),
        target_version: parsed.target_version,
        releases: parsed.releases,
        source: source.to_string(),
        source_label: source_label.to_string(),
        source_url: source_url.to_string(),
        notice,
        raw: RawLinks {
            github: GITHUB_RAW.to_string(),
            gitee: GITEE_RAW.to_string(),
        },
    }
}

/// 检查更新：Gitee → GitHub 依次尝试，全部失败时返回错误。
pub(crate) fn check() -> Result<UpdateCheck, String> {
    check_with(fetch_remote)
}

/// 检查更新的主体；把网络读取抽成参数，测试可以注入假的远端而不真的联网。
fn check_with<F>(mut fetch: F) -> Result<UpdateCheck, String>
where
    F: FnMut(&str) -> Result<String, String>,
{
    let current = env!("CARGO_PKG_VERSION");
    let mut failures: Vec<String> = Vec::new();

    for source in SOURCES {
        match fetch(source.raw).and_then(|text| parse_manifest(&text, current)) {
            Ok(parsed) => {
                let notice = if failures.is_empty() {
                    String::new()
                } else {
                    format!(
                        "{} 读取失败，已改用 {} 的版本清单。",
                        failures.join("；"),
                        source.label
                    )
                };
                return Ok(finish(
                    parsed,
                    current,
                    source.id,
                    source.label,
                    source.raw,
                    notice,
                ));
            }
            Err(error) => {
                crate::nuitka::log::write(&format!(
                    "读取 {} 版本清单失败：{error}",
                    source.label
                ));
                failures.push(format!("{}：{}", source.label, error));
            }
        }
    }

    Err(format!("Gitee 与 GitHub 都不可用（{}）", failures.join("；")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_manifest() -> String {
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../versions.json"))
            .expect("仓库根目录的 versions.json 应存在")
    }

    #[test]
    fn repo_manifest_is_valid_and_sorted() {
        let text = repo_manifest();
        let parsed =
            parse_manifest(&text, env!("CARGO_PKG_VERSION")).expect("仓库版本清单应可解析");
        assert_eq!(parsed.latest, "0.5.6-21-beta");
        // 推荐的是最新已发布版本，不是源码里的自编译调试版。
        assert_eq!(parsed.recommended, "0.5.0-13-beta");
        assert_eq!(parsed.current_kind, CurrentKind::SelfCompiled);
        assert_eq!(parsed.target_version, "0.5.6-21-beta");
        assert!(!parsed.update_available);
        assert!(parsed.releases.len() >= 10);
        assert!(!parsed.recommendation.is_empty());

        let versions: Vec<&str> = parsed
            .releases
            .iter()
            .map(|item| item.version.as_str())
            .collect();
        assert_eq!(versions.first().copied(), Some(parsed.latest.as_str()));
        for pair in versions.windows(2) {
            assert!(
                parse_version(pair[0]).unwrap() > parse_version(pair[1]).unwrap(),
                "版本应从新到旧：{} / {}",
                pair[0],
                pair[1]
            );
        }
        assert!(
            parsed
                .releases
                .iter()
                .any(|item| item.version == parsed.recommended)
        );
        assert!(parsed.releases.iter().all(|item| !item.title.is_empty()));

        let by_category = |wanted: &str| -> Vec<&Release> {
            parsed
                .releases
                .iter()
                .filter(|item| item.category == wanted)
                .collect()
        };
        assert_eq!(by_category("release-published").len(), 1);
        assert_eq!(
            by_category("release-published")[0].version,
            "0.1.0"
        );
        assert_eq!(by_category("release-unpublished").len(), 2);
        assert_eq!(by_category("beta").len(), 1);
        assert_eq!(by_category("beta")[0].version, "0.5.0-13-beta");
        assert_eq!(by_category("beta-debug").len(), 10);
        assert!(
            by_category("beta-debug")
                .iter()
                .any(|item| item.version == "0.5.6-21-beta")
        );
        assert!(
            by_category("beta-debug")
                .iter()
                .any(|item| item.version == "0.5.0-14-beta")
        );
        assert!(parsed.releases.iter().all(|item| {
            Category::parse(&item.category).is_some()
        }));

        let beta = by_category("beta")[0];
        assert_eq!(beta.release.tag, "v0.5.0-13-beta");
        assert!(beta.release.url.contains("/releases/tag/v0.5.0-13-beta"));
        assert!(!beta.release.asset.is_empty());
        assert_eq!(beta.release.published_at, "2026-12-26");
        let debug = parsed
            .releases
            .iter()
            .find(|item| item.version == "0.5.6-21-beta")
            .unwrap();
        assert!(debug.release.url.is_empty());
    }

    #[test]
    fn raw_links_cover_gitee_and_github() {
        let urls: Vec<&str> = SOURCES.iter().map(|source| source.raw).collect();
        assert!(urls.iter().any(|url| url.starts_with(
            "https://gitee.com/nuln-studio/Nuitka_/raw/"
        )));
        assert!(urls.iter().any(|url| url.starts_with(
            "https://raw.githubusercontent.com/Nuln-Studio/Nuitka_/"
        )));
        assert!(urls.iter().all(|url| url.ends_with("/versions.json")));
    }

    #[test]
    fn update_available_respects_the_current_channel() {
        let text = repo_manifest();
        // 最新已发布版只和已发布通道比较，不会被更新的自编译源码版催更。
        let release = parse_manifest(&text, "0.5.0-13-beta").unwrap();
        assert_eq!(release.current_kind, CurrentKind::Release);
        assert_eq!(release.target_version, "0.5.0-13-beta");
        assert!(!release.update_available);

        // 自编译版只和最新源码版比较。
        let old_debug = parse_manifest(&text, "0.5.1-19-beta").unwrap();
        assert_eq!(old_debug.current_kind, CurrentKind::SelfCompiled);
        assert_eq!(old_debug.target_version, "0.5.6-21-beta");
        assert!(old_debug.update_available);

        assert!(
            parse_manifest(&text, "0.5.0-14-beta")
                .unwrap()
                .update_available
        );
        assert!(
            parse_manifest(&text, "0.5.0-15-beta")
                .unwrap()
                .update_available
        );
        let latest_debug = parse_manifest(&text, "0.5.6-21-beta").unwrap();
        assert_eq!(latest_debug.target_version, "0.5.6-21-beta");
        assert!(!latest_debug.update_available);

        let unknown = parse_manifest(&text, "0.6.0").unwrap();
        assert_eq!(unknown.current_kind, CurrentKind::Unknown);
        assert_eq!(unknown.target_version, "0.5.6-21-beta");
        assert!(!unknown.update_available);
    }

    #[test]
    fn outdated_tag_release_targets_the_latest_published_version_not_source_beta() {
        let text = r#"{
            "schema": 1,
            "recommended": "2.0.0",
            "releases": [
                {"version":"2.1.0-beta","channel":"beta"},
                {"version":"2.0.0","channel":"stable","release":{"tag":"v2.0.0"}},
                {"version":"1.9.0","channel":"stable","release":{"tag":"v1.9.0"}}
            ]
        }"#;
        let parsed = parse_manifest(text, "1.9.0").unwrap();
        assert_eq!(parsed.current_kind, CurrentKind::Release);
        assert_eq!(parsed.target_version, "2.0.0");
        assert!(parsed.update_available);
        assert!(!parsed.recommendation.contains("2.1.0-beta"));
    }

    #[test]
    fn rejects_manifest_without_releases() {
        let error = parse_manifest(r#"{"schema":1,"releases":[]}"#, "0.1.0").unwrap_err();
        assert!(error.contains("没有任何版本"));
    }

    #[test]
    fn rejects_invalid_version_number() {
        let error = parse_manifest(
            r#"{"schema":1,"releases":[{"version":"not-a-version"}]}"#,
            "0.1.0",
        )
        .unwrap_err();
        assert!(error.contains("版本号不合法"));
    }

    #[test]
    fn rejects_unsupported_schema() {
        let error = parse_manifest(
            r#"{"schema":2,"releases":[{"version":"1.0.0"}]}"#,
            "0.1.0",
        )
        .unwrap_err();
        assert!(error.contains("格式版本"));
    }

    #[test]
    fn rejects_duplicate_versions() {
        let error = parse_manifest(
            r#"{"schema":1,"releases":[{"version":"1.0.0"},{"version":"1.0.0"}]}"#,
            "0.1.0",
        )
        .unwrap_err();
        assert!(error.contains("重复"));
    }

    #[test]
    fn rejects_unknown_category() {
        let error = parse_manifest(
            r#"{"schema":1,"releases":[{"version":"1.0.0","category":"nightly"}]}"#,
            "0.9.0",
        )
        .unwrap_err();
        assert!(error.contains("分类不合法"));
    }

    #[test]
    fn infers_categories_for_legacy_manifests_without_category() {
        let parsed = parse_manifest(
            r#"{"schema":1,"releases":[
                {"version":"1.0.0-beta","channel":"beta"},
                {"version":"0.9.0-beta","channel":"beta","release":{"tag":"v0.9.0-beta"}},
                {"version":"0.8.0","channel":"stable"},
                {"version":"0.7.0","channel":"stable","release":{"url":"https://github.com/Nuln-Studio/Nuitka_/releases/tag/v0.7.0"}}
            ]}"#,
            "0.8.0",
        )
        .unwrap();
        let category_of = |version: &str| {
            parsed
                .releases
                .iter()
                .find(|item| item.version == version)
                .unwrap()
                .category
                .clone()
        };
        assert_eq!(category_of("1.0.0-beta"), "beta-debug");
        assert_eq!(category_of("0.9.0-beta"), "beta");
        assert_eq!(category_of("0.8.0"), "release-unpublished");
        assert_eq!(category_of("0.7.0"), "release-published");
    }

    #[test]
    fn recommendation_falls_back_to_latest() {
        let parsed = parse_manifest(
            r#"{"schema":1,"releases":[{"version":"1.0.0"},{"version":"0.9.0"}]}"#,
            "0.9.0",
        )
        .unwrap();
        assert_eq!(parsed.latest, "1.0.0");
        assert_eq!(parsed.recommended, "1.0.0");
        assert!(parsed.recommendation.contains("推荐升级到 1.0.0"));

        let parsed = parse_manifest(
            r#"{"schema":1,"recommended":"9.9.9","releases":[{"version":"1.0.0"}]}"#,
            "1.0.0",
        )
        .unwrap();
        assert_eq!(parsed.recommended, "1.0.0");
        assert!(parsed.recommendation.contains("当前已是最新版本"));
    }

    const MOCK_MANIFEST: &str = r#"{
        "schema": 1,
        "recommended": "2.0.0",
        "recommendation": "推荐升级到 2.0.0",
        "releases": [
            {"version": "1.0.0", "title": "旧版"},
            {"version": "2.0.0", "title": "新版"}
        ]
    }"#;

    #[test]
    fn uses_the_first_source_when_it_responds() {
        let result = check_with(|url| {
            assert!(url.contains("gitee.com"));
            Ok(MOCK_MANIFEST.to_string())
        })
        .unwrap();
        assert_eq!(result.source, "gitee");
        assert_eq!(result.source_label, "Gitee");
        assert_eq!(result.latest_version, "2.0.0");
        assert_eq!(result.recommended_version, "2.0.0");
        assert_eq!(result.current_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(result.current_kind, "unknown");
        assert_eq!(result.current_kind_label, "未收录版本");
        assert_eq!(result.target_version, "2.0.0");
        assert!(result.update_available);
        assert!(result.notice.is_empty());
        assert_eq!(result.releases[0].version, "2.0.0");
    }

    #[test]
    fn falls_back_to_the_second_source_when_the_first_fails() {
        let mut calls = 0;
        let result = check_with(|url| {
            calls += 1;
            if calls == 1 {
                assert!(url.contains("gitee.com"));
                Err("模拟断网".to_string())
            } else {
                assert!(url.contains("githubusercontent.com"));
                Ok(MOCK_MANIFEST.to_string())
            }
        })
        .unwrap();
        assert_eq!(calls, 2);
        assert_eq!(result.source, "github");
        assert_eq!(result.source_label, "GitHub");
        assert!(result.notice.contains("Gitee"));
        assert!(result.notice.contains("已改用 GitHub"));
    }

    #[test]
    fn errors_when_both_sources_fail() {
        let mut calls = 0;
        let error = check_with(|_| {
            calls += 1;
            Err(format!("失败 {calls}"))
        })
        .unwrap_err();
        assert_eq!(calls, 2);
        assert!(error.contains("Gitee"));
        assert!(error.contains("GitHub"));
        assert!(error.contains("都不可用"));
        assert!(error.contains("失败 1"));
        assert!(error.contains("失败 2"));
    }

    #[test]
    fn errors_when_no_source_returns_a_valid_manifest() {
        let mut calls = 0;
        let error = check_with(|_| {
            calls += 1;
            if calls == 1 {
                Ok("<html>not json</html>".to_string())
            } else {
                Err("超时".to_string())
            }
        })
        .unwrap_err();
        assert_eq!(calls, 2);
        assert!(error.contains("不是合法的 JSON"));
        assert!(error.contains("超时"));
    }
}
