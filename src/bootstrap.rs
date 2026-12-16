//! Automatic installation of Stockfish.
//!
//! The Rust app has no runtime dependencies other than the engine, so the
//! bootstrapper downloads the latest official Stockfish release for the
//! current platform, extracts the right executable and installs it into the
//! app's data folder.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use crate::discovery::{managed_engine_dir, managed_engine_path};

const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/official-stockfish/Stockfish/releases/latest";

/// One downloadable file from a GitHub release, with its published SHA-256
/// digest when GitHub reports one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    pub sha256: Option<String>,
}

/// Extract the hex digest from a GitHub asset `digest` such as
/// `sha256:3c8bf1...`.
pub fn parse_sha256_digest(digest: &str) -> Option<String> {
    let (algorithm, hex) = digest.trim().split_once(':')?;
    if !algorithm.eq_ignore_ascii_case("sha256") {
        return None;
    }
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// SHA-256 of a byte slice as lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_encode(&hasher.finalize())
}

/// SHA-256 of a file as lowercase hex, streamed in chunks.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut file = File::open(path)
        .map_err(|e| format!("Could not open {} for verification: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|e| format!("Could not read {} for verification: {e}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex_encode(&hasher.finalize()))
}

/// Verify that `path` has the expected SHA-256 hex digest.
pub fn verify_sha256_file(path: &Path, expected_hex: &str) -> Result<(), String> {
    let actual = sha256_file(path)?;
    let expected = expected_hex.trim();
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("archive");
        Err(format!(
            "SHA-256 mismatch for {name}: expected {}, got {}. The download was discarded.",
            expected.to_ascii_lowercase(),
            actual
        ))
    }
}

/// Progress messages sent from the installer thread to the UI.
#[derive(Debug, Clone)]
pub enum BootstrapEvent {
    /// Human-readable status while preparing or resolving the download.
    Stage(String),
    /// Bytes downloaded so far and the total size, if known.
    Download { downloaded: u64, total: Option<u64> },
    /// The archive is being unpacked.
    Extracting,
    /// Stockfish is installed and ready to use.
    Done(PathBuf),
    /// Something went wrong; the message is shown in the UI.
    Failed(String),
}

/// Download the latest stockfish release.
fn user_agent() -> String {
    format!("chess-position-analyzer/{}", env!("CARGO_PKG_VERSION"))
}

/// Asset names for the current platform, most preferred first.
pub fn platform_asset_candidates() -> &'static [&'static str] {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        &["stockfish-windows-x86-64-universal.zip"]
    } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        &["stockfish-windows-arm64-universal.zip"]
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        &["stockfish-linux-x86-64-universal.tar.gz"]
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        &["stockfish-linux-arm64-universal.tar.gz"]
    } else if cfg!(target_os = "macos") {
        &["stockfish-macos-universal.tar.gz"]
    } else {
        &[]
    }
}

/// Keywords used to find a matching asset in the GitHub release API if the
/// direct download name is not available.
pub fn platform_keywords() -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        if cfg!(target_arch = "aarch64") {
            &["windows", "arm64"]
        } else {
            &["windows", "x86-64"]
        }
    } else if cfg!(target_os = "linux") {
        if cfg!(target_arch = "aarch64") {
            &["linux", "arm64"]
        } else {
            &["linux", "x86-64"]
        }
    } else if cfg!(target_os = "macos") {
        &["macos"]
    } else {
        &[]
    }
}

/// Choose an asset from a release: exact names first, then all names that
/// contain every keyword (preferring `universal` builds).
pub fn select_asset(asset_names: &[String], exact: &[&str], keywords: &[&str]) -> Option<String> {
    for wanted in exact {
        if let Some(found) = asset_names.iter().find(|name| name.as_str() == *wanted) {
            return Some(found.clone());
        }
    }
    if keywords.is_empty() {
        return None;
    }
    let matches: Vec<&String> = asset_names
        .iter()
        .filter(|name| {
            let lower = name.to_ascii_lowercase();
            keywords
                .iter()
                .all(|kw| lower.contains(&kw.to_ascii_lowercase()))
        })
        .collect();
    matches
        .iter()
        .find(|name| name.to_ascii_lowercase().contains("universal"))
        .or_else(|| matches.first())
        .map(|name| (*name).clone())
}

