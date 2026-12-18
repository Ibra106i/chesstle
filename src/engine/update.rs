//! Opt-in Stockfish release check, download, verification and rollback (F38).
//!
//! Nothing in this module runs on its own: the user presses Check for updates
//! or Download in Settings > Engine. A check reads the official GitHub release
//! metadata, a download fetches the archive selected for the current platform,
//! verifies its published SHA-256 digest before touching the installed engine,
//! and keeps the previous engine in an `engine/previous` folder for rollback.
//! Until an archive matches its digest and is extracted successfully nothing
//! is installed and the status is shown as NOT VERIFIED.

use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};

#[cfg(test)]
use crate::import::http::HttpResponse;
use crate::import::http::{Transport, UreqTransport};
use crate::jobs::Job;
#[cfg(test)]
use std::io::Cursor;

/// Official Stockfish releases API endpoint.
pub const RELEASE_API_URL: &str =
    "https://api.github.com/repos/official-stockfish/Stockfish/releases/latest";
/// GitHub asks API callers to pin the REST version they understand.
pub const GITHUB_API_VERSION: &str = "2022-11-28";

/// One downloadable asset on a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// The published digest, normally `sha256:<hex>`, when GitHub provides it.
    pub digest: Option<String>,
}

impl ReleaseAsset {
    /// Return the expected SHA-256 hash, rejecting a missing or malformed
    /// digest rather than downloading something that cannot be verified.
    pub fn sha256(&self) -> Result<String, String> {
        let Some(digest) = self.digest.as_deref() else {
            return Err(format!(
                "{} has no published SHA-256 digest; download NOT VERIFIED.",
                self.name
            ));
        };
        let Some(hex) = digest
            .strip_prefix("sha256:")
            .or_else(|| digest.strip_prefix("SHA256:"))
        else {
            return Err(format!(
                "{} publishes an unsupported digest (`{digest}`); download NOT VERIFIED.",
                self.name
            ));
        };
        let hex = hex.trim().to_ascii_lowercase();
        if hex.len() != 64 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!(
                "{} publishes a malformed SHA-256 digest; download NOT VERIFIED.",
                self.name
            ));
        }
        Ok(hex)
    }
}

/// The fields of a release the updater needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub name: String,
    pub html_url: String,
    pub assets: Vec<ReleaseAsset>,
}

impl ReleaseInfo {
    /// The human version number, so `sf_19` reads as `19`.
    pub fn version(&self) -> String {
        let tag = self.tag.trim();
        tag.strip_prefix("sf_")
            .or_else(|| tag.strip_prefix("SF_"))
            .unwrap_or(tag)
            .to_string()
    }

    /// The archive for the platform this binary runs on.
    pub fn asset_for_platform(&self) -> Option<&ReleaseAsset> {
        let wanted = platform_asset_name()?;
        self.assets.iter().find(|a| a.name == wanted)
    }
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

#[derive(Deserialize)]
struct RawAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

/// Parse the GitHub release JSON into the updater's smaller shape.
pub fn parse_release(json: &str) -> Result<ReleaseInfo, String> {
    let raw: RawRelease =
        serde_json::from_str(json).map_err(|e| format!("Could not parse the release list: {e}"))?;
    let tag = raw.tag_name.trim().to_string();
    if tag.is_empty() {
        return Err("The latest release has no tag name.".into());
    }
    Ok(ReleaseInfo {
        tag,
        name: raw.name.unwrap_or_default(),
        html_url: raw.html_url.unwrap_or_default(),
        assets: raw
            .assets
            .into_iter()
            .map(|a| ReleaseAsset {
                name: a.name,
                url: a.browser_download_url,
                size: a.size,
                digest: a.digest,
            })
            .collect(),
    })
}

/// Asset name on the official release page for this platform.
pub fn platform_asset_name() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("stockfish-linux-x86-64-universal.tar.gz"),
        ("linux", "aarch64") => Some("stockfish-linux-arm64-universal.tar.gz"),
        ("linux", "riscv64") => Some("stockfish-linux-riscv64-universal.tar.gz"),
        ("macos", "x86_64" | "aarch64") => Some("stockfish-macos-universal.tar.gz"),
        ("windows", "x86_64") => Some("stockfish-windows-x86-64-universal.zip"),
        ("windows", "aarch64") => Some("stockfish-windows-arm64-universal.zip"),
        _ => None,
    }
}

/// The executable name used inside the app's engine folder.
pub fn executable_name() -> &'static str {
    if cfg!(windows) {
        "stockfish.exe"
    } else {
        "stockfish"
    }
}

fn asset_is_windows(asset_name: &str) -> bool {
    asset_name.to_ascii_lowercase().contains("windows") || asset_name.ends_with(".zip")
}

/// Compare a release tag or version with the running engine's version number.
/// Returns true only when `latest` is strictly newer.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let latest = version_parts(latest);
    let current = version_parts(current);
    if latest.is_empty() || current.is_empty() {
        return false;
    }
    let len = latest.len().max(current.len());
    for i in 0..len {
        let a = latest.get(i).copied().unwrap_or(0);
        let b = current.get(i).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    false
}

