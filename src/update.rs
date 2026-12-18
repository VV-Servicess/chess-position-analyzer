//! Application update checks and verified update downloads.
//!
//! The check reads the latest GitHub release for this project and compares
//! its tag against the running version. When a matching platform asset is
//! offered, the archive is downloaded to the updates folder and must match
//! the SHA-256 digest published by GitHub before it is reported as ready.

use std::cmp::Ordering;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use crate::bootstrap::{parse_release_assets, select_asset, verify_sha256_file, ReleaseAsset};

pub const REPOSITORY: &str = "VV-Servicess/chess-position-analyzer";
pub const UPDATE_RELEASE_API: &str =
    "https://api.github.com/repos/VV-Servicess/chess-position-analyzer/releases/latest";
pub const UPDATE_RELEASES_PAGE: &str =
    "https://github.com/VV-Servicess/chess-position-analyzer/releases/latest";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);

/// Information parsed from the latest GitHub release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateRelease {
    pub tag: String,
    /// Version without a leading `v`.
    pub version: String,
    pub notes: String,
    pub html_url: String,
    pub published_at: Option<String>,
    pub assets: Vec<ReleaseAsset>,
}

/// Result of checking the latest release against the running version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCheck {
    pub current: String,
    pub latest: String,
    pub newer: bool,
    pub release: UpdateRelease,
    /// Platform-matching release asset, when the release has one.
    pub asset: Option<ReleaseAsset>,
}

impl UpdateCheck {
    /// Whether an asset suitable for this platform and with a published
    /// SHA-256 digest is available to download.
    pub fn verifiable_asset(&self) -> Option<&ReleaseAsset> {
        self.asset.as_ref().filter(|asset| asset.sha256.is_some())
    }
}

/// Events from a background update check.
#[derive(Debug, Clone)]
pub enum UpdateCheckEvent {
    Finished(Result<UpdateCheck, String>),
}

/// Events from a background verified update download.
#[derive(Debug, Clone)]
pub enum UpdateDownloadEvent {
    Stage(String),
    Download { downloaded: u64, total: Option<u64> },
    Done(PathBuf),
    Failed(String),
}

fn user_agent() -> String {
    format!("chess-position-analyzer/{}", env!("CARGO_PKG_VERSION"))
}

/// Parse a version such as `v2.2.0` or `2.2.0-beta.1` into numeric parts.
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let trimmed = text.trim();
    let trimmed = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed).trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Compare two version strings; unparseable versions sort below valid ones.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    match (parse_version(a), parse_version(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        (None, None) => a.trim().cmp(b.trim()),
    }
}

/// True when `latest` is strictly newer than `current`.
pub fn is_newer_version(latest: &str, current: &str) -> bool {
    matches!(
        (parse_version(latest), parse_version(current)),
        (Some(l), Some(c)) if l > c
    )
}

/// Fetch the latest release JSON from GitHub.
fn http_get(url: &str, accept: &str) -> Result<ureq::Response, String> {
    ureq::get(url)
        .timeout(REQUEST_TIMEOUT)
        .set("User-Agent", &user_agent())
        .set("Accept", accept)
        .call()
        .map_err(|error| match error {
            ureq::Error::Status(code, response) => {
                let body = response.into_string().unwrap_or_default();
                let body = body.trim();
                if body.is_empty() {
                    format!("GitHub returned HTTP {code}")
                } else {
                    format!(
                        "GitHub returned HTTP {code}: {}",
                        body.chars().take(160).collect::<String>()
                    )
                }
            }
            ureq::Error::Transport(transport) => {
                format!("Could not reach GitHub (are you offline?): {transport}")
            }
        })
}

