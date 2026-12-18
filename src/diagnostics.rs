//! Rotating file log and diagnostics export.
//!
//! The app writes a compact log next to its config (see [`crate::paths`]).
//! When the log grows past [`MAX_LOG_BYTES`] it is rotated to `app.log.1`, so
//! disk use stays bounded. The diagnostics bundle combines system details,
//! current engine/analysis state and the log tail into one shareable text file.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::paths;

/// Rotate `app.log` once it reaches this size.
pub const MAX_LOG_BYTES: u64 = 512 * 1024;
/// Maximum log bytes copied into a diagnostics bundle.
pub const DIAGNOSTIC_LOG_BYTES: usize = 64 * 1024;

/// Minimal append-only logger with size-based rotation.
pub struct Logger {
    dir: PathBuf,
    max_bytes: u64,
}

impl Logger {
    pub fn new(dir: PathBuf, max_bytes: u64) -> Self {
        Self { dir, max_bytes }
    }

    pub fn log_path(&self) -> PathBuf {
        self.dir.join("app.log")
    }

    pub fn rotated_path(&self) -> PathBuf {
        self.dir.join("app.log.1")
    }

    /// Append `line` (timestamp is added), rotating first when needed.
    pub fn write_line(&self, line: &str) -> std::io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let path = self.log_path();
        if let Ok(meta) = fs::metadata(&path) {
            if meta.len() >= self.max_bytes {
                let rotated = self.rotated_path();
                let _ = fs::remove_file(&rotated);
                let _ = fs::rename(&path, &rotated);
            }
        }
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        writeln!(file, "[{}] {}", timestamp_utc(SystemTime::now()), line)
    }

    /// Read at most `max_bytes` from the end of the active log.
    pub fn read_tail(&self, max_bytes: usize) -> String {
        let path = self.log_path();
        let Ok(bytes) = fs::read(&path) else {
            return String::new();
        };
        let start = bytes.len().saturating_sub(max_bytes);
        String::from_utf8_lossy(&bytes[start..]).into_owned()
    }
}

static LOGGER: OnceLock<Mutex<Logger>> = OnceLock::new();

fn logger() -> Option<&'static Mutex<Logger>> {
    let dir = paths::logs_dir()?;
    Some(LOGGER.get_or_init(|| Mutex::new(Logger::new(dir, MAX_LOG_BYTES))))
}

/// Write one line to the app log. Never panics; logging failures are ignored.
pub fn log(level: &str, message: &str) {
    if let Some(lock) = logger() {
        if let Ok(logger) = lock.lock() {
            let single_line = message.replace(['\r', '\n'], " ");
            let _ = logger.write_line(&format!("{level:<5} {single_line}"));
        }
    }
}

pub fn info(message: &str) {
    log("INFO", message);
}

pub fn warn(message: &str) {
    log("WARN", message);
}

pub fn error(message: &str) {
    log("ERROR", message);
}

/// Path of the active log file, if a data directory is available.
pub fn log_file_path() -> Option<PathBuf> {
    paths::logs_dir().map(|dir| dir.join("app.log"))
}

/// Tail of the active log (for diagnostics).
pub fn log_tail(max_bytes: usize) -> String {
    let Some(path) = log_file_path() else {
        return String::new();
    };
    let logger = Logger::new(
        path.parent().map(Path::to_path_buf).unwrap_or_default(),
        MAX_LOG_BYTES,
    );
    let tail = logger.read_tail(max_bytes);
    if tail.is_empty() {
        let rotated = logger.rotated_path();
        if let Ok(bytes) = fs::read(rotated) {
            let start = bytes.len().saturating_sub(max_bytes);
            return String::from_utf8_lossy(&bytes[start..]).into_owned();
        }
    }
    tail
}

/// `YYYY-MM-DD HH:MM:SS UTC` for `time`.
pub fn timestamp_utc(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Convert days since 1970-01-01 to a proleptic Gregorian date.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// System and application summary lines plus `extra` state and the log tail.
pub fn build_report(extra: &str) -> String {
    let mut out = String::new();
    out.push_str("Chess Position Analyzer diagnostics\n");
    out.push_str("===================================\n");
    out.push_str(&format!("Version: {}\n", env!("CARGO_PKG_VERSION")));
    out.push_str(&format!(
        "OS: {} {}\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    out.push_str(&format!("Portable mode: {}\n", paths::is_portable()));
    out.push_str(&format!(
        "Config path: {}\n",
        paths::config_path()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "unavailable".to_owned())
    ));
    out.push_str(&format!(
        "Log path: {}\n",
        log_file_path()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "unavailable".to_owned())
    ));
    out.push_str(&format!(
        "Generated: {}\n",
        timestamp_utc(SystemTime::now())
    ));
    out.push('\n');
    if !extra.trim().is_empty() {
        out.push_str("Application state\n-----------------\n");
        out.push_str(extra.trim_end());
        out.push('\n');
    }
    out.push_str("\nRecent log\n----------\n");
    let tail = log_tail(DIAGNOSTIC_LOG_BYTES);
    if tail.trim().is_empty() {
        out.push_str("(no log entries yet)\n");
    } else {
        out.push_str(tail.trim_end());
        out.push('\n');
    }
    out
}

/// Write a diagnostics bundle to `path` (parent folders are created).
pub fn write_report(path: &Path, extra: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("Could not create folder: {e}"))?;
        }
    }
    let body = build_report(extra);
    fs::write(path, body).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    info(&format!("Diagnostics exported to {}", path.display()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cpa-diagnostics-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn timestamps_convert_known_instants() {
        assert_eq!(timestamp_utc(UNIX_EPOCH), "1970-01-01 00:00:00 UTC");
        assert_eq!(
            timestamp_utc(UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)),
            "2023-11-14 22:13:20 UTC"
        );
        // Leap day.
        assert_eq!(
            timestamp_utc(UNIX_EPOCH + std::time::Duration::from_secs(1_709_164_800)),
            "2024-02-29 00:00:00 UTC"
        );
    }

    #[test]
    fn logger_rotates_when_the_limit_is_reached() {
        let dir = temp_dir("rotate");
        let logger = Logger::new(dir.clone(), 400);
        for i in 0..10 {
            logger
                .write_line(&format!("entry {i} with some padding text"))
                .unwrap();
        }
        assert!(logger.log_path().is_file());
        assert!(logger.rotated_path().is_file());
        let tail = logger.read_tail(10_000);
        assert!(tail.contains("entry 9"));
        let rotated = fs::read_to_string(logger.rotated_path()).unwrap();
        assert!(rotated.contains("entry 0"));
        assert!(!rotated.contains("entry 9"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn report_includes_system_state_and_log() {
        let extra = "Engine: Stockfish\nStatus: ready\n";
        let report = build_report(extra);
        assert!(report.contains("Chess Position Analyzer diagnostics"));
        assert!(report.contains(env!("CARGO_PKG_VERSION")));
        assert!(report.contains("Engine: Stockfish"));
        assert!(report.contains("Recent log"));
    }

    #[test]
    fn write_report_creates_parent_directories() {
        let dir = temp_dir("write");
        let path = dir.join("nested").join("diagnostics.txt");
        write_report(&path, "state").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("state"));
        let _ = fs::remove_dir_all(&dir);
    }
}
