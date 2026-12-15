//! Locate Stockfish (and other UCI engines) on the machine.
//!
//! Search order: `--engine`, `STOCKFISH_PATH`, common install folders (and the
//! engine managed by the app), then `stockfish` on `PATH`.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

/// Executable names Stockfish ships under on Windows, plus the plain name.
pub const ENGINE_NAMES: &[&str] = &[
    "stockfish",
    "stockfish.exe",
    "stockfish-windows-x86-64-avx2.exe",
    "stockfish-windows-x86-64-avx512.exe",
    "stockfish-windows-x86-64-universal.exe",
    "stockfish-windows-x86-64.exe",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredEngine {
    pub path: PathBuf,
    pub label: String,
}

/// Folder where the bootstrap installer puts its downloaded Stockfish.
pub fn managed_engine_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|dir| dir.join("chess-position-analyzer").join("engine"))
}

/// Full path of the engine installed by the app's automatic setup.
pub fn managed_engine_path() -> Option<PathBuf> {
    managed_engine_dir().map(|dir| {
        dir.join(if cfg!(windows) {
            "stockfish.exe"
        } else {
            "stockfish"
        })
    })
}

/// Directory where Stockfish releases are installed by default on Windows.
#[cfg(windows)]
fn windows_local_dir(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("LOCALAPPDATA")
        .filter(|s| !s.trim().is_empty())
        .map(|local| PathBuf::from(local).join("Programs").join("Stockfish"))
}

fn platform_engine_names() -> &'static [&'static str] {
    if cfg!(windows) {
        ENGINE_NAMES
    } else {
        &["stockfish"]
    }
}

/// Candidate engine paths in the order they should be tried. Only paths that
/// exist should be used by the caller.
pub fn candidate_engine_files(
    env: &dyn Fn(&str) -> Option<String>,
    managed_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    // `env` is only consulted by the Windows candidate list.
    #[cfg(not(windows))]
    let _ = env;

    #[cfg(windows)]
    {
        if let Some(base) = windows_local_dir(env) {
            for name in ENGINE_NAMES {
                candidates.push(base.join(name));
            }
            for sub in ["Stockfish 19", "Stockfish 18", "Stockfish"] {
                for name in ENGINE_NAMES {
                    candidates.push(base.join(sub).join(name));
                }
            }
        }
        if let Some(pf) = env("ProgramFiles").filter(|s| !s.trim().is_empty()) {
            for name in ENGINE_NAMES {
                candidates.push(PathBuf::from(&pf).join("Stockfish").join(name));
            }
        }
    }

    #[cfg(not(windows))]
    {
        for dir in [
            "/usr/bin",
            "/usr/local/bin",
            "/usr/games",
            "/opt/homebrew/bin",
            "/opt/local/bin",
            "/snap/bin",
        ] {
            candidates.push(Path::new(dir).join("stockfish"));
        }
    }

    if let Some(dir) = managed_dir {
        for name in platform_engine_names() {
            candidates.push(dir.join(name));
        }
    }

    candidates
}

fn path_extensions() -> Vec<String> {
    #[cfg(windows)]
    {
        let raw = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_owned());
        let mut exts: Vec<String> = raw
            .split(';')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect();
        if exts.is_empty() {
            exts.push(".EXE".to_owned());
        }
        exts
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Resolve `spec` (a path or a bare command name) against `path_var`.
pub fn resolve_executable(spec: &str, path_var: Option<&OsStr>) -> Option<PathBuf> {
    resolve_executable_with_exts(spec, path_var, &path_extensions())
}

fn resolve_executable_with_exts(
    spec: &str,
    path_var: Option<&OsStr>,
    extensions: &[String],
) -> Option<PathBuf> {
    let spec = spec.trim();
    if spec.is_empty() {
        return None;
    }

    let direct = Path::new(spec);
    if direct.is_file() {
        return Some(direct.to_path_buf());
    }

    let path_var = path_var?;
    for dir in std::env::split_paths(path_var) {
        // On Windows a bare name such as "stockfish" may omit ".exe".
        for ext in extensions {
            let candidate = dir.join(format!("{spec}{ext}"));
            if candidate.is_file() {
                return Some(fs::canonicalize(&candidate).unwrap_or(candidate));
            }
        }
        let candidate = dir.join(spec);
        if candidate.is_file() {
            return Some(fs::canonicalize(&candidate).unwrap_or(candidate));
        }
    }
    None
}

/// A short human-readable name for an engine path.
pub fn engine_label(path: &Path) -> String {
    let file = path
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or("engine");
    let stem = if file.len() > 4 && file[file.len() - 4..].eq_ignore_ascii_case(".exe") {
        &file[..file.len() - 4]
    } else {
        file
    };
    let parent = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|p| p.to_str())
        .unwrap_or("");

    if parent.eq_ignore_ascii_case("bin") {
        "Stockfish".to_owned()
    } else if (parent.eq_ignore_ascii_case("engine") || parent.is_empty())
        && stem.eq_ignore_ascii_case("stockfish")
    {
        "Stockfish (auto-installed)".to_owned()
    } else if parent.is_empty() {
        stem.to_owned()
    } else {
        format!("{parent} · {stem}")
    }
}

fn push_unique(engines: &mut Vec<DiscoveredEngine>, seen: &mut Vec<PathBuf>, path: PathBuf) {
    let key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    if seen.contains(&key) {
        return;
    }
    seen.push(key);
    engines.push(DiscoveredEngine {
        label: engine_label(&path),
        path,
    });
}

