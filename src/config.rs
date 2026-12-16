//! Persistent user settings (engine, search limits, UCI options, themes and
//! saved analysis notes).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::engine::{DEFAULT_LIMIT_CHOICE, DEFAULT_MULTIPV, MAX_MULTIPV};

pub const APP_DIR_NAME: &str = "ChessPositionAnalyzer";
pub const DEFAULT_THREADS: u32 = 6;
pub const DEFAULT_HASH_MB: u32 = 1024;
pub const DEFAULT_BOARD_THEME: &str = "brown";
pub const DEFAULT_PIECE_THEME: &str = "classic";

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
    /// Number of principal variations shown (1..=5).
    pub multipv: u32,
    /// Folder holding Syzygy tablebases, if any.
    pub syzygy_path: Option<String>,
    /// Values for engine-specific UCI options, keyed by option name.
    pub uci_options: BTreeMap<String, String>,
    /// Board colour theme key.
    pub board_theme: String,
    /// Piece style key.
    pub piece_theme: String,
    /// Analysis notes keyed by the position's canonical FEN.
    pub notes: BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            engine_path: None,
            limit_choice: DEFAULT_LIMIT_CHOICE.to_owned(),
            threads: DEFAULT_THREADS,
            hash_mb: DEFAULT_HASH_MB,
            flipped: false,
            multipv: DEFAULT_MULTIPV,
            syzygy_path: None,
            uci_options: BTreeMap::new(),
            board_theme: DEFAULT_BOARD_THEME.to_owned(),
            piece_theme: DEFAULT_PIECE_THEME.to_owned(),
            notes: BTreeMap::new(),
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

    /// Bring loaded values into valid ranges.
    pub fn normalize(&mut self) {
        self.threads = self.threads.max(1);
        self.hash_mb = self.hash_mb.max(1);
        self.multipv = self.multipv.clamp(1, MAX_MULTIPV);
        if self
            .syzygy_path
            .as_deref()
            .is_some_and(|p| p.trim().is_empty())
        {
            self.syzygy_path = None;
        }
        self.notes.retain(|_, note| !note.trim().is_empty());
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
        let mut options = BTreeMap::new();
        options.insert("Contempt".to_owned(), "10".to_owned());
        let mut notes = BTreeMap::new();
        notes.insert("start".to_owned(), "remember the centre".to_owned());
        let cfg = Config {
            engine_path: Some(r"C:\engines\stockfish.exe".to_owned()),
            limit_choice: "Depth 22".to_owned(),
            threads: 4,
            hash_mb: 512,
            flipped: true,
            multipv: 5,
            syzygy_path: Some(r"C:\syzygy".to_owned()),
            uci_options: options,
            board_theme: "green".to_owned(),
            piece_theme: "slate".to_owned(),
            notes,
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
        assert_eq!(cfg.multipv, DEFAULT_MULTIPV);
        assert_eq!(cfg.syzygy_path, None);
        assert!(cfg.uci_options.is_empty());
        assert_eq!(cfg.board_theme, DEFAULT_BOARD_THEME);
        assert_eq!(cfg.piece_theme, DEFAULT_PIECE_THEME);
        assert!(cfg.notes.is_empty());
        assert!(!cfg.flipped);
    }

    #[test]
    fn normalize_clamps_values_and_drops_empty_notes() {
        let mut cfg = Config {
            threads: 0,
            hash_mb: 0,
            multipv: 99,
            syzygy_path: Some("   ".to_owned()),
            ..Config::default()
        };
        cfg.notes.insert("a".to_owned(), " ".to_owned());
        cfg.notes.insert("b".to_owned(), "idea".to_owned());
        cfg.normalize();
        assert_eq!(cfg.threads, 1);
        assert_eq!(cfg.hash_mb, 1);
        assert_eq!(cfg.multipv, MAX_MULTIPV);
        assert_eq!(cfg.syzygy_path, None);
        assert_eq!(cfg.notes.len(), 1);
        assert_eq!(cfg.notes.get("b").map(String::as_str), Some("idea"));
    }
}