fn version_parts(text: &str) -> Vec<u64> {
    text.trim()
        .trim_start_matches("sf_")
        .trim_start_matches("SF_")
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u64>().ok())
        .collect()
}

/// Fetch the latest official release metadata. Never called automatically.
pub fn fetch_latest_release() -> Result<ReleaseInfo, String> {
    let transport = UreqTransport::new();
    let headers = [
        ("Accept", "application/vnd.github+json".to_string()),
        ("X-GitHub-Api-Version", GITHUB_API_VERSION.to_string()),
    ];
    let mut response = transport
        .get(RELEASE_API_URL, &headers)
        .map_err(|e| format!("Could not reach the official release feed: {e}"))?;
    if !response.is_success() {
        return Err(format!(
            "The release feed answered HTTP {} instead of 200.",
            response.status
        ));
    }
    let body = response
        .read_to_string()
        .map_err(|e| format!("Could not read the release feed: {e}"))?;
    parse_release(&body)
}

/// Download progress shared with the Settings screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateProgress {
    pub phase: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
}

impl UpdateProgress {
    pub fn fraction(&self) -> f32 {
        if self.bytes_total > 0 {
            (self.bytes_done as f32 / self.bytes_total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

fn set_progress(progress: &Mutex<UpdateProgress>, f: impl FnOnce(&mut UpdateProgress)) {
    if let Ok(mut guard) = progress.lock() {
        f(&mut guard);
    }
}

/// Record what was installed so the UI, rollback and diagnostics know which
/// release the app is running.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledInfo {
    pub tag: String,
    pub version: String,
    pub asset: String,
    pub sha256: String,
}

const INSTALLED_FILE: &str = "installed.json";
const PREVIOUS_DIR: &str = "previous";

/// Folder where downloaded engine versions are installed.
pub fn engine_dir() -> PathBuf {
    crate::app::data_dir().join("engine")
}

pub fn installed_file(dir: &Path) -> PathBuf {
    dir.join(INSTALLED_FILE)
}

pub fn previous_dir(dir: &Path) -> PathBuf {
    dir.join(PREVIOUS_DIR)
}

pub fn current_binary(dir: &Path) -> PathBuf {
    dir.join(executable_name())
}

pub fn previous_binary(dir: &Path) -> PathBuf {
    previous_dir(dir).join(executable_name())
}

/// The installed engine binary in the app data folder, if present.
pub fn installed_binary_path() -> Option<PathBuf> {
    let path = current_binary(&engine_dir());
    path.is_file().then_some(path)
}

pub fn read_installed(dir: &Path) -> Option<InstalledInfo> {
    let raw = fs::read_to_string(installed_file(dir)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn read_installed_from(path: &Path) -> Option<InstalledInfo> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_installed_to(path: &Path, info: &InstalledInfo) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create engine folder: {e}"))?;
    }
    let bytes = serde_json::to_vec_pretty(info).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("Could not write engine metadata: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("Could not replace engine metadata: {e}"))
}

fn has_previous(dir: &Path) -> bool {
    previous_binary(dir).is_file()
}

fn normalize_digest_compare(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Download one asset and check its SHA-256 before returning.
pub fn download_archive(
    transport: &dyn Transport,
    asset: &ReleaseAsset,
    dest: &Path,
    progress: &Mutex<UpdateProgress>,
) -> Result<(), String> {
    let expected = asset.sha256()?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create download folder: {e}"))?;
    }
    set_progress(progress, |p| {
        p.phase = "Downloading".into();
        p.bytes_done = 0;
        p.bytes_total = asset.size;
    });
    let mut response = transport
        .get(&asset.url, &[])
        .map_err(|e| format!("Download failed: {e}. NOT VERIFIED."))?;
    if !response.is_success() {
        return Err(format!(
            "The engine archive answered HTTP {} instead of 200. NOT VERIFIED.",
            response.status
        ));
    }
    let mut out = File::create(dest).map_err(|e| format!("Could not create archive: {e}"))?;
    let mut buf = [0u8; 64 * 1024];
    let mut written = 0u64;
    loop {
        let n = response
            .body
            .read(&mut buf)
            .map_err(|e| format!("Download was interrupted: {e}. NOT VERIFIED."))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])
            .map_err(|e| format!("Could not write archive: {e}"))?;
        written += n as u64;
        set_progress(progress, |p| {
            p.bytes_done = written;
            if p.bytes_total == 0 {
                p.bytes_total = written;
            }
        });
    }
    out.flush()
        .map_err(|e| format!("Could not finish archive: {e}"))?;
    drop(out);
    if asset.size > 0 && written != asset.size {
        return Err(format!(
            "The download was {written} bytes but the release lists {} bytes. NOT VERIFIED.",
            asset.size
        ));
    }
    set_progress(progress, |p| {
        p.phase = "Verifying".into();
        p.bytes_done = p.bytes_total.max(written);
    });
    let actual = crate::learn::syzygy::sha256_file(dest)?;
    if !normalize_digest_compare(&actual, &expected) {
        let _ = fs::remove_file(dest);
        return Err(format!(
            "The downloaded engine archive failed its SHA-256 check (expected {expected}, got {actual}). NOT VERIFIED."
        ));
    }
    Ok(())
}

fn asset_stem(asset_name: &str) -> &str {
    asset_name
        .strip_suffix(".tar.gz")
        .or_else(|| asset_name.strip_suffix(".tgz"))
        .or_else(|| asset_name.strip_suffix(".zip"))
        .unwrap_or(asset_name)
}

fn is_exact_binary_entry(base: &str, asset_name: &str) -> bool {
    let stem = asset_stem(asset_name);
    base == stem || base == format!("{stem}.exe")
}

fn is_license_entry(base: &str) -> Option<&'static str> {
    if base.eq_ignore_ascii_case("copying.txt") {
        Some("Copying.txt")
    } else if base.eq_ignore_ascii_case("authors") {
        Some("AUTHORS")
    } else {
        None
    }
}

fn is_candidate_binary_entry(base: &str, size: u64) -> bool {
    let lower = base.to_ascii_lowercase();
    base.starts_with("stockfish")
        && size > 64 * 1024
        && (!lower.contains('.') || lower.ends_with(".exe"))
}

fn set_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(path)
            .map_err(|e| format!("Could not read engine permissions: {e}"))?
            .permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path, perms)
            .map_err(|e| format!("Could not make the engine executable: {e}"))?;
    }
    Ok(())
}