/// Start the installer on a background thread.
pub fn spawn_install() -> Receiver<BootstrapEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let progress = |event: BootstrapEvent| {
            let _ = tx.send(event);
        };
        let outcome = install_latest_stockfish(&progress);
        match outcome {
            Ok(path) => progress(BootstrapEvent::Done(path)),
            Err(message) => progress(BootstrapEvent::Failed(message)),
        }
    });
    rx
}

fn http_get(url: &str) -> Result<ureq::Response, String> {
    ureq::get(url)
        .set("User-Agent", &user_agent())
        .set("Accept", "*/*")
        .call()
        .map_err(|e| format!("{e}"))
}

fn download_to_file(
    url: &str,
    destination: &Path,
    progress: &dyn Fn(BootstrapEvent),
) -> Result<(), String> {
    let response = http_get(url)?;
    let total = response
        .header("Content-Length")
        .and_then(|value| value.trim().parse::<u64>().ok());

    let mut file = File::create(destination)
        .map_err(|e| format!("Could not create {}: {e}", destination.display()))?;
    let mut reader = response.into_reader();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut downloaded = 0u64;
    let mut last_report = Instant::now() - Duration::from_secs(1);

    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|e| format!("Download interrupted: {e}"))?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|e| format!("Could not write the download: {e}"))?;
        downloaded += read as u64;
        if last_report.elapsed() >= Duration::from_millis(120) {
            progress(BootstrapEvent::Download { downloaded, total });
            last_report = Instant::now();
        }
    }
    file.flush()
        .map_err(|e| format!("Could not finish the download: {e}"))?;
    progress(BootstrapEvent::Download {
        downloaded,
        total: total.or(Some(downloaded)),
    });
    Ok(())
}

/// Parse the assets (name, download URL, optional SHA-256 digest) out of a
/// GitHub release JSON body.
pub fn parse_release_assets(body: &str) -> Result<Vec<ReleaseAsset>, String> {
    let json: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("Unexpected release information: {e}"))?;
    let assets = json
        .get("assets")
        .and_then(|a| a.as_array())
        .ok_or_else(|| "The Stockfish release has no downloadable assets.".to_owned())?;

    let mut out = Vec::with_capacity(assets.len());
    for item in assets {
        if let (Some(name), Some(url)) = (
            item.get("name").and_then(|v| v.as_str()),
            item.get("browser_download_url").and_then(|v| v.as_str()),
        ) {
            let sha256 = item
                .get("digest")
                .and_then(|v| v.as_str())
                .and_then(parse_sha256_digest);
            out.push(ReleaseAsset {
                name: name.to_owned(),
                url: url.to_owned(),
                sha256,
            });
        }
    }
    Ok(out)
}

/// Ask the GitHub release API for the download URL and checksum of a matching
/// asset.
fn resolve_asset_via_api(asset: &str) -> Result<ReleaseAsset, String> {
    let response = http_get(LATEST_RELEASE_API)?;
    let body = response
        .into_string()
        .map_err(|e| format!("Could not read the release information: {e}"))?;
    let assets = parse_release_assets(&body)?;
    let names: Vec<String> = assets.iter().map(|a| a.name.clone()).collect();
    let chosen = select_asset(&names, &[asset], platform_keywords())
        .ok_or_else(|| format!("No Stockfish download matches this platform ({asset})."))?;
    assets
        .into_iter()
        .find(|a| a.name == chosen)
        .ok_or_else(|| "The Stockfish release has no download URL.".to_owned())
}

fn extract_zip(archive_path: &Path, destination: &Path) -> Result<(), String> {
    let file = File::open(archive_path)
        .map_err(|e| format!("Could not open {}: {e}", archive_path.display()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Invalid zip archive: {e}"))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| format!("Could not read zip entry: {e}"))?;
        let Some(relative) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = destination.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("Could not create {}: {e}", out_path.display()))?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
        }
        let mut out_file = File::create(&out_path)
            .map_err(|e| format!("Could not create {}: {e}", out_path.display()))?;
        std::io::copy(&mut entry, &mut out_file)
            .map_err(|e| format!("Could not extract {}: {e}", out_path.display()))?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&out_path, fs::Permissions::from_mode(mode));
        }
    }
    Ok(())
}

