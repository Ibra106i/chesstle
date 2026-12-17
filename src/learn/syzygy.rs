//! Syzygy tablebase manager and probing (F45, F34).
//!
//! The 3 to 5 piece Syzygy set is optional. Files live in a `syzygy`
//! directory under the app data folder. The manager fetches the official file
//! list, downloads one file at a time with HTTP Range resume, checks every
//! finished file against the published SHA-256 and records the verified hash
//! in `.verified.json`. Until a file has a matching verified entry it is shown
//! as NOT VERIFIED.
//!
//! Probing uses `shakmaty-syzygy` and only runs on worker jobs. Results are
//! cached by directory and FEN so repeated drill frames do not touch disk.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::{CastlingMode, Chess, Position};
use shakmaty_syzygy::Tablebase;

use crate::import::http::{Transport, UreqTransport};
use crate::jobs::Job;

/// Default hosting base for the standard Syzygy tables.
pub const DEFAULT_BASE_URL: &str = "https://tablebase.lichess.ovh/tables/standard/";
/// Official download list prefix that gets replaced when a custom base URL is
/// configured.
const OFFICIAL_PREFIX: &str = "https://tablebase.lichess.ovh/tables/standard/";
/// Name of the manifest that records SHA-256 verified files.
pub const VERIFIED_FILE: &str = ".verified.json";
/// Highest piece count the optional 3 to 5 set covers.
pub const MAX_PIECES: usize = 5;

/// A table file listed in the official metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableFile {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// Whether a file is a WDL or DTZ table.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableKind {
    Wdl,
    Dtz,
}

#[cfg(test)]
impl TableFile {
    pub fn kind(&self) -> TableKind {
        if self.name.ends_with(".rtbz") {
            TableKind::Dtz
        } else {
            TableKind::Wdl
        }
    }
}

/// Number of pieces in a table filename such as `KRPvKR.rtbw`.
pub fn material_pieces(name: &str) -> usize {
    let stem = name
        .rsplit('/')
        .next()
        .unwrap_or(name)
        .split('.')
        .next()
        .unwrap_or(name);
    let mut pieces = 0;
    for ch in stem.chars() {
        if matches!(ch, 'K' | 'Q' | 'R' | 'B' | 'N' | 'P') {
            pieces += 1;
        }
    }
    pieces
}

/// Parse `bytes.tsv`: one `<size>\t<filename>` line per table file.
pub fn parse_bytes_tsv(text: &str) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let mut parts = line.trim().split('\t');
        let Some(size) = parts.next() else { continue };
        let Some(name) = parts.next() else { continue };
        let Ok(size) = size.trim().parse::<u64>() else {
            continue;
        };
        let name = name.trim();
        if !name.is_empty() {
            out.insert(name.to_string(), size);
        }
    }
    out
}

/// Parse the published `sha256` list: `<hash>  <filename>` per line.
pub fn parse_sha256(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(name) = parts.next() else { continue };
        if hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            out.insert(name.to_string(), hash.to_ascii_lowercase());
        }
    }
    out
}

fn normalize_base(base_url: &str) -> String {
    let trimmed = base_url.trim();
    if trimmed.is_empty() {
        return DEFAULT_BASE_URL.to_string();
    }
    if trimmed.ends_with('/') {
        trimmed.to_string()
    } else {
        format!("{trimmed}/")
    }
}

