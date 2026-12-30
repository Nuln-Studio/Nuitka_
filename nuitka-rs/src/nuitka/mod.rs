mod env_check;
pub(crate) mod atomic;
pub(crate) mod bootstrap;
pub(crate) mod build;
pub(crate) mod deps;
pub(crate) mod diagnostics;
pub(crate) mod dialog;
pub(crate) mod feedback;
pub(crate) mod fetch;
pub(crate) mod gate;
pub(crate) mod graph;
pub(crate) mod instance;
pub(crate) mod lock;
pub(crate) mod log;
pub(crate) mod msvc_install;
pub(crate) mod path_env;
pub(crate) mod paths;
pub(crate) mod presets;
pub(crate) mod prune;
pub(crate) mod project;
pub(crate) mod python_discovery;
pub(crate) mod report;
pub(crate) mod scangcc;
pub(crate) mod scanmsvc;
pub(crate) mod scannuitka;
pub(crate) mod selfcheck;
pub(crate) mod settings;
pub(crate) mod toolchain;
pub(crate) mod update;
pub(crate) mod extreme;

use crate::error::PythonCandidate;
use crate::error::Result;

pub(crate) use scannuitka::{Nuitka, Requirement};

#[derive(serde::Serialize)]
pub(crate) struct Report {
    pub python: String,
    pub nuitka: String,
    pub compilers: String,
    pub recommendation: String,
    pub selfcheck: String,
    /// 依赖组件（Windows 上的 dependency walker）
    pub components: String,
    /// Nuitka 的 C 编译缓存（clcache）
    pub cache: String,
}