fn extract_tar_gz(archive_path: &Path, destination: &Path) -> Result<(), String> {
    let file = File::open(archive_path)
        .map_err(|e| format!("Could not open {}: {e}", archive_path.display()))?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    archive
        .unpack(destination)
        .map_err(|e| format!("Could not extract tar archive: {e}"))
}

fn extract_archive(archive_path: &Path, destination: &Path) -> Result<(), String> {
    let name = archive_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.ends_with(".zip") {
        extract_zip(archive_path, destination)
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        extract_tar_gz(archive_path, destination)
    } else {
        Err(format!("Unsupported archive type: {name}"))
    }
}

fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

/// Pick the most portable Stockfish executable inside an extracted archive.
pub fn find_engine_binary(dir: &Path, windows: bool) -> Option<PathBuf> {
    let mut files = Vec::new();
    walk_files(dir, &mut files);

    let mut best: Option<(u8, usize, PathBuf)> = None;
    for path in files {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        let rank = if windows {
            if !lower.ends_with(".exe") {
                continue;
            }
            if lower.contains("universal") {
                0
            } else if lower == "stockfish.exe" {
                1
            } else if lower.starts_with("stockfish") {
                2
            } else {
                continue;
            }
        } else if lower == "stockfish" {
            0
        } else if lower.starts_with("stockfish") && !lower.contains('.') {
            2
        } else {
            continue;
        };

        let depth = path.components().count();
        let better = match &best {
            None => true,
            Some((best_rank, best_depth, _)) => (rank, depth) < (*best_rank, *best_depth),
        };
        if better {
            best = Some((rank, depth, path));
        }
    }
    best.map(|(_, _, path)| path)
}

