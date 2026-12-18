//! Optional Lichess opening explorer with an on-disk cache.
//!
//! The explorer is used only as reference opening statistics for study; it is
//! never contacted in real time for a live game. Responses are cached under
//! the app cache directory, keyed by FEN, so repeated navigation works
//! offline once a position has been looked up. Network failures are reported
//! with an explicit offline flag so the UI can show an online/offline state.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::bootstrap::sha256_hex;
use crate::paths;

pub const EXPLORER_ENDPOINT: &str = "https://explorer.lichess.ovh/lichess";
/// Comma-separated ratings buckets queried from Lichess.
pub const EXPLORER_RATINGS: &str = "1600,1800,2000,2200,2500";
/// Comma-separated time controls queried from Lichess.
pub const EXPLORER_SPEEDS: &str = "blitz,rapid,classical";
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

/// A named opening reported by the explorer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExplorerOpening {
    pub eco: String,
    pub name: String,
}

/// One candidate move and its result counts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExplorerMove {
    pub uci: String,
    pub san: String,
    pub white: u32,
    pub draws: u32,
    pub black: u32,
    #[serde(rename = "averageRating")]
    pub average_rating: Option<u32>,
}

impl ExplorerMove {
    pub fn total(&self) -> u32 {
        self.white
            .saturating_add(self.draws)
            .saturating_add(self.black)
    }

    /// Fraction of games won by `white`/`black`/drawn, from 0 to 1.
    pub fn fractions(&self) -> (f32, f32, f32) {
        let total = self.total();
        if total == 0 {
            return (0.0, 0.0, 0.0);
        }
        let total = total as f32;
        (
            self.white as f32 / total,
            self.draws as f32 / total,
            self.black as f32 / total,
        )
    }
}

/// Explorer statistics for the queried position.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExplorerData {
    pub white: u32,
    pub draws: u32,
    pub black: u32,
    pub moves: Vec<ExplorerMove>,
    pub opening: Option<ExplorerOpening>,
}

impl ExplorerData {
    pub fn total(&self) -> u32 {
        self.white
            .saturating_add(self.draws)
            .saturating_add(self.black)
    }

    /// Percentage of games won by White, drawn, and won by Black.
    pub fn shares(&self) -> (f32, f32, f32) {
        let total = self.total();
        if total == 0 {
            return (0.0, 0.0, 0.0);
        }
        let total = total as f32;
        (
            100.0 * self.white as f32 / total,
            100.0 * self.draws as f32 / total,
            100.0 * self.black as f32 / total,
        )
    }

    /// Moves sorted by popularity (most games first).
    pub fn sorted_moves(&self) -> Vec<&ExplorerMove> {
        let mut moves: Vec<&ExplorerMove> = self.moves.iter().collect();
        moves.sort_by(|a, b| b.total().cmp(&a.total()).then_with(|| a.san.cmp(&b.san)));
        moves
    }
}

/// A successful explorer result, marked when it came straight from the cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplorerResult {
    pub data: ExplorerData,
    pub from_cache: bool,
    pub fetched_at: Option<u64>,
}

/// Explorer failure with whether it was caused by being offline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplorerError {
    pub message: String,
    pub offline: bool,
}

impl ExplorerError {
    fn offline(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            offline: true,
        }
    }

    fn other(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            offline: false,
        }
    }
}

/// One background lookup result.
#[derive(Debug, Clone)]
pub struct ExplorerEvent {
    pub fen: String,
    pub result: Result<ExplorerResult, ExplorerError>,
}

fn user_agent() -> String {
    format!("chess-position-analyzer/{}", env!("CARGO_PKG_VERSION"))
}

/// Build the Lichess explorer URL for `fen`.
pub fn explorer_url(fen: &str) -> String {
    format!(
        "{EXPLORER_ENDPOINT}?variant=standard&fen={}&speeds={EXPLORER_SPEEDS}&ratings={EXPLORER_RATINGS}&topGames=0&recentGames=0",
        fen.trim().replace(' ', "%20")
    )
}