/// Build the 3 to 5 piece file plan from the three published metadata files.
/// `download.txt` carries full URLs, `bytes.tsv` sizes and `sha256` hashes.
pub fn build_plan(
    download_txt: &str,
    bytes_tsv: &str,
    sha256_txt: &str,
    base_url: &str,
) -> Result<Vec<TableFile>, String> {
    let sizes = parse_bytes_tsv(bytes_tsv);
    let hashes = parse_sha256(sha256_txt);
    let base = normalize_base(base_url);
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for raw in download_txt.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let relative = if let Some(rest) = line.strip_prefix(OFFICIAL_PREFIX) {
            rest.to_string()
        } else if let Some(pos) = line.find("/standard/") {
            line[pos + "/standard/".len()..].to_string()
        } else {
            line.trim_start_matches('/').to_string()
        };
        let name = relative.rsplit('/').next().unwrap_or("").to_string();
        if name.is_empty() || material_pieces(&name) > MAX_PIECES {
            continue;
        }
        if !name.ends_with(".rtbw") && !name.ends_with(".rtbz") {
            continue;
        }
        if !seen.insert(name.clone()) {
            continue;
        }
        let Some(&size) = sizes.get(&name) else {
            return Err(format!("The published size list has no entry for {name}."));
        };
        let Some(sha256) = hashes.get(&name) else {
            return Err(format!("The published hash list has no entry for {name}."));
        };
        out.push(TableFile {
            name,
            url: format!("{base}{relative}"),
            size,
            sha256: sha256.clone(),
        });
    }
    if out.is_empty() {
        return Err("The tablebase file list contained no 3 to 5 piece tables.".into());
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Fetch and build the file plan over the network. Run on a worker thread.
pub fn fetch_plan(base_url: &str) -> Result<Vec<TableFile>, String> {
    let base = normalize_base(base_url);
    let transport = UreqTransport::new();
    let get_text = |name: &str| -> Result<String, String> {
        let url = format!("{base}{name}");
        let mut response = transport
            .get(&url, &[])
            .map_err(|e| format!("Could not fetch {url}: {e}"))?;
        if !response.is_success() {
            return Err(format!(
                "{url} answered HTTP {} instead of 200.",
                response.status
            ));
        }
        response.read_to_string().map_err(|e| e.to_string())
    };
    let download = get_text("download.txt")?;
    let sizes = get_text("bytes.tsv")?;
    let hashes = get_text("sha256")?;
    build_plan(&download, &sizes, &hashes, &base)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct VerifiedManifest {
    files: BTreeMap<String, String>,
}

fn read_manifest(dir: &Path) -> VerifiedManifest {
    let Ok(raw) = fs::read_to_string(dir.join(VERIFIED_FILE)) else {
        return VerifiedManifest::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn write_manifest(dir: &Path, manifest: &VerifiedManifest) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(manifest).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{VERIFIED_FILE}.tmp"));
    fs::write(&tmp, bytes).map_err(|e| format!("Could not write the verified list: {e}"))?;
    fs::rename(&tmp, dir.join(VERIFIED_FILE))
        .map_err(|e| format!("Could not replace the verified list: {e}"))
}

/// What the manager knows about the local tablebase folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Table files (not `.part`) found in the folder.
    pub present: usize,
    /// Expected files from the plan, or 0 when the plan has not been fetched.
    pub expected: usize,
    pub bytes_on_disk: u64,
    /// Present files whose SHA-256 matches the plan and the verified manifest.
    pub verified: usize,
}

impl Status {
    pub fn complete(&self) -> bool {
        self.expected > 0 && self.present >= self.expected
    }

    /// True only when every expected file was SHA-256 checked and recorded.
    pub fn fully_verified(&self) -> bool {
        self.expected > 0 && self.present >= self.expected && self.verified >= self.expected
    }

    pub fn state_label(&self) -> &'static str {
        if self.present == 0 && !self.complete() {
            "Not installed"
        } else if self.fully_verified() {
            "Installed and verified"
        } else if self.present > 0 {
            "NOT VERIFIED"
        } else {
            "Not installed"
        }
    }
}

/// Inspect the folder on disk. Run on a worker thread.
pub fn scan_status(dir: &Path, plan: Option<&[TableFile]>) -> Status {
    let manifest = read_manifest(dir);
    let mut status = Status {
        expected: plan.map(|p| p.len()).unwrap_or(0),
        ..Status::default()
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return status;
    };
    let expected_by_name: HashMap<&str, &TableFile> = plan
        .map(|files| files.iter().map(|f| (f.name.as_str(), f)).collect())
        .unwrap_or_default();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !(name.ends_with(".rtbw") || name.ends_with(".rtbz")) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        status.present += 1;
        status.bytes_on_disk += meta.len();
        if let Some(file) = expected_by_name.get(name.as_str())
            && meta.len() == file.size
            && manifest.files.get(&name) == Some(&file.sha256)
        {
            status.verified += 1;
        }
    }
    status
}