/// Write a selected archive entry to disk while reading the stream.
fn copy_entry<R: Read>(reader: &mut R, size: u64, dest: &Path) -> Result<(), String> {
    let mut out = File::create(dest).map_err(|e| format!("Could not stage the engine: {e}"))?;
    let mut limited = reader.take(size);
    let copied = std::io::copy(&mut limited, &mut out)
        .map_err(|e| format!("Could not extract the engine: {e}"))?;
    if copied != size {
        return Err("The engine archive ended before the binary was complete.".into());
    }
    out.flush()
        .map_err(|e| format!("Could not finish the engine file: {e}"))?;
    Ok(())
}

fn skip_bytes<R: Read>(reader: &mut R, mut bytes: u64) -> Result<(), String> {
    let mut buf = [0u8; 32 * 1024];
    while bytes > 0 {
        let want = bytes.min(buf.len() as u64) as usize;
        let n = reader
            .read(&mut buf[..want])
            .map_err(|e| format!("Could not read the engine archive: {e}"))?;
        if n == 0 {
            return Err("The engine archive ended unexpectedly.".into());
        }
        bytes -= n as u64;
    }
    Ok(())
}

fn tar_name(header: &[u8; 512]) -> String {
    let field = |range: std::ops::Range<usize>| -> String {
        let bytes = &header[range];
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[..end]).trim().to_string()
    };
    let name = field(0..100);
    let prefix = field(345..500);
    if prefix.is_empty() {
        name
    } else {
        format!("{prefix}/{name}")
    }
}

fn tar_size(header: &[u8; 512]) -> Result<u64, String> {
    let bytes = &header[124..136];
    if bytes[0] & 0x80 != 0 {
        let mut value = (bytes[0] & 0x7f) as u64;
        for &b in &bytes[1..] {
            value = (value << 8) | b as u64;
        }
        return Ok(value);
    }
    let end = bytes
        .iter()
        .position(|&b| b == 0 || b == b' ')
        .unwrap_or(bytes.len());
    let text = std::str::from_utf8(&bytes[..end])
        .map_err(|_| "The engine archive has an invalid size field.".to_string())?
        .trim();
    if text.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(text, 8)
        .map_err(|_| "The engine archive has an invalid octal size.".to_string())
}

fn extract_tar_gz(archive: &Path, asset_name: &str, stage: &Path) -> Result<PathBuf, String> {
    let file =
        File::open(archive).map_err(|e| format!("Could not open the engine archive: {e}"))?;
    let mut decoder = GzDecoder::new(BufReader::new(file));
    let exact_path = stage.join(if asset_is_windows(asset_name) {
        "stockfish.exe"
    } else {
        "stockfish"
    });
    let candidate = stage.join("candidate.bin");
    let mut found_exact = false;
    let mut header = [0u8; 512];
    loop {
        match decoder.read_exact(&mut header) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(format!("Could not read the engine archive: {e}")),
        }
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let name = tar_name(&header);
        let size = tar_size(&header)?;
        let typeflag = header[156];
        let padded = size.div_ceil(512) * 512;
        let base = name.rsplit('/').next().unwrap_or("");
        if typeflag == b'0' || typeflag == 0 {
            if is_exact_binary_entry(base, asset_name) {
                copy_entry(&mut decoder, size, &exact_path)?;
                skip_bytes(&mut decoder, padded - size)?;
                found_exact = true;
            } else if let Some(license) = is_license_entry(base) {
                copy_entry(&mut decoder, size, &stage.join(license))?;
                skip_bytes(&mut decoder, padded - size)?;
            } else if !found_exact && is_candidate_binary_entry(base, size) && !candidate.exists() {
                copy_entry(&mut decoder, size, &candidate)?;
                skip_bytes(&mut decoder, padded - size)?;
            } else {
                skip_bytes(&mut decoder, padded)?;
            }
        } else {
            skip_bytes(&mut decoder, padded)?;
        }
    }
    if !found_exact {
        if candidate.is_file() {
            fs::rename(&candidate, &exact_path)
                .map_err(|e| format!("Could not stage the engine binary: {e}"))?;
        } else {
            return Err(format!(
                "The archive did not contain the expected Stockfish binary for {asset_name}."
            ));
        }
    }
    let _ = fs::remove_file(candidate);
    if !exact_path.is_file() {
        return Err("The archive did not contain a Stockfish binary.".into());
    }
    set_executable(&exact_path)?;
    Ok(exact_path)
}