/// Parse a Lichess explorer JSON response.
pub fn parse_explorer_response(body: &str) -> Result<ExplorerData, ExplorerError> {
    let value: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| ExplorerError::other(format!("Invalid explorer response: {e}")))?;
    let object = value
        .as_object()
        .ok_or_else(|| ExplorerError::other("Explorer response was not a JSON object."))?;
    if !object.get("moves").is_some_and(|m| m.is_array()) {
        return Err(ExplorerError::other(
            "Explorer response did not contain a move list.",
        ));
    }
    let data: ExplorerData = serde_json::from_value(value)
        .map_err(|e| ExplorerError::other(format!("Invalid explorer response: {e}")))?;
    Ok(data)
}

fn http_error_message(error: ureq::Error) -> ExplorerError {
    match error {
        ureq::Error::Status(code, response) => {
            let detail = response.into_string().unwrap_or_default();
            let detail = detail.trim();
            let mut message = format!("Explorer request failed with HTTP {code}");
            if !detail.is_empty() {
                message.push_str(": ");
                message.push_str(&detail.chars().take(200).collect::<String>());
            }
            ExplorerError::other(message)
        }
        ureq::Error::Transport(transport) => {
            ExplorerError::offline(format!("Offline or explorer unreachable: {transport}"))
        }
    }
}

/// Fetch fresh statistics from the Lichess explorer (no cache involved).
pub fn fetch_explorer_online(fen: &str) -> Result<ExplorerData, ExplorerError> {
    let url = explorer_url(fen);
    let response = ureq::get(&url)
        .timeout(REQUEST_TIMEOUT)
        .set("User-Agent", &user_agent())
        .set("Accept", "application/json")
        .call()
        .map_err(http_error_message)?;
    let body = response
        .into_string()
        .map_err(|e| ExplorerError::other(format!("Could not read explorer response: {e}")))?;
    parse_explorer_response(&body)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedExplorer {
    version: u32,
    fen: String,
    fetched_at: u64,
    data: ExplorerData,
}

/// Deterministic cache file name for a FEN (first 16 hex chars of SHA-256).
pub fn cache_key(fen: &str) -> String {
    let digest = sha256_hex(fen.trim().as_bytes());
    digest.chars().take(16).collect()
}

fn cache_path_in(dir: &Path, fen: &str) -> PathBuf {
    dir.join(format!("explorer-{}.json", cache_key(fen)))
}

/// Cache path for `fen` under the app cache directory.
pub fn cache_path(fen: &str) -> Option<PathBuf> {
    paths::cache_dir().map(|dir| cache_path_in(&dir, fen))
}

fn load_cached_in(dir: &Path, fen: &str) -> Option<ExplorerResult> {
    let text = fs::read_to_string(cache_path_in(dir, fen)).ok()?;
    let cached: CachedExplorer = serde_json::from_str(&text).ok()?;
    if cached.version != 1 || cached.fen != fen.trim() {
        return None;
    }
    Some(ExplorerResult {
        data: cached.data,
        from_cache: true,
        fetched_at: Some(cached.fetched_at),
    })
}

fn save_cached_in(dir: &Path, fen: &str, data: &ExplorerData) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("Could not create cache folder: {e}"))?;
    let cached = CachedExplorer {
        version: 1,
        fen: fen.trim().to_owned(),
        fetched_at: now_secs(),
        data: data.clone(),
    };
    let json = serde_json::to_string(&cached)
        .map_err(|e| format!("Could not serialise explorer cache: {e}"))?;
    fs::write(cache_path_in(dir, fen), json)
        .map_err(|e| format!("Could not write explorer cache: {e}"))
}

/// Load cached explorer data for `fen`, if a valid entry exists.
pub fn load_cached(fen: &str) -> Option<ExplorerResult> {
    paths::cache_dir().and_then(|dir| load_cached_in(&dir, fen))
}

/// Look up `fen`, using the cache unless `force_refresh` is true. Online
/// successes are written to the cache. Synchronous; prefer
/// [`spawn_explorer_lookup`] from the UI thread.
pub fn lookup_explorer(fen: &str, force_refresh: bool) -> Result<ExplorerResult, ExplorerError> {
    let fen = fen.trim();
    let cache_dir = paths::cache_dir();
    if !force_refresh {
        if let Some(dir) = cache_dir.as_deref() {
            if let Some(cached) = load_cached_in(dir, fen) {
                return Ok(cached);
            }
        }
    }
    let data = fetch_explorer_online(fen)?;
    // Cache write failures must not discard a successful network result.
    if let Some(dir) = cache_dir.as_deref() {
        let _ = save_cached_in(dir, fen, &data);
    }
    Ok(ExplorerResult {
        data,
        from_cache: false,
        fetched_at: Some(now_secs()),
    })
}