/// Verify every expected file that is present on disk by hashing its bytes.
/// Updates the verified manifest for matches and removes stale entries for
/// mismatches. Run on a worker thread.
pub fn verify_dir(dir: &Path, plan: &[TableFile]) -> Result<Status, String> {
    let mut manifest = read_manifest(dir);
    for file in plan {
        let path = dir.join(&file.name);
        let Ok(meta) = fs::metadata(&path) else {
            manifest.files.remove(&file.name);
            continue;
        };
        if !meta.is_file() || meta.len() != file.size {
            manifest.files.remove(&file.name);
            continue;
        }
        let digest = sha256_file(&path)?;
        if digest.eq_ignore_ascii_case(&file.sha256) {
            manifest.files.insert(file.name.clone(), digest);
        } else {
            manifest.files.remove(&file.name);
        }
    }
    // Drop entries that are no longer part of the plan.
    let planned: std::collections::BTreeSet<&str> = plan.iter().map(|f| f.name.as_str()).collect();
    manifest.files.retain(|k, _| planned.contains(k.as_str()));
    write_manifest(dir, &manifest)?;
    Ok(scan_status(dir, Some(plan)))
}

/// Remove every tablebase file and the verified list. Run on a worker thread.
pub fn delete_dir(dir: &Path) -> Result<(), String> {
    match fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Could not delete the tablebase folder: {e}")),
    }
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file =
        fs::File::open(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}

/// Progress shared between a download worker and the Settings screen.
#[derive(Clone, Debug, Default)]
pub struct DownloadProgress {
    pub file: String,
    pub file_index: usize,
    pub file_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub phase: String,
    pub finished: bool,
    pub error: Option<String>,
}

pub type SharedProgress = Arc<Mutex<DownloadProgress>>;

/// A running download, if any.
pub struct DownloadHandle {
    pub progress: SharedProgress,
    pub cancel: Arc<AtomicBool>,
    pub job: Job<Result<(), String>>,
}

/// Download, resume and SHA-verify the whole plan sequentially. A partial
/// file is kept as `<name>.part` so the next run continues from its length.
pub fn download_plan(
    dir: &Path,
    plan: &[TableFile],
    progress: SharedProgress,
    cancel: Arc<AtomicBool>,
) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let total_bytes: u64 = plan.iter().map(|f| f.size).sum();
    let mut manifest = read_manifest(dir);
    let mut done_bytes: u64 = 0;
    for (index, file) in plan.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            set_progress(&progress, |p| p.phase = "Paused".into());
            return Err("Download paused.".into());
        }
        let final_path = dir.join(&file.name);
        let part_path = dir.join(format!("{}.part", file.name));
        let already_verified = manifest.files.get(&file.name) == Some(&file.sha256)
            && fs::metadata(&final_path)
                .map(|m| m.is_file() && m.len() == file.size)
                .unwrap_or(false);
        if already_verified {
            done_bytes += file.size;
            set_progress(&progress, |p| {
                p.file = file.name.clone();
                p.file_index = index + 1;
                p.file_total = plan.len();
                p.bytes_done = done_bytes;
                p.bytes_total = total_bytes;
                p.phase = "Verified".into();
            });
            continue;
        }
        let mut offset = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
        if offset > file.size {
            let _ = fs::remove_file(&part_path);
            offset = 0;
        }
        if offset == file.size && file.size > 0 {
            // The part file looks complete: verify it before accepting.
            let digest = sha256_file(&part_path)?;
            if digest.eq_ignore_ascii_case(&file.sha256) {
                fs::rename(&part_path, &final_path)
                    .map_err(|e| format!("Could not finish {}: {e}", file.name))?;
                manifest.files.insert(file.name.clone(), digest);
                write_manifest(dir, &manifest)?;
                done_bytes += file.size;
                continue;
            }
            let _ = fs::remove_file(&part_path);
            offset = 0;
        }
        set_progress(&progress, |p| {
            p.file = file.name.clone();
            p.file_index = index + 1;
            p.file_total = plan.len();
            p.bytes_done = done_bytes + offset;
            p.bytes_total = total_bytes;
            p.phase = if offset > 0 {
                "Resuming".into()
            } else {
                "Downloading".into()
            };
        });
        let transport = UreqTransport::new();
        let mut headers: Vec<(&str, String)> = Vec::new();
        if offset > 0 {
            headers.push(("Range", format!("bytes={offset}-")));
        }
        let mut response = transport
            .get(&file.url, &headers)
            .map_err(|e| format!("Could not download {}: {e}", file.name))?;
        let resumed_ok = response.status == 206 && offset > 0;
        if response.status == 416 && offset > 0 {
            // The server says the range is past the end; drop the part and
            // retry once from the start.
            let _ = fs::remove_file(&part_path);
            offset = 0;
            let retry = transport
                .get(&file.url, &[])
                .map_err(|e| format!("Could not download {}: {e}", file.name))?;
            if !retry.is_success() {
                return Err(format!(
                    "{} answered HTTP {} instead of 200.",
                    file.url, retry.status
                ));
            }
            response = retry;
        } else if !resumed_ok && !response.is_success() {
            return Err(format!(
                "{} answered HTTP {} instead of 200.",
                file.url, response.status
            ));
        }
        let append = resumed_ok || (response.status == 206 && offset > 0);
        if !append && offset > 0 {
            // Server ignored the Range header: restart the part file.
            let _ = fs::remove_file(&part_path);
            offset = 0;
        }
        let mut out = if append {
            fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&part_path)
                .map_err(|e| format!("Could not open {}: {e}", file.name))?
        } else {
            fs::File::create(&part_path)
                .map_err(|e| format!("Could not create {}: {e}", file.name))?
        };
        let mut written = offset;
        let mut buf = [0u8; 64 * 1024];
        loop {
            if cancel.load(Ordering::Relaxed) {
                out.flush().ok();
                set_progress(&progress, |p| p.phase = "Paused".into());
                return Err("Download paused.".into());
            }
            let n = response
                .body
                .read(&mut buf)
                .map_err(|e| format!("Download of {} failed: {e}", file.name))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])
                .map_err(|e| format!("Could not write {}: {e}", file.name))?;
            written += n as u64;
            set_progress(&progress, |p| {
                p.bytes_done = done_bytes + written;
            });
        }
        out.flush().ok();
        drop(out);
        if file.size > 0 && written != file.size {
            return Err(format!(
                "Download of {} stopped at {written} of {} bytes.",
                file.name, file.size
            ));
        }
        let digest = sha256_file(&part_path)?;
        if !digest.eq_ignore_ascii_case(&file.sha256) {
            let _ = fs::remove_file(&part_path);
            return Err(format!(
                "SHA-256 check failed for {}; the file was removed.",
                file.name
            ));
        }
        fs::rename(&part_path, &final_path)
            .map_err(|e| format!("Could not finish {}: {e}", file.name))?;
        manifest.files.insert(file.name.clone(), digest);
        write_manifest(dir, &manifest)?;
        done_bytes += file.size;
    }
    set_progress(&progress, |p| {
        p.phase = "Done".into();
        p.bytes_done = total_bytes;
        p.finished = true;
    });
    Ok(())
}