#[derive(serde::Serialize)]
pub(crate) struct EnvStatus {
    pub ready: bool,
    pub verified: bool,
    pub level: String,
    pub python: String,
    pub python_path: String,
    pub nuitka: String,
    pub compiler: String,
    /// "msvc" 或 "gcc"，打包时要据此告诉 Nuitka 用哪个后端
    pub compiler_kind: String,
    pub hint: String,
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

/// 启动向导用的精简状态：只给结论，不给日志。
pub(crate) fn status() -> EnvStatus {
    let python = select_python();
    let nuitkas = select_nuitka();
    let python_version = nuitkas.first().map(|item| item.python_version);

    let (python_text, python_path) = match &python {
        Ok(item) => (
            format!("Python {}", item.version),
            item.path.display().to_string(),
        ),
        Err(_) => ("未找到可用的 Python".to_string(), String::new()),
    };
    let nuitka_text = match nuitkas.first() {
        Some(item) => format!("Nuitka {}", item.version),
        None => "未找到 Nuitka".to_string(),
    };

    let msvcs = scanmsvc::scan();
    let gccs = scangcc::scan();
    // 编译器检测不能依赖「有没有 Python」：还没 Python 时也要如实报出已装的 MSVC，
    // 否则刚装完 MSVC 的用户会看到「未找到可用的编译器」，白装一次
    let probe = python_version.unwrap_or(python_discovery::PyVersion::new(3, 12, 0));
    let auto_msvc = scanmsvc::best(&msvcs, probe);
    // 3.13 起 Nuitka 不收 --mingw64，gcc 一律不参与挑选
    let auto_gcc = python_version
        .filter(|version| toolchain::mingw_ok(*version))
        .and_then(|_| scangcc::best(&gccs));
    // 设置里填了路径就只在那套工具链里挑；对不上就如实显示「缺编译器」，不偷偷换一个
    let wanted = settings::compiler_path();
    let mingw = python_version.map(toolchain::mingw_ok).unwrap_or(true);
    let (msvc, gcc) = match wanted.as_deref() {
        Some(path) => (
            msvcs
                .iter()
                .find(|item| item.matches_path(path) && item.status(probe).is_usable()),
            if mingw {
                gccs.iter()
                    .find(|item| item.matches_path(path) && item.status().is_usable())
            } else {
                None
            },
        ),
        None => (auto_msvc, auto_gcc),
    };
    let compiler_text = msvc
        .map(|item| format!("MSVC {}", item.toolset))
        .or_else(|| gcc.map(|item| format!("gcc {}", item.version)))
        .unwrap_or_else(|| "未找到可用的编译器".to_string());

    let has_python = python.is_ok();
    let has_nuitka = !nuitkas.is_empty();
    let has_compiler = msvc.is_some() || gcc.is_some();
    let recommended = python
        .as_ref()
        .map(env_check::is_recommended)
        .unwrap_or(false);

    let check = paths::base().and_then(|base| selfcheck::load(&base));
    // 老版本写的 selfcheck.json 里没有指纹，指纹对不上就一律当「没验证过」：
    // 五天前那次通过，说明不了换了缓存层之后的今天还能通过。
    let nuitka_version = nuitkas
        .first()
        .map(|item| item.version.to_string())
        .unwrap_or_default();
    let verified = check
        .as_ref()
        .map(|item| item.still_valid(&nuitka_version, &compiler_text))
        .unwrap_or(false);

    let (ready, level, hint) = if has_python && has_nuitka && has_compiler {
        if verified && recommended {
            (true, "优秀", "编译自检通过，可以直接开始打包。".to_string())
        } else if verified {
            (true, "可用", "可以打包，但建议换用 3.11 以上的 Python。".to_string())
        } else {
            let hint = match check.as_ref() {
                // 真没过：把当初的失败原因带出来
                Some(outcome) if !outcome.ok && !outcome.detail.trim().is_empty() => {
                    format!("上次编译自检未通过：{}", shorten(&outcome.detail, 80))
                }
                Some(outcome) if outcome.ok => "上次自检是过了，但那是给旧环境发的通行证\
（编译器、Nuitka 版本或编译缓存变了），现在得重新自检一次才能确认。"
                    .to_string(),
                Some(_) => "上次编译自检未通过，点「准备环境」再验一次。".to_string(),
                None => "还没跑过编译自检，建议点「准备环境」验证一次。".to_string(),
            };
            (true, "待验证", hint)
        }
    } else if has_python && has_nuitka {
        let hint = if wanted.is_some() {
            "设置里选的编译器路径没有对应的可用工具链，回设置里重选一个。".to_string()
        } else if !mingw {
            "这个 Python 版本只能用 MSVC，本机没有可用的 MSVC，换 3.12 可以直接跑。"
                .to_string()
        } else {
            "还差一个可用的编译器，建议先准备环境。".to_string()
        };
        (false, "待完善", hint)
    } else {
        (
            false,
            "需要准备",
            "缺少 Python 或 Nuitka，建议先准备环境。".to_string(),
        )
    };

    EnvStatus {
        ready,
        verified,
        level: level.to_string(),
        python: python_text,
        python_path,
        nuitka: nuitka_text,
        compiler: compiler_text,
        compiler_kind: if let Some(item) = msvc {
            // 带上版本号：Nuitka 的 --msvc=latest 认不出新版本 VS，写死版本反而能过
            format!("msvc:{}.{}", item.toolset.major, item.toolset.minor)
        } else if gcc.is_some() {
            "gcc".to_string()
        } else {
            String::new()
        },
        hint,
    }
}

pub(crate) fn select_python() -> Result<PythonCandidate> {
    env_check::select_python()
}

pub(crate) fn select_nuitka() -> Vec<Nuitka> {
    let mut interpreters = python_discovery::scan(&python_discovery::Policy::default());
    if let Ok(selected) = select_python() {
        interpreters.retain(|python| python.executable == selected.path);
    }
    scannuitka::scan(&interpreters)
}

pub(crate) fn report() -> Report {
    let python = match select_python() {
        Ok(item) => {
            let note = if env_check::is_recommended(&item) {
                ""
            } else {
                "（低于推荐版本 3.11，不推荐）"
            };
            format!(
                "版本 {}，来源 {}，路径 {}{}",
                item.version,
                item.source,
                item.path.display(),
                note
            )
        }
        Err(error) => format!("查找失败：{error}"),
    };
    let nuitkas = select_nuitka();
    let nuitka = if nuitkas.is_empty() {
        "没有找到 Nuitka".to_string()
    } else {
        scannuitka::report(&nuitkas, &Requirement::default())
    };
    let python_version = nuitkas.first().map(|item| item.python_version);
    let nuitka_version = nuitkas
        .first()
        .map(|item| item.version.to_string())
        .unwrap_or_default();
    let (compilers, recommendation, compiler_label) = compiler_sections(python_version);
    let selfcheck_text = match paths::base().and_then(|base| selfcheck::load(&base)) {
        Some(outcome) if !outcome.ok => format!(
            "未通过，编译器 {}，详情：{}",
            outcome.compiler, outcome.detail
        ),
        // 通过了但环境已经不是当时那个环境：这条结论不能挂在那儿当绿灯用
        Some(outcome) if !outcome.still_valid(&nuitka_version, &compiler_label) => format!(
            "上次通过（编译器 {}），但环境已经变了（现在 {} / {} / 缓存{}），\
这条结论作废，建议重新自检",
            outcome.compiler,
            compiler_label,
            if nuitka_version.is_empty() {
                "Nuitka 未知".to_string()
            } else {
                format!("Nuitka {nuitka_version}")
            },
            build::cache_tag_text()
        ),
        Some(outcome) => format!(
            "通过，编译器 {}，详情：{}",
            outcome.compiler, outcome.detail
        ),
        None => "还没有跑过编译自检".to_string(),
    };
    Report {
        python,
        nuitka,
        compilers,
        recommendation,
        selfcheck: selfcheck_text,
        components: components_section(),
        cache: cache_section(),
    }
}

/// Windows 上单文件 / 单目录必须有 dependency walker，缺了 Nuitka 只会吐一句 FATAL。
/// 它由 Nuitka 自己下到缓存目录，所以这里查的是「下过没有」，不是「装没装」。
fn components_section() -> String {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return "读不到 LOCALAPPDATA，无法判断 dependency walker".to_string();
    };
    let root = std::path::PathBuf::from(local)
        .join("Nuitka")
        .join("Nuitka")
        .join("Cache")
        .join("downloads")
        .join("depends");
    let mut arches = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            if entry.path().join("depends.exe").is_file() {
                arches.push(entry.file_name().to_string_lossy().to_string());
            }
        }
    }
    if arches.is_empty() {
        "还没有 dependency walker（depends.exe）。Windows 上单文件 / 单目录必须有它，\
打包时允许自动下载（默许 --assume-yes-for-downloads）才会自动补上，\
否则 Nuitka 会直接 FATAL 退出".to_string()
    } else {
        format!(
            "dependency walker 已就绪（{}），单文件 / 单目录可以正常分析依赖",
            arches.join("、")
        )
    }
}

