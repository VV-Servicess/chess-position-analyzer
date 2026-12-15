//! Persistent user settings (selected engine, thinking time, ...).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::engine::DEFAULT_LIMIT_CHOICE;

pub const APP_DIR_NAME: &str = "ChessPositionAnalyzer";
pub const DEFAULT_THREADS: u32 = 6;
pub const DEFAULT_HASH_MB: u32 = 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Path of the engine the user picked last.
    pub engine_path: Option<String>,
    /// One of `LIMIT_CHOICES`, e.g. `"2.0 s"` or `"Depth 22"`.
    pub limit_choice: String,
    pub threads: u32,
    pub hash_mb: u32,
    pub flipped: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            engine_path: None,
            limit_choice: DEFAULT_LIMIT_CHOICE.to_owned(),
            threads: DEFAULT_THREADS,
            hash_mb: DEFAULT_HASH_MB,
            flipped: false,
        }
    }
}

impl Config {
    /// Read the config, falling back to defaults if it is missing or corrupt.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        fs::write(path, json)
    }

    /// User config file: `%APPDATA%\ChessPositionAnalyzer\config.json` on
    /// Windows, `~/.config/ChessPositionAnalyzer/config.json` elsewhere.
    pub fn default_path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join(APP_DIR_NAME).join("config.json"))
    }

    pub fn load_default() -> Self {
        Self::default_path()
            .map(|p| Self::load(&p))
            .unwrap_or_default()
    }

    pub fn save_default(&self) -> io::Result<()> {
        match Self::default_path() {
            Some(path) => self.save(&path),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_config_path(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cpa-config-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("nested").join("config.json")
    }

    #[test]
    fn round_trips_through_json() {
        let path = temp_config_path("roundtrip");
        let cfg = Config {
            engine_path: Some(r"C:\engines\stockfish.exe".to_owned()),
            limit_choice: "Depth 22".to_owned(),
            threads: 4,
            hash_mb: 512,
            flipped: true,
        };
        cfg.save(&path).unwrap();

        let loaded = Config::load(&path);
        assert_eq!(loaded, cfg);
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn missing_or_corrupt_file_falls_back_to_defaults() {
        let path = temp_config_path("corrupt");
        assert_eq!(Config::load(&path), Config::default());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ not json").unwrap();
        assert_eq!(Config::load(&path), Config::default());
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn partial_json_uses_defaults_for_missing_fields() {
        let cfg: Config = serde_json::from_str(r#"{"engine_path":"C:/sf.exe"}"#).unwrap();
        assert_eq!(cfg.engine_path.as_deref(), Some("C:/sf.exe"));
        assert_eq!(cfg.limit_choice, DEFAULT_LIMIT_CHOICE);
        assert_eq!(cfg.threads, DEFAULT_THREADS);
        assert_eq!(cfg.hash_mb, DEFAULT_HASH_MB);
        assert!(!cfg.flipped);
    }
}