fn extract_zip(archive: &Path, asset_name: &str, stage: &Path) -> Result<PathBuf, String> {
    let file =
        File::open(archive).map_err(|e| format!("Could not open the engine archive: {e}"))?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|e| format!("Could not read the ZIP archive: {e}"))?;
    let exact_path = stage.join(if asset_is_windows(asset_name) {
        "stockfish.exe"
    } else {
        "stockfish"
    });
    let candidate = stage.join("candidate.bin");
    let mut found_exact = false;
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| format!("Could not read a ZIP entry: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|e| format!("Could not read a ZIP entry name: {e}"))?
            .replace('\\', "/");
        let base = name.rsplit('/').next().unwrap_or("").to_string();
        let size = entry.size();
        if is_exact_binary_entry(&base, asset_name) {
            let mut out = File::create(&exact_path)
                .map_err(|e| format!("Could not stage the engine: {e}"))?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|e| format!("Could not extract the engine: {e}"))?;
            found_exact = true;
        } else if let Some(license) = is_license_entry(&base) {
            let mut out = File::create(stage.join(license))
                .map_err(|e| format!("Could not stage the licence file: {e}"))?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|e| format!("Could not extract the licence file: {e}"))?;
        } else if !found_exact && is_candidate_binary_entry(&base, size) && !candidate.exists() {
            let mut out =
                File::create(&candidate).map_err(|e| format!("Could not stage the engine: {e}"))?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|e| format!("Could not extract the engine: {e}"))?;
        }
    }
    if !found_exact {
        if candidate.is_file() {
            fs::rename(&candidate, &exact_path)
                .map_err(|e| format!("Could not stage the engine binary: {e}"))?;
        } else {
            return Err(format!(
                "The archive did not contain the expected Stockfish binary for {asset_name}."
            ));
        }
    }
    let _ = fs::remove_file(candidate);
    if !exact_path.is_file() {
        return Err("The archive did not contain a Stockfish binary.".into());
    }
    set_executable(&exact_path)?;
    Ok(exact_path)
}

/// Extract the engine binary and licence files into a staging folder.
pub fn extract_archive(archive: &Path, asset_name: &str, stage: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(stage).map_err(|e| format!("Could not create staging folder: {e}"))?;
    let lower = asset_name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        extract_zip(archive, asset_name, stage)
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        extract_tar_gz(archive, asset_name, stage)
    } else {
        Err(format!("Unsupported engine archive format: {asset_name}"))
    }
}

fn move_if_exists(from: &Path, to: &Path) -> Result<(), String> {
    if from.exists() {
        fs::rename(from, to)
            .map_err(|e| format!("Could not move {} to {}: {e}", from.display(), to.display()))?;
    }
    Ok(())
}

/// Install a staged engine over the current one, moving the current binary
/// and metadata into `previous/` first.
pub fn install_staged(stage: &Path, dir: &Path, info: &InstalledInfo) -> Result<(), String> {
    let staged_binary = stage.join(executable_name());
    if !staged_binary.is_file() {
        return Err("The downloaded engine binary is missing from staging.".into());
    }
    fs::create_dir_all(dir).map_err(|e| format!("Could not create engine folder: {e}"))?;
    let current = current_binary(dir);
    let prev_dir = previous_dir(dir);
    if current.exists() || installed_file(dir).exists() || prev_dir.exists() {
        if prev_dir.exists() {
            fs::remove_dir_all(&prev_dir)
                .map_err(|e| format!("Could not replace the previous engine: {e}"))?;
        }
        fs::create_dir_all(&prev_dir)
            .map_err(|e| format!("Could not create the rollback folder: {e}"))?;
        move_if_exists(&current, &previous_binary(dir))?;
        move_if_exists(&installed_file(dir), &prev_dir.join(INSTALLED_FILE))?;
    }
    fs::rename(&staged_binary, &current)
        .or_else(|_| {
            fs::copy(&staged_binary, &current).map(|_| {
                let _ = fs::remove_file(&staged_binary);
            })
        })
        .map_err(|e| format!("Could not install the new engine: {e}"))?;
    set_executable(&current)?;
    for license in ["Copying.txt", "AUTHORS"] {
        let from = stage.join(license);
        if from.is_file() {
            let to = dir.join(license);
            if to.exists() {
                let _ = fs::remove_file(&to);
            }
            fs::rename(&from, &to)
                .or_else(|_| fs::copy(&from, &to).map(|_| ()))
                .map_err(|e| format!("Could not install {license}: {e}"))?;
            let _ = fs::remove_file(&from);
        }
    }
    write_installed_to(&installed_file(dir), info)
}