/// Combine the engines found through each discovery step into one ordered,
/// deduplicated list.
pub fn collect_engines(
    explicit: Option<PathBuf>,
    env_engine: Option<PathBuf>,
    candidates: impl IntoIterator<Item = PathBuf>,
    path_engine: Option<PathBuf>,
) -> Vec<DiscoveredEngine> {
    let mut engines = Vec::new();
    let mut seen = Vec::new();
    if let Some(path) = explicit {
        push_unique(&mut engines, &mut seen, path);
    }
    if let Some(path) = env_engine {
        push_unique(&mut engines, &mut seen, path);
    }
    for path in candidates {
        if path.is_file() {
            push_unique(&mut engines, &mut seen, path);
        }
    }
    if let Some(path) = path_engine {
        push_unique(&mut engines, &mut seen, path);
    }
    engines
}

/// Discover engines from the current process environment.
///
/// Returns the engines in preference order plus any warnings (for example an
/// `--engine` path that does not exist).
pub fn discover_engines(explicit: Option<&str>) -> (Vec<DiscoveredEngine>, Vec<String>) {
    let path_var = std::env::var_os("PATH");
    let mut warnings = Vec::new();

    let explicit_path = match explicit {
        Some(spec) => match resolve_executable(spec, path_var.as_deref()) {
            Some(path) => Some(path),
            None => {
                warnings.push(format!("Stockfish executable not found: {spec}"));
                None
            }
        },
        None => None,
    };

    let env_engine = std::env::var("STOCKFISH_PATH")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .and_then(|spec| resolve_executable(&spec, path_var.as_deref()));

    let managed = managed_engine_dir();
    let candidates = candidate_engine_files(&|key| std::env::var(key).ok(), managed.as_deref());
    let path_engine = resolve_executable("stockfish", path_var.as_deref());

    let engines = collect_engines(explicit_path, env_engine, candidates, path_engine);
    (engines, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cpa-discovery-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, b"fake engine").unwrap();
    }

    #[test]
    fn resolves_relative_names_on_path() {
        let dir = temp_dir("resolve");
        let engine = dir.join("stockfish.exe");
        touch(&engine);
        let path_var = std::env::join_paths([&dir]).unwrap();

        // Use the on-disk case so the test also passes on case-sensitive filesystems.
        let exts = vec![".exe".to_owned(), ".BAT".to_owned()];
        let canonical_engine = fs::canonicalize(&engine).unwrap();
        assert_eq!(
            resolve_executable_with_exts("stockfish", Some(&path_var), &exts),
            Some(canonical_engine.clone())
        );
        assert_eq!(
            resolve_executable_with_exts("stockfish.exe", Some(&path_var), &exts),
            Some(canonical_engine)
        );
        assert_eq!(
            resolve_executable_with_exts(engine.to_str().unwrap(), None, &exts),
            Some(engine)
        );
        assert_eq!(
            resolve_executable_with_exts("missing", Some(&path_var), &exts),
            None
        );
        assert_eq!(
            resolve_executable_with_exts("  ", Some(&path_var), &exts),
            None
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn collects_in_precedence_order_and_dedupes() {
        let dir = temp_dir("collect");
        let explicit = dir.join("explicit.exe");
        let env_engine = dir.join("env.exe");
        let common = dir.join("common.exe");
        let path_engine = dir.join("path.exe");
        let missing = dir.join("missing.exe");
        for path in [&explicit, &env_engine, &common, &path_engine] {
            touch(path);
        }

        let engines = collect_engines(
            Some(explicit.clone()),
            Some(env_engine.clone()),
            vec![
                missing,
                common.clone(),
                explicit.clone(), // duplicate of --engine
            ],
            Some(path_engine.clone()),
        );
        let paths: Vec<&Path> = engines.iter().map(|e| e.path.as_path()).collect();
        assert_eq!(
            paths,
            vec![
                explicit.as_path(),
                env_engine.as_path(),
                common.as_path(),
                path_engine.as_path()
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn windows_candidates_include_local_program_files_and_subfolders() {
        let env = |key: &str| match key {
            "LOCALAPPDATA" => Some(r"C:\Users\test\AppData\Local".to_owned()),
            "ProgramFiles" => Some(r"C:\Program Files".to_owned()),
            _ => None,
        };
        let managed = PathBuf::from(r"C:\managed");
        let candidates = candidate_engine_files(&env, Some(&managed));
        if cfg!(windows) {
            assert!(candidates.contains(&PathBuf::from(
                r"C:\Users\test\AppData\Local\Programs\Stockfish\stockfish.exe"
            )));
            assert!(candidates.contains(&PathBuf::from(
                r"C:\Users\test\AppData\Local\Programs\Stockfish\Stockfish 19\stockfish-windows-x86-64-avx2.exe"
            )));
            assert!(
                candidates.contains(&PathBuf::from(r"C:\Program Files\Stockfish\stockfish.exe"))
            );
        } else {
            assert!(candidates.contains(&PathBuf::from("/usr/bin/stockfish")));
        }
        assert!(candidates.iter().any(|p| p.starts_with(&managed)));
    }

    #[test]
    fn labels_are_human_readable() {
        // Forward slashes parse as separators on Windows too, so these labels
        // are the same on every platform.
        assert_eq!(
            engine_label(Path::new(
                "C:/Programs/Stockfish/Stockfish 18/stockfish-windows-x86-64-avx512.exe"
            )),
            "Stockfish 18 · stockfish-windows-x86-64-avx512"
        );
        assert_eq!(engine_label(Path::new("/usr/bin/stockfish")), "Stockfish");
        assert_eq!(
            engine_label(Path::new(
                "/home/me/.local/share/chess-position-analyzer/engine/stockfish"
            )),
            "Stockfish (auto-installed)"
        );
        assert_eq!(
            engine_label(Path::new("C:/tools/Stockfish 19/stockfish.exe")),
            "Stockfish 19 · stockfish"
        );
    }
}