fn set_progress(progress: &SharedProgress, f: impl FnOnce(&mut DownloadProgress)) {
    if let Ok(mut guard) = progress.lock() {
        f(&mut guard);
    }
}

/// A tablebase probe from the side to move's point of view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Probe {
    /// WDL50 value: -2 loss, -1 blessed loss, 0 draw, 1 cursed win, 2 win.
    pub wdl: i32,
    /// DTZ in plies, from the side to move. Positive means the side to move
    /// wins; negative means it loses.
    pub dtz: i32,
    pub rounded: bool,
    pub best_uci: Option<String>,
    pub best_san: Option<String>,
    pub best_dtz: Option<i32>,
}

impl Probe {
    /// The WDL and DTZ pair the pure drill grader consumes.
    pub fn to_wdl_dtz(&self) -> crate::learn::endgames::WdlDtz {
        crate::learn::endgames::WdlDtz {
            wdl: self.wdl,
            dtz: self.dtz,
        }
    }
}

fn position_from_fen(fen: &str) -> Result<Chess, String> {
    let parsed = Fen::from_ascii(fen.trim().as_bytes()).map_err(|e| format!("Invalid FEN: {e}"))?;
    parsed
        .into_position(CastlingMode::Standard)
        .map_err(|e| format!("Invalid position: {e}"))
}

fn probe_with(tables: &Tablebase<Chess>, pos: &Chess) -> Result<Probe, String> {
    let wdl = tables
        .probe_wdl_after_zeroing(pos)
        .map_err(|e| format!("Tablebase cannot probe this position: {e}"))?;
    let dtz = tables
        .probe_dtz(pos)
        .map_err(|e| format!("Tablebase cannot probe this position: {e}"))?;
    let (best_uci, best_san, best_dtz) = match tables.best_move(pos) {
        Ok(Some((mv, dtz))) => (
            Some(crate::chess_core::move_to_uci(mv)),
            Some(SanPlus::from_move(pos.clone(), mv).to_string()),
            Some(dtz.ignore_rounding().0),
        ),
        _ => (None, None, None),
    };
    let rounded = matches!(dtz, shakmaty_syzygy::MaybeRounded::Rounded(_));
    Ok(Probe {
        wdl: i32::from(wdl),
        dtz: dtz.ignore_rounding().0,
        rounded,
        best_uci,
        best_san,
        best_dtz,
    })
}