/// Swap the installed engine with the previous one. Calling it again rolls
/// forward, so rollback is itself reversible.
pub fn rollback(dir: &Path) -> Result<InstalledInfo, String> {
    let current = current_binary(dir);
    let prev = previous_binary(dir);
    if !prev.is_file() {
        return Err("No previous engine version is kept for rollback.".into());
    }
    let tmp = dir.join(format!(".rollback-{}.bin", std::process::id()));
    if current.is_file() {
        if tmp.exists() {
            let _ = fs::remove_file(&tmp);
        }
        fs::rename(&current, &tmp)
            .map_err(|e| format!("Could not set aside the current engine: {e}"))?;
    }
    if let Err(e) = fs::rename(&prev, &current) {
        if tmp.is_file() {
            let _ = fs::rename(&tmp, &current);
        }
        return Err(format!("Could not restore the previous engine: {e}"));
    }
    if tmp.is_file() {
        fs::rename(&tmp, &prev)
            .map_err(|e| format!("Could not keep the current engine for roll-forward: {e}"))?;
    }
    let current_info = read_installed(dir);
    let prev_info = read_installed_from(&previous_dir(dir).join(INSTALLED_FILE));
    if let Some(info) = prev_info.as_ref() {
        write_installed_to(&installed_file(dir), info)?;
    } else {
        let _ = fs::remove_file(installed_file(dir));
    }
    if let Some(info) = current_info.as_ref() {
        write_installed_to(&previous_dir(dir).join(INSTALLED_FILE), info)?;
    } else {
        let _ = fs::remove_file(previous_dir(dir).join(INSTALLED_FILE));
    }
    Ok(prev_info.unwrap_or_default())
}

fn cleanup_work(work: &Path) {
    let _ = fs::remove_dir_all(work);
}

/// Download, verify and install a release archive. Run on a worker thread.
pub fn download_and_install(
    release: &ReleaseInfo,
    dir: &Path,
    progress: Arc<Mutex<UpdateProgress>>,
) -> Result<InstalledInfo, String> {
    let transport = UreqTransport::new();
    download_and_install_with(&transport, release, dir, &progress)
}

/// Same as [`download_and_install`] with an injected transport, so tests can
/// exercise verification without a network.
pub fn download_and_install_with(
    transport: &dyn Transport,
    release: &ReleaseInfo,
    dir: &Path,
    progress: &Mutex<UpdateProgress>,
) -> Result<InstalledInfo, String> {
    let asset = release.asset_for_platform().ok_or_else(|| {
        format!(
            "The release has no Stockfish archive for this platform ({}). NOT VERIFIED.",
            platform_asset_name().unwrap_or("unsupported platform")
        )
    })?;
    let expected = asset.sha256()?;
    fs::create_dir_all(dir).map_err(|e| format!("Could not create engine folder: {e}"))?;
    let work = dir.join(format!(".update-work-{}", std::process::id()));
    if work.exists() {
        let _ = fs::remove_dir_all(&work);
    }
    fs::create_dir_all(&work).map_err(|e| format!("Could not create update workspace: {e}"))?;
    let safe_name = asset
        .name
        .rsplit(['/', '\\'])
        .next()
        .filter(|n| !n.is_empty() && *n != "..")
        .unwrap_or("stockfish-archive");
    let archive = work.join(safe_name);
    let outcome = (|| -> Result<InstalledInfo, String> {
        download_archive(transport, asset, &archive, progress)?;
        let stage = work.join("stage");
        set_progress(progress, |p| p.phase = "Extracting".into());
        extract_archive(&archive, &asset.name, &stage)?;
        let info = InstalledInfo {
            tag: release.tag.clone(),
            version: release.version(),
            asset: asset.name.clone(),
            sha256: expected,
        };
        set_progress(progress, |p| p.phase = "Installing".into());
        install_staged(&stage, dir, &info)?;
        Ok(info)
    })();
    cleanup_work(&work);
    if outcome.is_ok() {
        set_progress(progress, |p| {
            p.phase = "Installed".into();
            p.bytes_done = p.bytes_total;
        });
    } else if let Ok(mut p) = progress.lock() {
        p.phase = "NOT VERIFIED".into();
    }
    outcome
}

/// Settings > Engine update state, polled once per frame by the app.
pub struct EngineUpdateUi {
    pub loaded: bool,
    pub checked: bool,
    pub latest: Option<ReleaseInfo>,
    pub installed: Option<InstalledInfo>,
    pub previous_available: bool,
    pub check_job: Option<Job<Result<ReleaseInfo, String>>>,
    pub install_job: Option<Job<Result<InstalledInfo, String>>>,
    pub rollback_job: Option<Job<Result<InstalledInfo, String>>>,
    pub progress: Arc<Mutex<UpdateProgress>>,
    pub error: Option<String>,
    pub notice: Option<String>,
    /// True whenever the last network/checksum operation could not be
    /// verified, so the UI can show NOT VERIFIED.
    pub unavailable: bool,
}