/// Start an explorer lookup on a background thread.
pub fn spawn_explorer_lookup(fen: String, force_refresh: bool) -> Receiver<ExplorerEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = lookup_explorer(&fen, force_refresh);
        let _ = tx.send(ExplorerEvent { fen, result });
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "white": 1200, "draws": 300, "black": 500,
        "moves": [
            {"uci":"e2e4","san":"e4","white":700,"draws":150,"black":350,"averageRating":2100},
            {"uci":"d2d4","san":"d4","white":500,"draws":150,"black":150,"averageRating":2050}
        ],
        "opening": {"eco": "C20", "name": "King's Pawn Game"},
        "topGames": []
    }"#;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cpa-explorer-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn url_encodes_fen_and_parameters() {
        let url = explorer_url("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
        assert!(url.starts_with("https://explorer.lichess.ovh/lichess?variant=standard&fen="));
        assert!(url.contains("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR%20w%20KQkq%20-%200%201"));
        assert!(url.contains("speeds=blitz,rapid,classical"));
        assert!(url.contains("ratings=1600,1800,2000,2200,2500"));
        assert!(!url.contains(' '));
    }

    #[test]
    fn parses_counts_moves_and_shares() {
        let data = parse_explorer_response(SAMPLE).unwrap();
        assert_eq!(data.total(), 2000);
        assert_eq!(data.moves.len(), 2);
        assert_eq!(data.moves[0].total(), 1200);
        assert_eq!(data.moves[0].average_rating, Some(2100));
        assert_eq!(data.opening.as_ref().unwrap().eco, "C20");
        let (white, draws, black) = data.shares();
        assert!((white - 60.0).abs() < 1e-3);
        assert!((draws - 15.0).abs() < 1e-3);
        assert!((black - 25.0).abs() < 1e-3);
        let (w, d, b) = data.moves[1].fractions();
        assert!((w - 500.0 / 800.0).abs() < 1e-5);
        assert!((d - 150.0 / 800.0).abs() < 1e-5);
        assert!((b - 150.0 / 800.0).abs() < 1e-5);
        // Sorted by popularity: e4 before d4.
        let sorted = data.sorted_moves();
        assert_eq!(sorted[0].san, "e4");
        assert_eq!(sorted[1].san, "d4");
    }

    #[test]
    fn rejects_malformed_or_unexpected_responses() {
        let error = parse_explorer_response("not json").unwrap_err();
        assert!(!error.offline);
        let error = parse_explorer_response("{\"error\":\"bad fen\"}").unwrap_err();
        assert!(!error.offline);
        assert!(error.message.contains("move list"));
        let error = parse_explorer_response("[1,2,3]").unwrap_err();
        assert!(error.message.contains("JSON object"));
        // Missing optional fields still parse when moves exist.
        let data = parse_explorer_response("{\"moves\":[]}").unwrap();
        assert_eq!(data.total(), 0);
        assert_eq!(data.shares(), (0.0, 0.0, 0.0));
    }

    #[test]
    fn cache_round_trips_and_rejects_wrong_fen() {
        let dir = temp_dir("roundtrip");
        let fen = "8/8/8/8/8/8/8/K6k w - - 0 1";
        let data = parse_explorer_response(SAMPLE).unwrap();
        assert!(load_cached_in(&dir, fen).is_none());
        save_cached_in(&dir, fen, &data).unwrap();
        let loaded = load_cached_in(&dir, fen).unwrap();
        assert_eq!(loaded.data, data);
        assert!(loaded.from_cache);
        assert!(loaded.fetched_at.is_some());
        assert_ne!(cache_key(fen), cache_key("another fen"));
        assert_eq!(cache_key(fen).len(), 16);
        // A file under a different key is not accepted for another FEN.
        assert!(load_cached_in(&dir, "different fen").is_none());
        assert!(cache_path_in(&dir, fen).is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
