//! Persistent user settings (engine, search limits, UCI options, themes,
//! saved analysis notes, recents, bookmarks, session and UI preferences).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::engine::{ThinkLimit, DEFAULT_LIMIT_CHOICE, DEFAULT_MULTIPV, MAX_MULTIPV};

pub const APP_DIR_NAME: &str = "ChessPositionAnalyzer";
pub const DEFAULT_THREADS: u32 = 6;
pub const DEFAULT_HASH_MB: u32 = 1024;
pub const DEFAULT_BOARD_THEME: &str = "brown";
pub const DEFAULT_PIECE_THEME: &str = "classic";
pub const DEFAULT_GRAPH_DEPTH: u32 = 12;
pub const MIN_GRAPH_DEPTH: u32 = 2;
pub const MAX_GRAPH_DEPTH: u32 = 30;
pub const DEFAULT_UI_SCALE_PERCENT: u32 = 100;
pub const MIN_UI_SCALE_PERCENT: u32 = 70;
pub const MAX_UI_SCALE_PERCENT: u32 = 160;
pub const MAX_RECENT_PGNS: usize = 10;

/// One recently opened PGN file with a display label.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecentPgn {
    pub path: String,
    /// Label such as the event or player names from the file's first game.
    pub label: String,
}

/// A saved/bookmarked position with a user label.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bookmark {
    pub fen: String,
    pub label: String,
}

/// Enough state to rebuild the last inspected game line on the next launch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedSession {
    /// FEN of the starting position of the line.
    pub start_fen: String,
    /// UCI moves of the mainline in order.
    pub moves: Vec<String>,
    /// Ply the user was looking at.
    pub ply: usize,
}

/// Configurable single-key shortcuts. Values are key names such as `F`,
/// `Backspace`, `Home`, `Ctrl+Z`; several keys may be separated by commas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcuts {
    pub flip: String,
    pub undo: String,
    pub redo: String,
    pub start: String,
    pub end: String,
    pub next_variation: String,
    pub prev_variation: String,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            flip: "F".to_owned(),
            undo: "Backspace, Left".to_owned(),
            redo: "Right".to_owned(),
            start: "Home".to_owned(),
            end: "End".to_owned(),
            next_variation: "Down".to_owned(),
            prev_variation: "Up".to_owned(),
        }
    }
}