/// Parse the tag, notes and assets of a GitHub release JSON body.
pub fn parse_latest_release(body: &str) -> Result<UpdateRelease, String> {
    let json: Value =
        serde_json::from_str(body).map_err(|e| format!("Unexpected release information: {e}"))?;
    if !json.is_object() {
        return Err("Unexpected release information: expected a JSON object.".to_owned());
    }
    let tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .ok_or_else(|| "The latest release has no tag name.".to_owned())?
        .to_owned();
    let version = tag
        .strip_prefix('v')
        .or_else(|| tag.strip_prefix('V'))
        .unwrap_or(&tag)
        .to_owned();
    let notes = json
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    let html_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .filter(|url| !url.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://github.com/{REPOSITORY}/releases/tag/{tag}"));
    let published_at = json
        .get("published_at")
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let assets = parse_release_assets(body).unwrap_or_default();
    Ok(UpdateRelease {
        tag,
        version,
        notes,
        html_url,
        published_at,
        assets,
    })
}

/// Platform keywords for this application's release archive names.
pub fn platform_update_keywords() -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        if cfg!(target_arch = "aarch64") {
            &["windows", "arm64"]
        } else {
            &["windows", "x86_64"]
        }
    } else if cfg!(target_os = "linux") {
        if cfg!(target_arch = "aarch64") {
            &["linux", "aarch64"]
        } else {
            &["linux", "x86_64"]
        }
    } else if cfg!(target_os = "macos") {
        &["macos"]
    } else {
        &[]
    }
}

/// Exact archive name produced by this project's release workflow for
/// `version` on the current platform, if any.
pub fn update_asset_candidate(version: &str) -> Option<String> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some(format!(
            "chess-position-analyzer-{version}-windows-x86_64.zip"
        ))
    } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        Some(format!(
            "chess-position-analyzer-{version}-windows-arm64.zip"
        ))
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(format!(
            "chess-position-analyzer-{version}-linux-x86_64.tar.gz"
        ))
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some(format!(
            "chess-position-analyzer-{version}-linux-aarch64.tar.gz"
        ))
    } else if cfg!(target_os = "macos") {
        Some(format!(
            "chess-position-analyzer-{version}-macos-universal.zip"
        ))
    } else {
        None
    }
}

/// Choose the matching asset for the current platform from a release.
pub fn select_update_asset(release: &UpdateRelease) -> Option<ReleaseAsset> {
    let names: Vec<String> = release.assets.iter().map(|a| a.name.clone()).collect();
    let exact: Vec<String> = update_asset_candidate(&release.version)
        .into_iter()
        .collect();
    let exact_refs: Vec<&str> = exact.iter().map(String::as_str).collect();
    let chosen = select_asset(&names, &exact_refs, platform_update_keywords())?;
    release
        .assets
        .iter()
        .find(|asset| asset.name == chosen)
        .cloned()
}

/// Evaluate a fetched release JSON body against `current`.
pub fn evaluate_latest_release(current: &str, body: &str) -> Result<UpdateCheck, String> {
    let release = parse_latest_release(body)?;
    let newer = is_newer_version(&release.version, current);
    let asset = select_update_asset(&release);
    Ok(UpdateCheck {
        current: current.to_owned(),
        latest: release.version.clone(),
        newer,
        release,
        asset,
    })
}

/// Check GitHub for the latest release (blocking).
pub fn check_for_update(current: &str) -> Result<UpdateCheck, String> {
    let response = http_get(UPDATE_RELEASE_API, "application/vnd.github+json")?;
    let body = response
        .into_string()
        .map_err(|e| format!("Could not read release information: {e}"))?;
    evaluate_latest_release(current, &body)
}

/// Start an update check on a background thread.
pub fn spawn_update_check(current: String) -> Receiver<UpdateCheckEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(UpdateCheckEvent::Finished(check_for_update(&current)));
    });
    rx
}

/// Folder where downloaded (not yet run) update archives are stored.
pub fn updates_dir() -> Option<PathBuf> {
    crate::paths::app_dir().map(|dir| dir.join("updates"))
}

fn safe_asset_name(name: &str) -> Option<String> {
    let base = name.trim();
    if base.is_empty()
        || base.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || base == "."
        || base == ".."
    {
        return None;
    }
    Some(base.to_owned())
}