/// clcache 的状态。这里说的是「有没有缓存可复用」，不是「环境坏没坏」：
/// 新版 MSVC 上它写不进对象文件，打包时会自动绕开，功能不受影响。
fn cache_section() -> String {
    match build::cache_objects() {
        None => "clcache 目录还没建过（第一次打包时会出现），不影响".to_string(),
        Some(0) => "clcache 对象目录是空的，说明它在这台机器上从来没写成功过；\
打包时会自动加 --disable-cache=ccache 绕过去，只是没有缓存可复用".to_string(),
        Some(count) => format!("clcache 有 {count} 个对象在缓存里，正常复用"),
    }
}

fn compiler_sections(python: Option<python_discovery::PyVersion>) -> (String, String, String) {
    let msvcs = scanmsvc::scan();
    let gccs = scangcc::scan();
    if msvcs.is_empty() && gccs.is_empty() {
        return (
            "未发现 MSVC 或 gcc".to_string(),
            String::new(),
            "未检测到编译器".to_string(),
        );
    }
    let mut compilers = String::new();
    if let Some(python) = python {
        compilers.push_str(&format!(
            "判定基准：Python {}，MSVC 需要 >= {}\n",
            python,
            scanmsvc::required(python)
        ));
    }
    compilers.push_str(&scanmsvc::report(&msvcs, python));
    compilers.push_str(&scangcc::report(&gccs));
    let best_msvc = python.and_then(|python| scanmsvc::best(&msvcs, python));
    let best_gcc = scangcc::best(&gccs);
    let recommendation = match python {
        None => "未找到 Nuitka，跳过需求判定".to_string(),
        Some(python) => best_msvc
            .map(|item| format!("MSVC {}{}", item.toolset, item.status(python).hint()))
            .or_else(|| best_gcc.map(|item| format!("gcc {}", item.version)))
            .unwrap_or_else(|| "无可用编译器".to_string()),
    };
    // 指纹里的编译器写法和自检里 `Toolchain.label` 完全一致：MSVC 14.50.35717 / gcc 13.2
    let label = best_msvc
        .map(|item| format!("MSVC {}", item.toolset))
        .or_else(|| best_gcc.map(|item| format!("gcc {}", item.version)))
        .unwrap_or_else(|| "未检测到编译器".to_string());
    (compilers, recommendation, label)
}

#[cfg(test)]
mod tests {
    use super::python_discovery;
    use super::scangcc;
    use super::scanmsvc;
    use super::scannuitka;

    #[test]
    fn each_component_scans_on_its_own() {
        let pythons = python_discovery::scan(&python_discovery::Policy::default());
        assert!(pythons.iter().all(|item| item.executable.is_file()));

        let nuitkas = scannuitka::scan(&pythons);
        assert!(nuitkas.iter().all(|item| item.version.major > 0));

        let msvcs = scanmsvc::scan();
        assert!(msvcs.iter().all(|item| item.path.is_file()));

        let gccs = scangcc::scan();
        assert!(gccs.iter().all(|item| item.path.is_file()));

        // 具体数量取决于本机装了什么工具链；CI 上跳过，避免因为“没装 gcc”误报
        if std::env::var_os("CI").is_none() {
            assert_eq!(msvcs.len(), 1);
            assert!(!gccs.is_empty());
        }
    }
}