impl Shortcuts {
    /// Replace blank bindings with the defaults.
    pub fn normalize(&mut self) {
        let defaults = Self::default();
        for (value, default) in [
            (&mut self.flip, defaults.flip),
            (&mut self.undo, defaults.undo),
            (&mut self.redo, defaults.redo),
            (&mut self.start, defaults.start),
            (&mut self.end, defaults.end),
            (&mut self.next_variation, defaults.next_variation),
            (&mut self.prev_variation, defaults.prev_variation),
        ] {
            if value.trim().is_empty() {
                *value = default;
            } else {
                *value = value.trim().to_owned();
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Path of the engine the user picked last.
    pub engine_path: Option<String>,
    /// One of `LIMIT_CHOICES`, a custom `"X s"` / `"Depth N"`, or `"Infinite"`.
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
    /// Depth used when evaluating the whole game for the graph.
    pub graph_depth: u32,
    /// Recently opened PGN files, most recent first.
    pub recent_pgns: Vec<RecentPgn>,
    /// Saved/bookmarked positions with labels.
    pub bookmarks: Vec<Bookmark>,
    /// Last inspected line, used for resume support.
    pub last_session: Option<SavedSession>,
    /// Resume the last session automatically when no position/PGN is given.
    pub resume_last_session: bool,
    /// Query the Lichess opening explorer for the shown position.
    pub explorer_enabled: bool,
    /// UI scale as a percentage (70..=160).
    pub ui_scale_percent: u32,
    /// High-contrast colour scheme.
    pub high_contrast: bool,
    /// Draw file/rank coordinates around the board.
    pub show_coordinates: bool,
    /// Configurable keyboard shortcuts.
    pub shortcuts: Shortcuts,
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
            graph_depth: DEFAULT_GRAPH_DEPTH,
            recent_pgns: Vec::new(),
            bookmarks: Vec::new(),
            last_session: None,
            resume_last_session: true,
            explorer_enabled: true,
            ui_scale_percent: DEFAULT_UI_SCALE_PERCENT,
            high_contrast: false,
            show_coordinates: true,
            shortcuts: Shortcuts::default(),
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

    /// User config file. Normal mode: `%APPDATA%\ChessPositionAnalyzer\config.json`
    /// on Windows, `~/.config/ChessPositionAnalyzer/config.json` elsewhere.
    /// Portable mode keeps it next to the executable (see [`crate::paths`]).
    pub fn default_path() -> Option<PathBuf> {
        crate::paths::config_path()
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

    /// Export this configuration as JSON to `path`.
    pub fn export_to(&self, path: &Path) -> Result<(), String> {
        self.save(path).map_err(|e| format!("{e}"))
    }

    /// Import configuration JSON from `path`, validating and normalising it.
    pub fn import_from(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("Not a valid config file: {e}"))?;
        if !value.is_object() {
            return Err("Not a valid config file: expected a JSON object.".to_owned());
        }
        let mut config: Config =
            serde_json::from_value(value).map_err(|e| format!("Not a valid config file: {e}"))?;
        config.normalize();
        Ok(config)
    }

    /// Bring loaded values into valid ranges.
    pub fn normalize(&mut self) {
        self.threads = self.threads.max(1);
        self.hash_mb = self.hash_mb.max(1);
        self.multipv = self.multipv.clamp(1, MAX_MULTIPV);
        if ThinkLimit::from_choice(&self.limit_choice).is_none() {
            self.limit_choice = DEFAULT_LIMIT_CHOICE.to_owned();
        }
        if self
            .syzygy_path
            .as_deref()
            .is_some_and(|p| p.trim().is_empty())
        {
            self.syzygy_path = None;
        }
        self.notes.retain(|_, note| !note.trim().is_empty());
        self.graph_depth = self.graph_depth.clamp(MIN_GRAPH_DEPTH, MAX_GRAPH_DEPTH);
        self.ui_scale_percent = self
            .ui_scale_percent
            .clamp(MIN_UI_SCALE_PERCENT, MAX_UI_SCALE_PERCENT);
        self.shortcuts.normalize();

        let mut seen_paths = Vec::new();
        self.recent_pgns.retain_mut(|recent| {
            recent.path = recent.path.trim().to_owned();
            if recent.path.is_empty() || seen_paths.iter().any(|p| p == &recent.path) {
                return false;
            }
            seen_paths.push(recent.path.clone());
            recent.label = recent.label.trim().to_owned();
            true
        });
        self.recent_pgns.truncate(MAX_RECENT_PGNS);

        let mut seen_fens = Vec::new();
        self.bookmarks.retain_mut(|bookmark| {
            bookmark.fen = bookmark.fen.trim().to_owned();
            if bookmark.fen.is_empty() || seen_fens.iter().any(|f| f == &bookmark.fen) {
                return false;
            }
            seen_fens.push(bookmark.fen.clone());
            bookmark.label = bookmark.label.trim().to_owned();
            if bookmark.label.is_empty() {
                bookmark.label = "Saved position".to_owned();
            }
            true
        });

        if let Some(session) = &mut self.last_session {
            session.start_fen = session.start_fen.trim().to_owned();
            session.moves.retain(|mv| !mv.trim().is_empty());
            if session.start_fen.is_empty() {
                self.last_session = None;
            } else {
                session.ply = session.ply.min(session.moves.len());
            }
        }
    }

    /// Remember a PGN file at the front of the recents list.
    pub fn remember_pgn(&mut self, path: &str, label: &str) {
        let path = path.trim();
        if path.is_empty() {
            return;
        }
        self.recent_pgns.retain(|recent| recent.path != path);
        self.recent_pgns.insert(
            0,
            RecentPgn {
                path: path.to_owned(),
                label: label.trim().to_owned(),
            },
        );
        self.recent_pgns.truncate(MAX_RECENT_PGNS);
    }

    /// Add or update a bookmark for `fen`.
    pub fn add_bookmark(&mut self, fen: &str, label: &str) {
        let fen = fen.trim();
        if fen.is_empty() {
            return;
        }
        let label = if label.trim().is_empty() {
            "Saved position".to_owned()
        } else {
            label.trim().to_owned()
        };
        if let Some(existing) = self.bookmarks.iter_mut().find(|b| b.fen == fen) {
            existing.label = label;
        } else {
            self.bookmarks.push(Bookmark {
                fen: fen.to_owned(),
                label,
            });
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
            graph_depth: 16,
            recent_pgns: vec![RecentPgn {
                path: "C:\\games\\study.pgn".to_owned(),
                label: "Study".to_owned(),
            }],
            bookmarks: vec![Bookmark {
                fen: "8/8/8/8/8/8/8/K6k w - - 0 1".to_owned(),
                label: "Endgame".to_owned(),
            }],
            last_session: Some(SavedSession {
                start_fen: "start".to_owned(),
                moves: vec!["e2e4".to_owned()],
                ply: 1,
            }),
            resume_last_session: false,
            explorer_enabled: false,
            ui_scale_percent: 125,
            high_contrast: true,
            show_coordinates: false,
            shortcuts: Shortcuts {
                flip: "G".to_owned(),
                ..Shortcuts::default()
            },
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
        assert_eq!(cfg.graph_depth, DEFAULT_GRAPH_DEPTH);
        assert!(cfg.recent_pgns.is_empty());
        assert!(cfg.bookmarks.is_empty());
        assert_eq!(cfg.last_session, None);
        assert!(cfg.resume_last_session);
        assert!(cfg.explorer_enabled);
        assert_eq!(cfg.ui_scale_percent, DEFAULT_UI_SCALE_PERCENT);
        assert!(!cfg.high_contrast);
        assert!(cfg.show_coordinates);
        assert_eq!(cfg.shortcuts, Shortcuts::default());
    }

    #[test]
    fn normalize_clamps_values_and_drops_empty_notes() {
        let mut cfg = Config {
            threads: 0,
            hash_mb: 0,
            multipv: 99,
            syzygy_path: Some("   ".to_owned()),
            graph_depth: 999,
            ui_scale_percent: 5,
            limit_choice: "bogus".to_owned(),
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
        assert_eq!(cfg.graph_depth, MAX_GRAPH_DEPTH);
        assert_eq!(cfg.ui_scale_percent, MIN_UI_SCALE_PERCENT);
        assert_eq!(cfg.limit_choice, DEFAULT_LIMIT_CHOICE);
    }

    #[test]
    fn recents_bookmarks_and_sessions_are_managed() {
        let mut cfg = Config::default();
        for i in 0..15 {
            cfg.remember_pgn(&format!("file{i}.pgn"), &format!("Game {i}"));
        }
        assert_eq!(cfg.recent_pgns.len(), MAX_RECENT_PGNS);
        assert_eq!(cfg.recent_pgns[0].path, "file14.pgn");
        cfg.remember_pgn("file5.pgn", "Renamed");
        assert_eq!(cfg.recent_pgns.len(), MAX_RECENT_PGNS);
        assert_eq!(cfg.recent_pgns[0].label, "Renamed");
        cfg.normalize();
        assert_eq!(cfg.recent_pgns.len(), MAX_RECENT_PGNS);

        cfg.add_bookmark("fen-a", "Start");
        cfg.add_bookmark("fen-a", "Renamed");
        cfg.add_bookmark("fen-b", "  ");
        assert_eq!(cfg.bookmarks.len(), 2);
        assert_eq!(cfg.bookmarks[0].label, "Renamed");
        assert_eq!(cfg.bookmarks[1].label, "Saved position");
    }

    #[test]
    fn imports_and_exports_config_files() {
        let path = temp_config_path("exchange");
        let mut cfg = Config {
            threads: 3,
            ..Default::default()
        };
        cfg.remember_pgn("recent.pgn", "Recent");
        cfg.export_to(&path).unwrap();
        let loaded = Config::import_from(&path).unwrap();
        assert_eq!(loaded.threads, 3);
        assert_eq!(loaded.recent_pgns[0].path, "recent.pgn");
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());

        let bad = temp_config_path("bad");
        fs::create_dir_all(bad.parent().unwrap()).unwrap();
        fs::write(&bad, "{ not json").unwrap();
        assert!(Config::import_from(&bad).is_err());
        fs::write(&bad, "[]").unwrap();
        assert!(Config::import_from(&bad).is_err());
        assert!(Config::import_from(&bad.with_file_name("missing.json")).is_err());
        let _ = fs::remove_dir_all(bad.parent().unwrap().parent().unwrap());
    }
}