static PROBE_CACHE: OnceLock<Mutex<HashMap<(PathBuf, String), Probe>>> = OnceLock::new();

fn probe_cache() -> &'static Mutex<HashMap<(PathBuf, String), Probe>> {
    PROBE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Open a tablebase directory and probe several positions with one handle.
pub struct Prober {
    tables: Tablebase<Chess>,
    dir: PathBuf,
    max_pieces: usize,
}

impl Prober {
    pub fn open(dir: &Path) -> Result<Self, String> {
        if !dir.is_dir() {
            return Err(format!(
                "No Syzygy tables are installed at {}. Install them in Settings > Endgames.",
                dir.display()
            ));
        }
        let mut tables = Tablebase::<Chess>::new();
        let added = tables
            .add_directory(dir)
            .map_err(|e| format!("Could not read the Syzygy folder: {e}"))?;
        if added == 0 || tables.max_pieces() == 0 {
            return Err(
                "The Syzygy folder has no table files. Install the 3 to 5 piece set in Settings > Endgames."
                    .into(),
            );
        }
        Ok(Self {
            max_pieces: tables.max_pieces(),
            tables,
            dir: dir.to_path_buf(),
        })
    }

    pub fn probe(&mut self, fen: &str) -> Result<Probe, String> {
        let key = (self.dir.clone(), fen.trim().to_string());
        if let Ok(cache) = probe_cache().lock()
            && let Some(hit) = cache.get(&key)
        {
            return Ok(hit.clone());
        }
        let pos = position_from_fen(fen)?;
        let pieces = pos.board().occupied().count();
        if pieces > self.max_pieces {
            return Err(format!(
                "This position has {pieces} pieces; the installed tables cover up to {}.",
                self.max_pieces
            ));
        }
        let probe = probe_with(&self.tables, &pos)?;
        if let Ok(mut cache) = probe_cache().lock() {
            if cache.len() > 8192 {
                cache.clear();
            }
            cache.insert(key, probe.clone());
        }
        Ok(probe)
    }

    /// Probe the position after playing `uci`. The result is from the
    /// opponent's point of view; callers negate the WDL and DTZ to score the
    /// move for the player who made it.
    pub fn probe_after(&mut self, fen: &str, uci: &str) -> Result<(String, Probe), String> {
        let pos = position_from_fen(fen)?;
        let mv = crate::chess_core::parse_uci(&pos, uci)
            .ok_or_else(|| format!("Move {uci} is not legal in this position."))?;
        let next = pos
            .clone()
            .play(mv)
            .map_err(|e| format!("Could not play {uci}: {e}"))?;
        let next_fen = Fen::from_position(&next, shakmaty::EnPassantMode::Legal).to_string();
        let probe = self.probe(&next_fen)?;
        Ok((next_fen, probe))
    }
}

/// Forget cached probes (used by tests after a tablebase folder changes).
#[cfg(test)]
pub fn clear_probe_cache() {
    if let Ok(mut cache) = probe_cache().lock() {
        cache.clear();
    }
}

/// Progress and jobs for the Settings > Endgames tablebase manager.
/// Result of one table-list load: the saved base URL, the scan status, an
/// optional download plan and an optional plain message.
type LoadOutcome = (String, Status, Option<Vec<TableFile>>, Option<String>);

pub struct SyzygyUi {
    pub loaded: bool,
    pub base_url: String,
    pub base_saved: String,
    pub status: Option<Status>,
    pub plan: Option<Vec<TableFile>>,
    pub load_job: Option<Job<Result<LoadOutcome, String>>>,
    pub verify_job: Option<Job<Result<Status, String>>>,
    pub delete_job: Option<Job<Result<(), String>>>,
    pub download: Option<DownloadHandle>,
    pub confirm_delete: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
}

impl Default for SyzygyUi {
    fn default() -> Self {
        Self {
            loaded: false,
            base_url: DEFAULT_BASE_URL.to_string(),
            base_saved: String::new(),
            status: None,
            plan: None,
            load_job: None,
            verify_job: None,
            delete_job: None,
            download: None,
            confirm_delete: false,
            error: None,
            notice: None,
        }
    }
}