/// Download, extract and install the latest Stockfish for this platform.
/// Returns the installed engine path.
pub fn install_latest_stockfish(progress: &dyn Fn(BootstrapEvent)) -> Result<PathBuf, String> {
    let Some(&asset) = platform_asset_candidates().first() else {
        return Err(format!(
            "Automatic Stockfish installation is not available for {} {}. \
             Download Stockfish manually and choose it with Browse…",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
    };
    let managed_dir = managed_engine_dir()
        .ok_or_else(|| "Could not find a data folder for the engine.".to_owned())?;
    fs::create_dir_all(&managed_dir)
        .map_err(|e| format!("Could not create {}: {e}", managed_dir.display()))?;

    let suffix = if asset.ends_with(".zip") {
        "zip"
    } else {
        "tar.gz"
    };
    let archive_path = managed_dir.join(format!("download-{}.{suffix}", std::process::id()));
    let extract_dir = managed_dir.join(format!("extract-{}", std::process::id()));
    let _ = fs::remove_dir_all(&extract_dir);
    let _ = fs::remove_file(&archive_path);

    progress(BootstrapEvent::Stage(format!(
        "Looking up the latest Stockfish release for {asset}…"
    )));
    let resolved = resolve_asset_via_api(asset)
        .map_err(|e| format!("Could not look up the Stockfish release: {e}"))?;
    let Some(expected_sha) = resolved.sha256.clone() else {
        return Err(format!(
            "The Stockfish release did not publish a SHA-256 digest for {asset}; \
             refusing to install an unverified engine."
        ));
    };

    progress(BootstrapEvent::Stage(format!("Downloading {asset}…")));
    if let Err(error) = download_to_file(&resolved.url, &archive_path, progress) {
        let _ = fs::remove_file(&archive_path);
        return Err(format!("Could not download Stockfish: {error}"));
    }

    let result = (|| -> Result<PathBuf, String> {
        progress(BootstrapEvent::Stage(format!(
            "Verifying SHA-256 checksum of {asset}…"
        )));
        verify_sha256_file(&archive_path, &expected_sha)?;

        progress(BootstrapEvent::Extracting);
        fs::create_dir_all(&extract_dir)
            .map_err(|e| format!("Could not create {}: {e}", extract_dir.display()))?;
        extract_archive(&archive_path, &extract_dir)?;
        let binary = find_engine_binary(&extract_dir, cfg!(windows)).ok_or_else(|| {
            "The Stockfish archive did not contain a Stockfish executable.".to_owned()
        })?;
        let destination = managed_engine_path()
            .ok_or_else(|| "Could not decide where to install the engine.".to_owned())?;
        let temp_destination = managed_dir.join(if cfg!(windows) {
            "stockfish-installing.tmp.exe"
        } else {
            "stockfish-installing.tmp"
        });
        fs::copy(&binary, &temp_destination).map_err(|e| {
            format!(
                "Could not copy the engine to {}: {e}",
                temp_destination.display()
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temp_destination, fs::Permissions::from_mode(0o755))
                .map_err(|e| format!("Could not make the engine executable: {e}"))?;
        }
        if destination.exists() {
            fs::remove_file(&destination).map_err(|e| {
                format!(
                    "Could not replace the old engine at {}: {e}",
                    destination.display()
                )
            })?;
        }
        fs::rename(&temp_destination, &destination).map_err(|e| {
            format!(
                "Could not install the engine at {}: {e}",
                destination.display()
            )
        })?;
        Ok(destination)
    })();

    let _ = fs::remove_file(&archive_path);
    let _ = fs::remove_dir_all(&extract_dir);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cpa-bootstrap-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn asset_selection_prefers_exact_then_universal() {
        let assets = names(&[
            "stockfish-windows-x86-64-avx2.zip",
            "stockfish-windows-x86-64-universal.zip",
            "stockfish-linux-x86-64-universal.tar.gz",
            "stockfish-android-arm64-universal.tar.gz",
        ]);
        assert_eq!(
            select_asset(
                &assets,
                &["stockfish-windows-x86-64-universal.zip"],
                &["windows", "x86-64"]
            )
            .as_deref(),
            Some("stockfish-windows-x86-64-universal.zip")
        );
        assert_eq!(
            select_asset(&assets, &["missing.zip"], &["windows", "x86-64"]).as_deref(),
            Some("stockfish-windows-x86-64-universal.zip")
        );
        assert_eq!(
            select_asset(
                &names(&["stockfish-linux-x86-64-avx2.tar", "other.zip"]),
                &[],
                &["linux", "x86-64"]
            )
            .as_deref(),
            Some("stockfish-linux-x86-64-avx2.tar")
        );
        assert_eq!(select_asset(&assets, &["missing.zip"], &["plan9"]), None);
        assert_eq!(select_asset(&assets, &[], &[]), None);
    }

    #[test]
    fn platform_asset_is_known_on_supported_desktops() {
        if cfg!(any(
            target_os = "windows",
            target_os = "linux",
            target_os = "macos"
        )) {
            assert!(!platform_asset_candidates().is_empty());
            assert!(!platform_keywords().is_empty());
        }
    }

    #[test]
    fn extracts_zip_and_finds_universal_engine() {
        let dir = temp_dir("zip");
        let archive_path = dir.join("engine.zip");
        {
            let file = File::create(&archive_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            zip.start_file("stockfish/README.md", options).unwrap();
            zip.write_all(b"readme").unwrap();
            zip.start_file("stockfish/stockfish-windows-x86-64-avx2.exe", options)
                .unwrap();
            zip.write_all(b"avx2").unwrap();
            zip.start_file("stockfish/stockfish-windows-x86-64-universal.exe", options)
                .unwrap();
            zip.write_all(b"universal").unwrap();
            zip.finish().unwrap();
        }
        let extract = dir.join("out");
        fs::create_dir_all(&extract).unwrap();
        extract_archive(&archive_path, &extract).unwrap();
        let binary = find_engine_binary(&extract, true).unwrap();
        assert_eq!(
            binary.file_name().unwrap(),
            "stockfish-windows-x86-64-universal.exe"
        );
        assert_eq!(fs::read(&binary).unwrap(), b"universal");
        assert!(find_engine_binary(&extract, false).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_tar_gz_and_finds_unix_engine() {
        let dir = temp_dir("targz");
        let archive_path = dir.join("engine.tar.gz");
        {
            let data = b"#!/bin/sh\necho stockfish\n";
            let encoder = flate2::write::GzEncoder::new(
                File::create(&archive_path).unwrap(),
                flate2::Compression::fast(),
            );
            let mut builder = tar::Builder::new(encoder);
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, "stockfish/stockfish", &data[..])
                .unwrap();
            builder.into_inner().unwrap().finish().unwrap();
        }
        let extract = dir.join("out");
        fs::create_dir_all(&extract).unwrap();
        extract_archive(&archive_path, &extract).unwrap();
        let binary = find_engine_binary(&extract, false).unwrap();
        assert_eq!(binary.file_name().unwrap(), "stockfish");
        assert_eq!(fs::read(&binary).unwrap(), b"#!/bin/sh\necho stockfish\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignores_unrelated_files_when_finding_binary() {
        let dir = temp_dir("nobin");
        fs::create_dir_all(dir.join("nested")).unwrap();
        fs::write(dir.join("nested/README.txt"), b"hi").unwrap();
        fs::write(dir.join("nested/stockfish.nnue"), b"nnue").unwrap();
        assert!(find_engine_binary(&dir, false).is_none());
        assert!(find_engine_binary(&dir, true).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_sha256_digests() {
        let valid = "sha256:3c8bf1f9ea66a09350a40df4f632288285ac206d99f33ab5842c408fc30b48a7";
        assert_eq!(
            parse_sha256_digest(valid).as_deref(),
            Some("3c8bf1f9ea66a09350a40df4f632288285ac206d99f33ab5842c408fc30b48a7")
        );
        assert_eq!(
            parse_sha256_digest(
                "SHA256:ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
            )
            .as_deref(),
            Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789")
        );
        assert_eq!(parse_sha256_digest("sha256:1234"), None);
        assert_eq!(
            parse_sha256_digest("md5:3c8bf1f9ea66a09350a40df4f632288285"),
            None
        );
        assert_eq!(parse_sha256_digest("not a digest"), None);
    }

    #[test]
    fn sha256_matches_known_test_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn verifies_downloaded_archives_and_rejects_mismatches() {
        let dir = temp_dir("checksum");
        let archive = dir.join("stockfish.zip");
        fs::write(&archive, b"pretend stockfish archive").unwrap();
        let good = sha256_hex(b"pretend stockfish archive");
        assert_eq!(sha256_file(&archive).unwrap(), good);
        verify_sha256_file(&archive, &good).unwrap();
        verify_sha256_file(&archive, &good.to_ascii_uppercase()).unwrap();

        let bad = "0".repeat(64);
        let error = verify_sha256_file(&archive, &bad).unwrap_err();
        assert!(error.contains("mismatch"), "{error}");
        assert!(verify_sha256_file(&dir.join("missing.zip"), &good).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_asset_urls_and_digests_from_release_json() {
        let body = r#"{
            "assets": [
                {
                    "name": "stockfish-windows-x86-64-universal.zip",
                    "browser_download_url": "https://example.invalid/win.zip",
                    "digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                },
                {
                    "name": "stockfish-macos-universal.tar.gz",
                    "browser_download_url": "https://example.invalid/mac.tar.gz",
                    "digest": null
                }
            ]
        }"#;
        let assets = parse_release_assets(body).unwrap();
        assert_eq!(assets.len(), 2);
        let names: Vec<String> = assets.iter().map(|a| a.name.clone()).collect();
        let chosen = select_asset(
            &names,
            &["stockfish-windows-x86-64-universal.zip"],
            &["windows", "x86-64"],
        )
        .unwrap();
        let asset = assets.iter().find(|a| a.name == chosen).unwrap();
        assert_eq!(asset.url, "https://example.invalid/win.zip");
        assert_eq!(asset.sha256, Some("a".repeat(64)));
        assert_eq!(assets[1].sha256, None);
        assert!(parse_release_assets("{}").is_err());
    }
}