impl Default for EngineUpdateUi {
    fn default() -> Self {
        Self {
            loaded: false,
            checked: false,
            latest: None,
            installed: None,
            previous_available: false,
            check_job: None,
            install_job: None,
            rollback_job: None,
            progress: Arc::new(Mutex::new(UpdateProgress::default())),
            error: None,
            notice: None,
            unavailable: false,
        }
    }
}

impl EngineUpdateUi {
    pub fn dir() -> PathBuf {
        engine_dir()
    }

    pub fn busy(&self) -> bool {
        self.install_job.is_some() || self.rollback_job.is_some()
    }

    pub fn checking(&self) -> bool {
        self.check_job.is_some()
    }

    pub fn progress_snapshot(&self) -> UpdateProgress {
        self.progress.lock().map(|p| p.clone()).unwrap_or_default()
    }

    /// Ask the official release feed for the newest version. Only called from
    /// the explicit Check for updates button.
    pub fn start_check(&mut self, app: &mut crate::app::App) {
        if self.check_job.is_some() || self.busy() {
            return;
        }
        self.error = None;
        self.notice = Some("Checking the official Stockfish release feed…".into());
        self.check_job = Some(app.io_job(fetch_latest_release));
    }

    /// Download the selected latest asset, verify its checksum and install it.
    pub fn start_download(&mut self, app: &mut crate::app::App) {
        if self.busy() || self.check_job.is_some() {
            return;
        }
        let Some(release) = self.latest.clone() else {
            self.error = Some("Check for updates before downloading.".into());
            return;
        };
        let Some(asset) = release.asset_for_platform() else {
            self.unavailable = true;
            self.error = Some(format!(
                "The release has no Stockfish archive for this platform ({}). Download NOT VERIFIED.",
                platform_asset_name().unwrap_or("unsupported platform")
            ));
            return;
        };
        if let Err(e) = asset.sha256() {
            self.unavailable = true;
            self.error = Some(e);
            return;
        }
        app.stop_engine_for_update();
        let progress = Arc::new(Mutex::new(UpdateProgress {
            phase: "Starting download".into(),
            bytes_done: 0,
            bytes_total: asset.size,
        }));
        self.progress = progress.clone();
        self.error = None;
        self.unavailable = false;
        self.notice = Some(format!(
            "Downloading Stockfish {} and verifying SHA-256…",
            release.version()
        ));
        let dir = Self::dir();
        self.install_job = Some(app.io_job(move || download_and_install(&release, &dir, progress)));
    }

    /// Restore the engine kept in `previous/`.
    pub fn start_rollback(&mut self, app: &mut crate::app::App) {
        if self.busy() || self.check_job.is_some() {
            return;
        }
        app.stop_engine_for_update();
        self.error = None;
        self.notice = Some("Restoring the previous engine version…".into());
        let dir = Self::dir();
        self.rollback_job = Some(app.io_job(move || rollback(&dir)));
    }

    /// Poll jobs once per frame and restart the engine after an install or
    /// rollback. Returns true when visible state changed.
    pub fn poll(&mut self, app: &mut crate::app::App) -> bool {
        let mut changed = false;
        if !self.loaded {
            self.loaded = true;
            let dir = Self::dir();
            self.installed = read_installed(&dir);
            self.previous_available = has_previous(&dir);
        }
        if let Some(job) = self.check_job.as_mut() {
            match job.poll() {
                Some(Ok(release)) => {
                    self.latest = Some(release);
                    self.checked = true;
                    self.unavailable = false;
                    self.error = None;
                    self.notice = Some("Release check finished.".into());
                    self.check_job = None;
                    changed = true;
                }
                Some(Err(e)) => {
                    self.checked = true;
                    self.unavailable = true;
                    self.error = Some(format!(
                        "Update check failed: {e}. Network unavailable; live downloads are NOT VERIFIED."
                    ));
                    self.notice = None;
                    self.check_job = None;
                    changed = true;
                }
                None => {}
            }
        }
        if let Some(job) = self.install_job.as_mut()
            && let Some(result) = job.poll()
        {
            self.install_job = None;
            app.reload_engine_from_disk();
            let dir = Self::dir();
            self.previous_available = has_previous(&dir);
            match result {
                Ok(info) => {
                    self.notice = Some(format!(
                        "Stockfish {} installed and SHA-256 verified. The previous version is kept for rollback.",
                        info.version
                    ));
                    self.installed = Some(info);
                    self.error = None;
                    self.unavailable = false;
                }
                Err(e) => {
                    let message = if e.contains("NOT VERIFIED") {
                        e
                    } else {
                        format!("{e} Download NOT VERIFIED.")
                    };
                    self.error = Some(message);
                    self.notice = None;
                    self.unavailable = true;
                }
            }
            changed = true;
        }
        if let Some(job) = self.rollback_job.as_mut()
            && let Some(result) = job.poll()
        {
            self.rollback_job = None;
            app.reload_engine_from_disk();
            let dir = Self::dir();
            self.previous_available = has_previous(&dir);
            match result {
                Ok(info) => {
                    self.installed = if info.tag.is_empty() {
                        None
                    } else {
                        Some(info.clone())
                    };
                    self.notice = Some(if info.version.is_empty() {
                        "Rolled back to the previous engine.".into()
                    } else {
                        format!("Rolled back to Stockfish {}.", info.version)
                    });
                    self.error = None;
                    self.unavailable = false;
                }
                Err(e) => {
                    self.error = Some(e);
                    self.notice = None;
                }
            }
            changed = true;
        }
        changed
    }
}