impl SyzygyUi {
    /// The folder the manager owns. Kept beside the app database.
    pub fn dir() -> PathBuf {
        crate::app::data_dir().join("syzygy")
    }

    /// Start the first load: local status and the published file list. Both
    /// run on a worker thread. A network failure leaves local status visible.
    pub fn start_load(&mut self, app: &mut crate::app::App) {
        self.start_load_inner(app, false);
    }

    /// Save the base URL and reload the file list from it.
    pub fn reload_with_url(&mut self, app: &mut crate::app::App) {
        self.start_load_inner(app, true);
    }

    fn start_load_inner(&mut self, app: &mut crate::app::App, write_base: bool) {
        self.loaded = true;
        let profile = app.active_profile;
        let dir = Self::dir();
        let base_in = normalize_base(&self.base_url);
        let job = app.db_job(move |db| {
            let base = if write_base {
                db.set_setting(profile, "syzygy.base_url", &base_in)
                    .map_err(|e| format!("Could not save the base URL: {e}"))?;
                base_in
            } else {
                db.get_setting(profile, "syzygy.base_url")
                    .ok()
                    .flatten()
                    .map(|v| normalize_base(&v))
                    .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
            };
            let local = scan_status(&dir, None);
            match fetch_plan(&base) {
                Ok(plan) => {
                    let status = scan_status(&dir, Some(&plan));
                    Ok((base, status, Some(plan), None))
                }
                Err(e) => Ok((base, local, None, Some(e))),
            }
        });
        self.load_job = Some(job);
    }