/// Download `asset` into `dest_dir`, verify its SHA-256 and only then move it
/// into place. The asset must carry a published SHA-256 digest.
pub fn download_and_verify_update(
    asset: &ReleaseAsset,
    dest_dir: &Path,
    progress: &dyn Fn(UpdateDownloadEvent),
) -> Result<PathBuf, String> {
    let Some(expected) = asset.sha256.as_deref().filter(|d| !d.trim().is_empty()) else {
        return Err(format!(
            "The release did not publish a SHA-256 digest for {}; refusing to download an unverified update.",
            asset.name
        ));
    };
    let name = safe_asset_name(&asset.name)
        .ok_or_else(|| format!("Refusing unsafe update asset name: {}", asset.name))?;
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Could not create {}: {e}", dest_dir.display()))?;
    let final_path = dest_dir.join(&name);
    let temp_path = dest_dir.join(format!("{name}.download-{}", std::process::id()));
    let _ = fs::remove_file(&temp_path);

    progress(UpdateDownloadEvent::Stage(format!(
        "Downloading update {name}..."
    )));
    let download_result = (|| -> Result<(), String> {
        let response = http_get(&asset.url, "application/octet-stream")?;
        let total = response
            .header("Content-Length")
            .and_then(|v| v.trim().parse::<u64>().ok());
        let mut reader = response.into_reader();
        let mut file = File::create(&temp_path)
            .map_err(|e| format!("Could not create {}: {e}", temp_path.display()))?;
        let mut buffer = vec![0u8; 64 * 1024];
        let mut downloaded = 0u64;
        loop {
            let read = reader
                .read(&mut buffer)
                .map_err(|e| format!("Download interrupted: {e}"))?;
            if read == 0 {
                break;
            }
            file.write_all(&buffer[..read])
                .map_err(|e| format!("Could not write the update archive: {e}"))?;
            downloaded += read as u64;
            progress(UpdateDownloadEvent::Download { downloaded, total });
        }
        file.flush()
            .map_err(|e| format!("Could not finish writing the update archive: {e}"))?;
        Ok(())
    })();

    if let Err(error) = download_result {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }

    progress(UpdateDownloadEvent::Stage(format!(
        "Verifying SHA-256 of {name}..."
    )));
    if let Err(error) = verify_sha256_file(&temp_path, expected) {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }
    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&temp_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&temp_path);
        format!(
            "Could not store the verified update at {}: {e}",
            final_path.display()
        )
    })?;
    Ok(final_path)
}