/// Test transport that returns one canned response for every request.
#[cfg(test)]
struct CannedTransport {
    status: u16,
    body: Vec<u8>,
}

#[cfg(test)]
impl Transport for CannedTransport {
    fn get(
        &self,
        _url: &str,
        _headers: &[(&str, String)],
    ) -> Result<HttpResponse, crate::import::ImportError> {
        Ok(HttpResponse {
            status: self.status,
            retry_after: None,
            body: Box::new(BufReader::new(Cursor::new(self.body.clone()))),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_dir(name: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "ct-engine-update-{name}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sha_hex(bytes: &[u8]) -> String {
        let digest = Sha256::digest(bytes);
        digest.iter().map(|b| format!("{b:02x}")).collect()
    }

    const SAMPLE_RELEASE: &str = r#"{
        "tag_name": "sf_19",
        "name": "Stockfish 19",
        "html_url": "https://github.com/official-stockfish/Stockfish/releases/tag/sf_19",
        "assets": [
            {
                "name": "stockfish-linux-x86-64-universal.tar.gz",
                "browser_download_url": "https://example.invalid/sf.tar.gz",
                "size": 123,
                "digest": "sha256:9defc0d4e55d49c65a6d042f3e571a39fcea499ade6dbe741b53b8c65e03611f"
            }
        ]
    }"#;

    #[test]
    fn parses_release_metadata_and_digest() {
        let release = parse_release(SAMPLE_RELEASE).unwrap();
        assert_eq!(release.tag, "sf_19");
        assert_eq!(release.version(), "19");
        assert_eq!(release.assets.len(), 1);
        let asset = &release.assets[0];
        assert_eq!(
            asset.sha256().unwrap(),
            "9defc0d4e55d49c65a6d042f3e571a39fcea499ade6dbe741b53b8c65e03611f"
        );
        assert!(release.asset_for_platform().is_some() || platform_asset_name().is_none());
    }

    #[test]
    fn rejects_missing_or_malformed_digest() {
        let asset = ReleaseAsset {
            name: "stockfish.zip".into(),
            url: "https://example.invalid/stockfish.zip".into(),
            size: 1,
            digest: None,
        };
        assert!(asset.sha256().unwrap_err().contains("NOT VERIFIED"));
        let asset = ReleaseAsset {
            digest: Some("md5:abc".into()),
            ..asset
        };
        assert!(asset.sha256().unwrap_err().contains("NOT VERIFIED"));
        let asset = ReleaseAsset {
            digest: Some("sha256:abc".into()),
            ..asset
        };
        assert!(asset.sha256().unwrap_err().contains("NOT VERIFIED"));
    }

    #[test]
    fn compares_release_versions() {
        assert!(is_newer("sf_19", "18"));
        assert!(!is_newer("sf_19", "19"));
        assert!(!is_newer("sf_18", "19"));
        assert!(is_newer("sf_19", "17.1"));
        assert!(!is_newer("sf_19", ""));
        assert!(is_newer("Stockfish 20", "Stockfish 19"));
    }

    #[test]
    fn download_checks_sha256_and_marks_mismatch_not_verified() {
        let dir = temp_dir("download");
        let bytes = b"fake engine archive bytes".to_vec();
        let good = ReleaseAsset {
            name: "stockfish-test.tar.gz".into(),
            url: "https://example.invalid/archive".into(),
            size: bytes.len() as u64,
            digest: Some(format!("sha256:{}", sha_hex(&bytes))),
        };
        let transport = CannedTransport {
            status: 200,
            body: bytes.clone(),
        };
        let progress = Mutex::new(UpdateProgress::default());
        let dest = dir.join("archive.tar.gz");
        download_archive(&transport, &good, &dest, &progress).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), bytes);
        assert_eq!(progress.lock().unwrap().phase, "Verifying");

        let bad = ReleaseAsset {
            digest: Some(format!("sha256:{}", "0".repeat(64))),
            ..good.clone()
        };
        let err =
            download_archive(&transport, &bad, &dir.join("bad.tar.gz"), &progress).unwrap_err();
        assert!(err.contains("SHA-256"));
        assert!(err.contains("NOT VERIFIED"));
        assert!(!dir.join("bad.tar.gz").exists());

        let unavailable = CannedTransport {
            status: 503,
            body: Vec::new(),
        };
        let err = download_archive(
            &unavailable,
            &good,
            &dir.join("unavailable.tar.gz"),
            &progress,
        )
        .unwrap_err();
        assert!(err.contains("NOT VERIFIED"));
    }