    /// Poll every job once per frame. Returns true when something changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(job) = self.load_job.as_mut() {
            match job.poll() {
                Some(Ok((base, status, plan, meta_error))) => {
                    self.base_url = base.clone();
                    self.base_saved = base;
                    self.status = Some(status);
                    self.plan = plan;
                    if let Some(e) = meta_error
                        && self.error.is_none()
                    {
                        self.error = Some(format!(
                            "Could not fetch the official file list: {e}. Local files are shown but are NOT VERIFIED."
                        ));
                    }
                    self.load_job = None;
                    changed = true;
                }
                Some(Err(e)) => {
                    self.error = Some(e);
                    self.load_job = None;
                    changed = true;
                }
                None => {}
            }
        }
        if let Some(job) = self.verify_job.as_mut() {
            match job.poll() {
                Some(Ok(status)) => {
                    self.status = Some(status);
                    self.notice = Some("SHA-256 verification finished.".into());
                    self.error = None;
                    self.verify_job = None;
                    changed = true;
                }
                Some(Err(e)) => {
                    self.error = Some(e);
                    self.verify_job = None;
                    changed = true;
                }
                None => {}
            }
        }
        if let Some(job) = self.delete_job.as_mut() {
            match job.poll() {
                Some(Ok(())) => {
                    self.notice = Some("The downloaded tables were deleted.".into());
                    self.status = Some(Status::default());
                    self.delete_job = None;
                    if let Some(handle) = self.download.take() {
                        handle.cancel.store(true, Ordering::Relaxed);
                    }
                    self.error = None;
                    changed = true;
                }
                Some(Err(e)) => {
                    self.error = Some(e);
                    self.delete_job = None;
                    changed = true;
                }
                None => {}
            }
        }
        if let Some(handle) = self.download.as_mut()
            && let Some(result) = handle.job.poll()
        {
            let dir = Self::dir();
            let plan = self.plan.clone();
            match result {
                Ok(()) => {
                    self.notice = Some(
                        "Download finished and every file passed SHA-256 verification.".into(),
                    );
                    self.error = None;
                    if let Some(plan) = plan {
                        self.status = Some(scan_status(&dir, Some(&plan)));
                    }
                }
                Err(e) => {
                    // A paused download is not an error the user needs in red,
                    // and the partial files are kept for resume.
                    if e.contains("paused") {
                        self.notice =
                            Some("Download paused. Resume continues from the partial file.".into());
                    } else {
                        self.error = Some(e);
                    }
                }
            }
            self.download = None;
            changed = true;
        }
        changed
    }

    pub fn start_verify(&mut self, app: &mut crate::app::App) {
        let Some(plan) = self.plan.clone() else {
            self.error = Some("The official file list has not been loaded yet.".into());
            return;
        };
        let dir = Self::dir();
        self.error = None;
        self.verify_job = Some(app.io_job(move || verify_dir(&dir, &plan)));
    }

    pub fn start_delete(&mut self, app: &mut crate::app::App) {
        if let Some(handle) = self.download.as_ref() {
            handle.cancel.store(true, Ordering::Relaxed);
        }
        let dir = Self::dir();
        self.error = None;
        self.delete_job = Some(app.io_job(move || delete_dir(&dir)));
    }

    pub fn start_download(&mut self, app: &mut crate::app::App) {
        let Some(plan) = self.plan.clone() else {
            self.error = Some("The official file list has not been loaded yet.".into());
            return;
        };
        if self.download.is_some() {
            return;
        }
        let profile = app.active_profile;
        app.persist_setting(profile, "syzygy.base_url", self.base_saved.clone());
        let dir = Self::dir();
        let progress: SharedProgress = Arc::new(Mutex::new(DownloadProgress {
            file_total: plan.len(),
            bytes_total: plan.iter().map(|f| f.size).sum(),
            ..DownloadProgress::default()
        }));
        let cancel = Arc::new(AtomicBool::new(false));
        let p = Arc::clone(&progress);
        let c = Arc::clone(&cancel);
        let job = app.io_job(move || {
            let result = download_plan(&dir, &plan, Arc::clone(&p), c);
            if let Err(e) = &result
                && let Ok(mut guard) = p.lock()
            {
                guard.error = Some(e.clone());
                guard.finished = true;
            }
            result
        });
        self.error = None;
        self.notice = None;
        self.download = Some(DownloadHandle {
            progress,
            cancel,
            job,
        });
    }

    pub fn pause(&self) {
        if let Some(handle) = self.download.as_ref() {
            handle.cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// Convert a WDL value to a stable outcome bucket: 1 win, 0 draw, -1 loss.
/// Cursed wins count as wins for the side to move in drill mode, blessed
/// losses as losses, because the drill plays without the 50-move clock.
#[cfg(test)]
pub fn wdl_outcome(wdl: i32) -> i8 {
    match wdl {
        w if w > 0 => 1,
        w if w < 0 => -1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_counts_ignore_the_v_separator() {
        assert_eq!(material_pieces("KQvK.rtbw"), 3);
        assert_eq!(material_pieces("KRPvKR.rtbz"), 5);
        assert_eq!(material_pieces("KQQQQQvK.rtbw"), 7);
    }

    #[test]
    fn plan_keeps_only_three_to_five_piece_files_and_rewrites_base() {
        let download = "\
https://tablebase.lichess.ovh/tables/standard/3-4-5-wdl/KQvK.rtbw
https://tablebase.lichess.ovh/tables/standard/3-4-5-dtz/KQvK.rtbz
https://tablebase.lichess.ovh/tables/standard/7/6v1_pawnless/KQQQQQvK.rtbw
";
        let sizes = "272\tKQvK.rtbw\n5392\tKQvK.rtbz\n100\tKQQQQQvK.rtbw\n";
        let h1 = "a".repeat(64);
        let h2 = "b".repeat(64);
        let hashes = format!("{h1}  KQvK.rtbw\n{h2}  KQvK.rtbz\n{h1}  KQQQQQvK.rtbw\n");
        let plan = build_plan(download, sizes, &hashes, "https://mirror.example/tables").unwrap();
        assert_eq!(plan.len(), 2);
        assert_eq!(
            plan[0].url,
            "https://mirror.example/tables/3-4-5-wdl/KQvK.rtbw"
        );
        assert_eq!(plan[0].size, 272);
        assert_eq!(plan[0].sha256, h1);
        assert_eq!(plan[1].kind(), TableKind::Dtz);
        assert_eq!(
            plan[1].url,
            "https://mirror.example/tables/3-4-5-dtz/KQvK.rtbz"
        );
    }

    #[test]
    fn plan_rejects_missing_metadata() {
        let download = "https://tablebase.lichess.ovh/tables/standard/3-4-5-wdl/KQvK.rtbw\n";
        let err = build_plan(download, "", "", DEFAULT_BASE_URL).unwrap_err();
        assert!(err.contains("size list"));
    }

    #[test]
    fn status_marks_unverified_files_until_manifest_matches() {
        let dir = std::env::temp_dir().join(format!("ct-syzygy-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let bytes = b"table-bytes";
        fs::write(dir.join("KQvK.rtbw"), bytes).unwrap();
        let hash = sha256_file(&dir.join("KQvK.rtbw")).unwrap();
        let plan = vec![TableFile {
            name: "KQvK.rtbw".into(),
            url: "https://example/KQvK.rtbw".into(),
            size: bytes.len() as u64,
            sha256: hash.clone(),
        }];
        let status = scan_status(&dir, Some(&plan));
        assert_eq!(status.present, 1);
        assert_eq!(status.verified, 0);
        assert_eq!(status.state_label(), "NOT VERIFIED");
        let verified = verify_dir(&dir, &plan).unwrap();
        assert_eq!(verified.verified, 1);
        assert!(verified.fully_verified());
        assert_eq!(verified.state_label(), "Installed and verified");
        // A changed file is no longer verified.
        fs::write(dir.join("KQvK.rtbw"), b"tampered").unwrap();
        let after = scan_status(&dir, Some(&plan));
        assert_eq!(after.verified, 0);
        assert_eq!(after.state_label(), "NOT VERIFIED");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_removes_partial_and_final_files() {
        let dir = std::env::temp_dir().join(format!("ct-syzygy-del-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("KQvK.rtbw.part"), b"x").unwrap();
        fs::write(dir.join(VERIFIED_FILE), b"{}").unwrap();
        delete_dir(&dir).unwrap();
        assert!(!dir.exists());
        // Deleting a missing folder succeeds.
        delete_dir(&dir).unwrap();
    }

    #[test]
    fn known_positions_match_the_bundled_three_piece_tables() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/syzygy-3");
        clear_probe_cache();
        let mut prober = Prober::open(&dir).expect("fixture tables");
        let kqk = prober.probe("7k/8/5KQ1/8/8/8/8/8 w - - 0 1").expect("KQK");
        assert_eq!(kqk.wdl, 2);
        assert_eq!(kqk.dtz, 1);
        let krk = prober.probe("7k/8/5KR1/8/8/8/8/8 w - - 0 1").expect("KRK");
        assert_eq!(krk.wdl, 2);
        assert_eq!(krk.dtz, 5);
        let kbk = prober.probe("7k/8/5K2/8/8/8/8/6B1 w - - 0 1").expect("KBK");
        assert_eq!(kbk.wdl, 0);
        let kpk = prober
            .probe("4k3/8/4K3/4P3/8/8/8/8 w - - 0 1")
            .expect("KPK");
        assert_eq!(kpk.wdl, 2);
        assert_eq!(kpk.dtz, 3);
        // Stepping aside throws the win: the child position is a draw and
        // judge_move marks the move as a mistake.
        let (_, after) = prober
            .probe_after("4k3/8/4K3/4P3/8/8/8/8 w - - 0 1", "e6d5")
            .expect("Kd5");
        assert_eq!(after.wdl, 0);
        let grade = crate::learn::endgames::judge_move(&kpk.to_wdl_dtz(), &after.to_wdl_dtz());
        assert!(grade.mistake);
        // The best move keeps the win.
        let (_, best) = prober
            .probe_after("4k3/8/4K3/4P3/8/8/8/8 w - - 0 1", "e6d6")
            .expect("Kd6");
        let good = crate::learn::endgames::judge_move(&kpk.to_wdl_dtz(), &best.to_wdl_dtz());
        assert!(!good.mistake);
        assert!(good.best);
    }

    #[test]
    fn missing_tables_give_an_install_prompt_not_a_fallback() {
        let dir = std::env::temp_dir().join(format!("ct-syzygy-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let err = match Prober::open(&dir) {
            Ok(_) => panic!("opening a missing tablebase folder must fail"),
            Err(e) => e,
        };
        assert!(err.contains("Settings > Endgames"));
        let err = match Prober::open(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))) {
            Ok(_) => panic!("a folder without tables must fail"),
            Err(e) => e,
        };
        assert!(err.contains("Settings > Endgames"));
    }

    #[test]
    fn wdl_outcomes_simplify_to_win_draw_loss() {
        assert_eq!(wdl_outcome(2), 1);
        assert_eq!(wdl_outcome(1), 1);
        assert_eq!(wdl_outcome(0), 0);
        assert_eq!(wdl_outcome(-1), -1);
        assert_eq!(wdl_outcome(-2), -1);
    }
}