/// Download and verify an update archive on a background thread.
pub fn spawn_update_download(asset: ReleaseAsset) -> Receiver<UpdateDownloadEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let Some(dir) = updates_dir() else {
            let _ = tx.send(UpdateDownloadEvent::Failed(
                "Could not find a folder for downloaded updates.".to_owned(),
            ));
            return;
        };
        let progress = |event: UpdateDownloadEvent| {
            let _ = tx.send(event);
        };
        match download_and_verify_update(&asset, &dir, &progress) {
            Ok(path) => {
                let _ = tx.send(UpdateDownloadEvent::Done(path));
            }
            Err(message) => {
                let _ = tx.send(UpdateDownloadEvent::Failed(message));
            }
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_json(tag: &str, asset_name: &str, digest: Option<&str>) -> String {
        let digest_field = match digest {
            Some(digest) => format!(",\"digest\":\"{digest}\""),
            None => String::new(),
        };
        format!(
            r#"{{
                "tag_name": "{tag}",
                "html_url": "https://github.com/VV-Servicess/chess-position-analyzer/releases/tag/{tag}",
                "published_at": "2026-12-16T10:00:00Z",
                "body": "What's new\\n- feature",
                "assets": [
                    {{"name": "{asset_name}", "browser_download_url": "https://example.invalid/{asset_name}"{digest_field}}}
                ]
            }}"#
        )
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cpa-update-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn versions_parse_and_compare() {
        assert_eq!(parse_version("v2.2.0"), Some((2, 2, 0)));
        assert_eq!(parse_version("2.2"), Some((2, 2, 0)));
        assert_eq!(parse_version("2"), Some((2, 0, 0)));
        assert_eq!(parse_version(" 2.2.1-rc.1 "), Some((2, 2, 1)));
        assert_eq!(parse_version("2.2.0+build"), Some((2, 2, 0)));
        assert_eq!(parse_version("nightly"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
        assert!(is_newer_version("2.2.0", "2.1.0"));
        assert!(is_newer_version("v2.10.0", "2.9.9"));
        assert!(!is_newer_version("2.1.0", "2.1.0"));
        assert!(!is_newer_version("2.0.9", "2.1.0"));
        assert!(!is_newer_version("not-a-version", "2.1.0"));
        assert_eq!(compare_versions("2.2.0", "2.1.9"), Ordering::Greater);
        assert_eq!(compare_versions("bad", "1.0.0"), Ordering::Less);
    }

    #[test]
    fn parses_release_and_selects_verifiable_asset() {
        let asset_name = update_asset_candidate("2.2.0").unwrap_or_else(|| "app.zip".to_owned());
        let digest = format!("sha256:{}", "a".repeat(64));
        let body = release_json("v2.2.0", &asset_name, Some(&digest));
        let release = parse_latest_release(&body).unwrap();
        assert_eq!(release.tag, "v2.2.0");
        assert_eq!(release.version, "2.2.0");
        assert!(release.notes.contains("feature"));
        assert_eq!(release.assets.len(), 1);
        assert_eq!(
            release.assets[0].sha256.as_deref(),
            Some("a".repeat(64).as_str())
        );
        assert_eq!(
            release.published_at.as_deref(),
            Some("2026-12-16T10:00:00Z")
        );

        let check = evaluate_latest_release("2.1.0", &body).unwrap();
        assert!(check.newer);
        assert_eq!(check.latest, "2.2.0");
        assert!(check.release.html_url.ends_with("/v2.2.0"));
        if update_asset_candidate("2.2.0").is_some() {
            let asset = check.asset.clone().expect("platform asset selected");
            assert_eq!(asset.name, asset_name);
            assert!(check.verifiable_asset().is_some());
        }

        let same = evaluate_latest_release("2.2.0", &body).unwrap();
        assert!(!same.newer);
        let older = evaluate_latest_release("2.3.0", &body).unwrap();
        assert!(!older.newer);
    }

    #[test]
    fn missing_digest_is_never_reported_as_verifiable() {
        let asset_name = update_asset_candidate("2.2.0").unwrap_or_else(|| "app.zip".to_owned());
        let body = release_json("v2.2.0", &asset_name, None);
        let check = evaluate_latest_release("2.1.0", &body).unwrap();
        assert!(check.newer);
        assert!(check
            .asset
            .as_ref()
            .is_none_or(|asset| asset.sha256.is_none()));
        assert!(check.verifiable_asset().is_none());
    }

    #[test]
    fn rejects_bad_release_documents() {
        assert!(parse_latest_release("not json").is_err());
        assert!(parse_latest_release("[]").is_err());
        assert!(parse_latest_release("{\"assets\":[]}").is_err());
        assert!(evaluate_latest_release("2.1.0", "{\"tag_name\":\"v2.2.0\"}").is_ok());
    }

    #[test]
    fn download_refuses_assets_without_a_digest_before_network_access() {
        let dir = temp_dir("nodigest");
        let asset = ReleaseAsset {
            name: "update.zip".to_owned(),
            url: "http://127.0.0.1:9/never-contacted".to_owned(),
            sha256: None,
        };
        let error = download_and_verify_update(&asset, &dir, &|_| {}).unwrap_err();
        assert!(error.contains("SHA-256"), "{error}");
        assert!(!dir.join("update.zip").exists());

        // Unsafe names are rejected even when a digest is present.
        let asset = ReleaseAsset {
            name: "../escape.zip".to_owned(),
            url: "http://127.0.0.1:9/never-contacted".to_owned(),
            sha256: Some("a".repeat(64)),
        };
        let error = download_and_verify_update(&asset, &dir, &|_| {}).unwrap_err();
        assert!(error.contains("unsafe"), "{error}");
        assert!(!dir.parent().unwrap().join("escape.zip").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn digest_verification_detects_tampering() {
        let dir = temp_dir("verify");
        let file = dir.join("update.zip");
        fs::write(&file, b"verified update payload").unwrap();
        let good = crate::bootstrap::sha256_hex(b"verified update payload");
        assert!(verify_sha256_file(&file, &good).is_ok());
        assert!(verify_sha256_file(&file, &"0".repeat(64)).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