    #[test]
    fn install_keeps_previous_version_and_rollback_swaps_back() {
        let dir = temp_dir("rollback");
        let stage1 = dir.join("stage1");
        fs::create_dir_all(&stage1).unwrap();
        fs::write(stage1.join(executable_name()), b"old engine").unwrap();
        let info1 = InstalledInfo {
            tag: "sf_18".into(),
            version: "18".into(),
            asset: "stockfish-linux-x86-64-universal.tar.gz".into(),
            sha256: "a".repeat(64),
        };
        install_staged(&stage1, &dir, &info1).unwrap();
        assert!(!has_previous(&dir));

        let stage2 = dir.join("stage2");
        fs::create_dir_all(&stage2).unwrap();
        fs::write(stage2.join(executable_name()), b"new engine").unwrap();
        fs::write(stage2.join("Copying.txt"), b"GPL").unwrap();
        let info2 = InstalledInfo {
            tag: "sf_19".into(),
            version: "19".into(),
            asset: "stockfish-linux-x86-64-universal.tar.gz".into(),
            sha256: "b".repeat(64),
        };
        install_staged(&stage2, &dir, &info2).unwrap();
        assert_eq!(fs::read(current_binary(&dir)).unwrap(), b"new engine");
        assert_eq!(fs::read(previous_binary(&dir)).unwrap(), b"old engine");
        assert!(has_previous(&dir));
        assert_eq!(read_installed(&dir).unwrap().version, "19");

        let restored = rollback(&dir).unwrap();
        assert_eq!(restored.version, "18");
        assert_eq!(fs::read(current_binary(&dir)).unwrap(), b"old engine");
        assert_eq!(fs::read(previous_binary(&dir)).unwrap(), b"new engine");
        assert_eq!(read_installed(&dir).unwrap().version, "18");

        let forward = rollback(&dir).unwrap();
        assert_eq!(forward.version, "19");
        assert_eq!(fs::read(current_binary(&dir)).unwrap(), b"new engine");
    }

    fn tar_header(name: &str, size: usize) -> [u8; 512] {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..108].copy_from_slice(b"0000644\0");
        h[108..116].copy_from_slice(b"0000000\0");
        h[116..124].copy_from_slice(b"0000000\0");
        let size_text = format!("{size:011o}\0");
        h[124..136].copy_from_slice(size_text.as_bytes());
        h[136..148].copy_from_slice(b"00000000000\0");
        for b in &mut h[148..156] {
            *b = b' ';
        }
        h[156] = b'0';
        h[257..263].copy_from_slice(b"ustar\0");
        h[263..265].copy_from_slice(b"00");
        let sum: u32 = h.iter().map(|&b| b as u32).sum();
        let check = format!("{sum:06o}\0 ");
        h[148..156].copy_from_slice(check.as_bytes());
        h
    }

    fn tar_gz(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar = Vec::new();
        for (name, body) in entries {
            tar.extend_from_slice(&tar_header(name, body.len()));
            tar.extend_from_slice(body);
            let pad = (512 - body.len() % 512) % 512;
            tar.extend(std::iter::repeat_n(0u8, pad));
        }
        tar.extend(std::iter::repeat_n(0u8, 1024));
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&tar).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn extracts_tar_gz_engine_and_licences() {
        let dir = temp_dir("tar");
        let asset_name = "stockfish-linux-x86-64-universal.tar.gz";
        let bytes = tar_gz(&[
            ("stockfish/Copying.txt", b"GPL text"),
            ("stockfish/AUTHORS", b"Authors"),
            (
                "stockfish/stockfish-linux-x86-64-universal",
                b"binary bytes",
            ),
        ]);
        let archive = dir.join("download.tar.gz");
        fs::write(&archive, bytes).unwrap();
        let stage = dir.join("stage");
        let bin = extract_archive(&archive, asset_name, &stage).unwrap();
        assert_eq!(bin, stage.join("stockfish"));
        assert_eq!(fs::read(&bin).unwrap(), b"binary bytes");
        assert_eq!(fs::read(stage.join("Copying.txt")).unwrap(), b"GPL text");
        assert!(stage.join("AUTHORS").is_file());
    }

    #[test]
    fn extracts_zip_windows_engine() {
        let dir = temp_dir("zip");
        let archive = dir.join("download.zip");
        {
            let file = File::create(&archive).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("stockfish/stockfish-windows-x86-64-universal.exe", options)
                .unwrap();
            zip.write_all(b"MZ engine").unwrap();
            zip.start_file("stockfish/Copying.txt", options).unwrap();
            zip.write_all(b"GPL").unwrap();
            zip.finish().unwrap();
        }
        let stage = dir.join("stage");
        let bin =
            extract_archive(&archive, "stockfish-windows-x86-64-universal.zip", &stage).unwrap();
        assert_eq!(bin, stage.join("stockfish.exe"));
        assert_eq!(fs::read(bin).unwrap(), b"MZ engine");
        assert_eq!(fs::read(stage.join("Copying.txt")).unwrap(), b"GPL");
    }
}
