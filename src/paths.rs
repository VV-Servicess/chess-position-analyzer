//! Location of user data (config, caches, logs), with optional portable mode.
//!
//! Normal mode stores everything under the platform config directory. Portable
//! mode keeps the same `ChessPositionAnalyzer` folder next to the executable so
//! the app can run from a USB stick without touching the user profile. Portable
//! mode is enabled with `--portable`, `CPA_PORTABLE=1`, or a `portable.flag`
//! file placed beside the executable.

use std::path::PathBuf;
use std::sync::OnceLock;

use crate::config::APP_DIR_NAME;

static PORTABLE: OnceLock<bool> = OnceLock::new();

fn env_portable() -> bool {
    std::env::var("CPA_PORTABLE").is_ok_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(PathBuf::from))
}

fn marker_exists() -> bool {
    exe_dir().is_some_and(|dir| {
        dir.join("portable.flag").is_file() || dir.join("portable.txt").is_file()
    })
}

/// Enable or disable portable mode. Must be called early at startup; the first
/// call wins so the chosen location stays stable for the whole run.
pub fn init_portable(flag: bool) {
    let _ = PORTABLE.set(flag || env_portable() || marker_exists());
}

/// Whether portable mode is active (also honours the environment/marker even
/// if [`init_portable`] was never called, e.g. in library tests).
pub fn is_portable() -> bool {
    *PORTABLE.get_or_init(|| env_portable() || marker_exists())
}

/// Base directory for app data.
pub fn app_dir() -> Option<PathBuf> {
    if is_portable() {
        exe_dir().map(|dir| dir.join(APP_DIR_NAME))
    } else {
        dirs::config_dir().map(|dir| dir.join(APP_DIR_NAME))
    }
}

pub fn config_path() -> Option<PathBuf> {
    app_dir().map(|dir| dir.join("config.json"))
}

pub fn cache_dir() -> Option<PathBuf> {
    app_dir().map(|dir| dir.join("cache"))
}

pub fn logs_dir() -> Option<PathBuf> {
    app_dir().map(|dir| dir.join("logs"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_dir_ends_with_the_app_folder() {
        if let Some(dir) = app_dir() {
            assert_eq!(dir.file_name().and_then(|n| n.to_str()), Some(APP_DIR_NAME));
        }
        if let Some(path) = config_path() {
            assert_eq!(
                path.file_name().and_then(|n| n.to_str()),
                Some("config.json")
            );
            assert!(path.starts_with(app_dir().unwrap()));
        }
        if let Some(cache) = cache_dir() {
            assert_eq!(cache.file_name().and_then(|n| n.to_str()), Some("cache"));
        }
        if let Some(logs) = logs_dir() {
            assert_eq!(logs.file_name().and_then(|n| n.to_str()), Some("logs"));
        }
    }
}
