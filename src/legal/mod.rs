//! Release-facing features: privacy and licence documents, credits, opt-in
//! telemetry and crash reports, feedback and app update checks.
//!
//! Everything network-facing here is disabled or off by default:
//! - the daily usage ping requires explicit opt-in and a configured endpoint;
//! - a crash report is only uploaded after the user reviews it and presses Send;
//! - the launch update check only reads a GitHub release tag and can be turned off;
//! - feedback opens an external page in the system browser and sends nothing itself.

pub mod crash;
pub mod credits;
pub mod markdown;
pub mod prefs;
pub mod telemetry;
pub mod ui;
pub mod update;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::app::App;
use crate::jobs::Job;
use prefs::InstallPrefs;
use telemetry::{CrashPayload, TelemetryCounts, TelemetryPayload};
use update::AppRelease;

/// Placeholder source code URL used until the release build supplies one.
pub const SOURCE_URL_PLACEHOLDER: &str = "https://github.com/OWNER/chesstle";
/// Placeholder feedback destination.
pub const FEEDBACK_URL_PLACEHOLDER: &str = "https://github.com/OWNER/chesstle/issues/new";
/// Placeholder GitHub Releases latest feed.
pub const UPDATE_FEED_PLACEHOLDER: &str =
    "https://api.github.com/repos/OWNER/chesstle/releases/latest";

pub const CONTACT_EMAIL_PLACEHOLDER: &str = "[contact email to be filled in]";
#[cfg_attr(not(test), allow(dead_code))]
pub const EFFECTIVE_DATE_PLACEHOLDER: &str = "[effective date to be filled in]";
const SOURCE_URL_DOC_PLACEHOLDER: &str = "[source code URL to be filled in]";

fn configured(name: &str, build_time: &str) -> String {
    match std::env::var(name) {
        Ok(value) => value,
        Err(_) => build_time.to_string(),
    }
}

/// Repository URL for this build. Set `CHESSTLE_SOURCE_URL` at build time or
/// in the environment at run time.
pub fn source_url() -> String {
    configured(
        "CHESSTLE_SOURCE_URL",
        option_env!("CHESSTLE_SOURCE_URL").unwrap_or(SOURCE_URL_PLACEHOLDER),
    )
    .trim()
    .to_string()
}

/// Where the feedback button opens in the system browser. A form URL or a
/// community invite both work. Set `CHESSTLE_FEEDBACK_URL`.
pub fn feedback_url() -> String {
    configured(
        "CHESSTLE_FEEDBACK_URL",
        option_env!("CHESSTLE_FEEDBACK_URL").unwrap_or(FEEDBACK_URL_PLACEHOLDER),
    )
    .trim()
    .to_string()
}

/// GitHub Releases latest endpoint for app update checks. Optional override:
/// `CHESSTLE_UPDATE_FEED_URL`.
pub fn update_feed_url() -> String {
    configured(
        "CHESSTLE_UPDATE_FEED_URL",
        option_env!("CHESSTLE_UPDATE_FEED_URL").unwrap_or(UPDATE_FEED_PLACEHOLDER),
    )
    .trim()
    .to_string()
}

/// Telemetry insert endpoint. Empty means disabled (the default).
pub fn telemetry_url() -> String {
    configured(
        "CHESSTLE_TELEMETRY_URL",
        option_env!("CHESSTLE_TELEMETRY_URL").unwrap_or(""),
    )
    .trim()
    .to_string()
}

/// Optional separate crash-report endpoint; falls back to the telemetry
/// endpoint when unset.
pub fn crash_url() -> String {
    configured(
        "CHESSTLE_CRASH_URL",
        option_env!("CHESSTLE_CRASH_URL").unwrap_or(""),
    )
    .trim()
    .to_string()
}

pub fn crash_endpoint() -> String {
    let crash = crash_url();
    if crash.is_empty() {
        telemetry_url()
    } else {
        crash
    }
}

/// Optional API key sent with telemetry/crash uploads (for example a Supabase
/// publishable/anon key on an insert-only table). Never required for a custom
/// Worker endpoint.
pub fn telemetry_api_key() -> String {
    configured(
        "CHESSTLE_TELEMETRY_API_KEY",
        option_env!("CHESSTLE_TELEMETRY_API_KEY").unwrap_or(""),
    )
    .trim()
    .to_string()
}

/// Contact address shown in the draft documents and the feedback dialog.
pub fn contact_email() -> String {
    configured(
        "CHESSTLE_CONTACT_EMAIL",
        option_env!("CHESSTLE_CONTACT_EMAIL").unwrap_or(CONTACT_EMAIL_PLACEHOLDER),
    )
    .trim()
    .to_string()
}

pub fn source_url_configured() -> bool {
    let url = source_url();
    !url.is_empty() && !url.contains("OWNER") && url.starts_with("https://")
}

pub fn feedback_url_configured() -> bool {
    let url = feedback_url();
    !url.is_empty() && !url.contains("OWNER")
}

pub fn update_feed_configured() -> bool {
    let url = update_feed_url();
    !url.is_empty() && !url.contains("OWNER") && url.starts_with("https://")
}

pub fn telemetry_enabled_in_build() -> bool {
    let url = telemetry_url();
    url.starts_with("https://")
}

/// Operating system family and version string, short enough for a ping.
pub fn os_info() -> (String, String) {
    let family = std::env::consts::OS.to_string();
    let version = sysinfo::System::long_os_version()
        .ok()
        .or_else(|| sysinfo::System::os_version().ok())
        .or_else(|| sysinfo::System::kernel_version().ok())
        .unwrap_or_default();
    (family, version)
}

fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Current UTC day as `YYYY-MM-DD`.
pub fn utc_today() -> String {
    let days = (unix_secs() / 86_400) as i64;
    let (year, month, day) = crate::data::civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Current UTC timestamp as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn utc_timestamp() -> String {
    let secs = unix_secs();
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (year, month, day) = crate::data::civil_from_days(days);
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// One embedded legal or licence text shown in the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocId {
    Privacy,
    Terms,
    Credits,
    License,
    StockfishLicense,
    StockfishAuthors,
    OfLicense,
    LichessNotice,
}

impl DocId {
    pub const ALL: [DocId; 8] = [
        DocId::Privacy,
        DocId::Terms,
        DocId::Credits,
        DocId::License,
        DocId::StockfishLicense,
        DocId::StockfishAuthors,
        DocId::OfLicense,
        DocId::LichessNotice,
    ];

    pub const LICENSES: [DocId; 5] = [
        DocId::License,
        DocId::StockfishLicense,
        DocId::StockfishAuthors,
        DocId::OfLicense,
        DocId::LichessNotice,
    ];

    pub fn file(self) -> &'static str {
        match self {
            DocId::Privacy => "PRIVACY.md",
            DocId::Terms => "TERMS.md",
            DocId::Credits => "CREDITS.md",
            DocId::License => "LICENSE",
            DocId::StockfishLicense => "Copying.txt",
            DocId::StockfishAuthors => "AUTHORS",
            DocId::OfLicense => "OFL-1.1.txt",
            DocId::LichessNotice => "COPYING.md",
        }
    }

    pub fn path(self) -> &'static str {
        match self {
            DocId::Privacy => "docs/PRIVACY.md",
            DocId::Terms => "docs/TERMS.md",
            DocId::Credits => "docs/CREDITS.md",
            DocId::License => "LICENSE",
            DocId::StockfishLicense => "assets/engine/linux-x86-64/Copying.txt",
            DocId::StockfishAuthors => "assets/engine/linux-x86-64/AUTHORS",
            DocId::OfLicense => "assets/fonts/licenses/OFL-1.1.txt",
            DocId::LichessNotice => "assets/lichess/COPYING.md",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            DocId::Privacy => "Privacy Notice",
            DocId::Terms => "Terms of Use",
            DocId::Credits => "Credits and licences",
            DocId::License => "GNU GPL v3.0",
            DocId::StockfishLicense => "Stockfish licence (GPLv3)",
            DocId::StockfishAuthors => "Stockfish AUTHORS",
            DocId::OfLicense => "SIL Open Font License 1.1",
            DocId::LichessNotice => "Lichess lila notice",
        }
    }

    /// Raw embedded text before placeholder substitution.
    pub fn raw(self) -> &'static str {
        match self {
            DocId::Privacy => include_str!("../../docs/PRIVACY.md"),
            DocId::Terms => include_str!("../../docs/TERMS.md"),
            DocId::Credits => include_str!("../../docs/CREDITS.md"),
            DocId::License => include_str!("../../LICENSE"),
            DocId::StockfishLicense => {
                include_str!("../../assets/engine/linux-x86-64/Copying.txt")
            }
            DocId::StockfishAuthors => {
                include_str!("../../assets/engine/linux-x86-64/AUTHORS")
            }
            DocId::OfLicense => include_str!("../../assets/fonts/licenses/OFL-1.1.txt"),
            DocId::LichessNotice => include_str!("../../assets/lichess/COPYING.md"),
        }
    }

    /// Embedded text with the configured contact email and source URL filled in.
    pub fn text(self) -> String {
        self.raw()
            .replace(SOURCE_URL_PLACEHOLDER, &source_url())
            .replace(SOURCE_URL_DOC_PLACEHOLDER, &source_url())
            .replace(CONTACT_EMAIL_PLACEHOLDER, &contact_email())
    }

    pub fn is_plain_licence(self) -> bool {
        matches!(
            self,
            DocId::License
                | DocId::StockfishLicense
                | DocId::StockfishAuthors
                | DocId::OfLicense
                | DocId::LichessNotice
        )
    }
}

/// Look up an embedded document by its repository file name, used by the
/// welcome screen as a fallback when no `docs/` folder sits beside the app.
pub fn doc_for_file(name: &str) -> Option<DocId> {
    let lower = name.trim().to_ascii_lowercase();
    DocId::ALL.into_iter().find(|doc| {
        doc.file().eq_ignore_ascii_case(&lower)
            || doc
                .path()
                .rsplit('/')
                .next()
                .is_some_and(|last| last.eq_ignore_ascii_case(&lower))
    })
}

/// Short diagnostic text for feedback messages. Contains only the app version
/// and operating system; no paths, profile names or account data.
pub fn feedback_diagnostic() -> String {
    let (os, version) = os_info();
    format!(
        "Chesstle {}\nOS: {} {}\n",
        crate::version::STAMP,
        os,
        version.trim()
    )
}

/// Install-level release state held by the app.
pub struct ReleaseState {
    pub prefs: InstallPrefs,
    pub prefs_path: Option<PathBuf>,
    pub pending_crash: Option<crash::PendingCrash>,
    pub crash_job: Option<Job<Result<(), String>>>,
    pub crash_error: Option<String>,
    pub latest_update: Option<AppRelease>,
    pub update_job: Option<Job<Result<AppRelease, String>>>,
    pub update_error: Option<String>,
    pub update_status: Option<String>,
    update_auto_started: bool,
    telemetry_counts_job: Option<Job<Result<TelemetryCounts, String>>>,
    telemetry_post_job: Option<Job<Result<(), String>>>,
    telemetry_day: Option<String>,
    telemetry_cancel: Arc<AtomicBool>,
    pub feedback_open: bool,
}

impl Default for ReleaseState {
    fn default() -> Self {
        Self {
            prefs: InstallPrefs::default(),
            prefs_path: None,
            pending_crash: None,
            crash_job: None,
            crash_error: None,
            latest_update: None,
            update_job: None,
            update_error: None,
            update_status: None,
            update_auto_started: false,
            telemetry_counts_job: None,
            telemetry_post_job: None,
            telemetry_day: None,
            telemetry_cancel: Arc::new(AtomicBool::new(false)),
            feedback_open: false,
        }
    }
}

impl ReleaseState {
    /// State loaded from disk at startup.
    pub fn new(
        prefs: InstallPrefs,
        prefs_path: Option<PathBuf>,
        pending_crash: Option<crash::PendingCrash>,
    ) -> Self {
        Self {
            prefs,
            prefs_path,
            pending_crash,
            ..Self::default()
        }
    }

    /// State for headless tests: consent already declined, no preferences file,
    /// no crash file and no automatic update check, so no overlay or network
    /// activity interferes with existing tests.
    #[cfg(test)]
    pub fn for_tests() -> Self {
        Self {
            prefs: InstallPrefs {
                consent: Some(false),
                update_check_on_launch: false,
                ..InstallPrefs::default()
            },
            update_auto_started: true,
            ..Self::default()
        }
    }

    /// True when the update banner may be shown for the latest release.
    pub fn show_update_banner(&self) -> bool {
        let Some(release) = self.latest_update.as_ref() else {
            return false;
        };
        release.version() != crate::version::STAMP
            && update::is_newer(&release.version(), env!("CARGO_PKG_VERSION"))
            && self.prefs.dismissed_update_version.as_deref() != Some(release.tag.as_str())
    }
}

impl App {
    /// Persist release preferences on the ordered writer worker. In-memory
    /// test apps without a preferences path do nothing.
    pub fn save_release_prefs(&mut self) {
        let Some(path) = self.release.prefs_path.clone() else {
            return;
        };
        let prefs = self.release.prefs.clone();
        if self.db_path == std::path::Path::new(":memory:") {
            let _suspend = crate::ui_thread::suspend_ui_thread();
            if let Err(e) = prefs.save(&path) {
                tracing::warn!("could not save release preferences: {e}");
            }
            return;
        }
        self.writer.spawn(move || {
            if let Err(e) = prefs.save(&path) {
                tracing::warn!("could not save release preferences: {e}");
            }
        });
    }

    fn ensure_install_id(&mut self) -> String {
        if let Some(id) = self.release.prefs.install_id.clone() {
            return id;
        }
        let id = uuid::Uuid::new_v4().to_string();
        self.release.prefs.install_id = Some(id.clone());
        self.save_release_prefs();
        id
    }

    /// Record the user's choice from the consent dialog or Settings > Privacy.
    pub fn set_telemetry_consent(&mut self, on: bool) {
        self.release.prefs.consent = Some(on);
        if on {
            self.release
                .telemetry_cancel
                .store(false, Ordering::Relaxed);
            if self.release.prefs.install_id.is_none() {
                self.release.prefs.install_id = Some(uuid::Uuid::new_v4().to_string());
            }
        } else {
            // Opting out removes the local install identifier and cancels any
            // ping not yet uploaded. The aggregate counts stay local.
            self.release.prefs.install_id = None;
            self.release.telemetry_cancel.store(true, Ordering::Relaxed);
            self.release.telemetry_counts_job = None;
            self.release.telemetry_post_job = None;
            self.release.telemetry_day = None;
        }
        self.save_release_prefs();
    }

    /// Start at most one anonymous ping per UTC day when consent is enabled
    /// and an endpoint is configured. Called from the off-UI release pump.
    pub fn maybe_start_telemetry(&mut self) {
        if self.release.prefs.consent != Some(true) {
            return;
        }
        if !telemetry_enabled_in_build() {
            return;
        }
        if self.release.telemetry_counts_job.is_some()
            || self.release.telemetry_post_job.is_some()
            || self.release.telemetry_day.is_some()
        {
            return;
        }
        let today = utc_today();
        if self.release.prefs.last_ping_day.as_deref() == Some(today.as_str())
            || self.release.prefs.last_ping_attempt_day.as_deref() == Some(today.as_str())
        {
            return;
        }
        self.release.prefs.last_ping_attempt_day = Some(today.clone());
        if self.release.prefs.install_id.is_none() {
            self.release.prefs.install_id = Some(uuid::Uuid::new_v4().to_string());
        }
        self.save_release_prefs();
        self.release
            .telemetry_cancel
            .store(false, Ordering::Relaxed);
        self.release.telemetry_day = Some(today);
        self.release.telemetry_counts_job = Some(self.db_job(|db| {
            let (games_played, reviews_run) = db
                .aggregate_telemetry_counts()
                .map_err(|e| format!("{e:#}"))?;
            Ok(TelemetryCounts {
                games_played,
                reviews_run,
            })
        }));
    }

    fn poll_telemetry(&mut self) {
        if let Some(mut job) = self.release.telemetry_counts_job.take() {
            match job.poll() {
                Some(Ok(counts)) => {
                    if self.release.prefs.consent == Some(true) {
                        let Some(install_id) = self.release.prefs.install_id.clone() else {
                            self.release.telemetry_day = None;
                            return;
                        };
                        let day = self.release.telemetry_day.clone().unwrap_or_else(utc_today);
                        let (os, os_version) = os_info();
                        let payload =
                            TelemetryPayload::new(install_id, os, os_version, counts, day.clone());
                        let body = payload.to_json();
                        let url = telemetry_url();
                        let key = telemetry_api_key();
                        let cancel = Arc::clone(&self.release.telemetry_cancel);
                        self.release.telemetry_post_job = Some(self.io_job(move || {
                            if cancel.load(Ordering::Relaxed) {
                                return Err("cancelled".to_string());
                            }
                            telemetry::post_json(&url, &key, &body)
                        }));
                    } else {
                        self.release.telemetry_day = None;
                    }
                }
                Some(Err(e)) => {
                    tracing::warn!("could not read aggregate usage counts: {e}");
                    self.release.telemetry_day = None;
                }
                None => self.release.telemetry_counts_job = Some(job),
            }
        }
        if let Some(mut job) = self.release.telemetry_post_job.take() {
            match job.poll() {
                Some(Ok(())) => {
                    if self.release.prefs.consent == Some(true) {
                        let day = self.release.telemetry_day.take();
                        self.release.prefs.last_ping_day = day;
                        self.save_release_prefs();
                    } else {
                        self.release.telemetry_day = None;
                    }
                }
                Some(Err(e)) => {
                    if self.release.prefs.consent == Some(true) && e != "cancelled" {
                        tracing::warn!("anonymous usage ping was not delivered: {e}");
                    }
                    self.release.telemetry_day = None;
                }
                None => self.release.telemetry_post_job = Some(job),
            }
        }
    }

    /// Check GitHub Releases for a newer app version. Never downloads or
    /// installs anything; only the latest tag and release page link are read.
    pub fn start_update_check(&mut self, manual: bool) {
        if self.release.update_job.is_some() {
            return;
        }
        if !update_feed_configured() {
            if manual {
                self.release.update_error = None;
                self.release.update_status = Some(
                    "Update checks are not configured in this build (set CHESSTLE_UPDATE_FEED_URL)."
                        .into(),
                );
            }
            return;
        }
        if manual {
            self.release.update_error = None;
            self.release.update_status = None;
        }
        let url = update_feed_url();
        self.release.update_job = Some(self.io_job(move || update::fetch_latest_release(&url)));
    }

    fn poll_update(&mut self) {
        if let Some(mut job) = self.release.update_job.take() {
            match job.poll() {
                Some(Ok(release)) => {
                    let current = env!("CARGO_PKG_VERSION");
                    if update::is_newer(&release.version(), current) {
                        self.release.update_status =
                            Some(format!("Update available: Chesstle {}", release.version()));
                        self.release.latest_update = Some(release);
                    } else {
                        self.release.update_status =
                            Some(format!("Chesstle {current} is up to date."));
                        self.release.latest_update = None;
                    }
                    self.release.update_error = None;
                }
                Some(Err(e)) => {
                    self.release.update_error = Some(e);
                    self.release.update_status = None;
                }
                None => self.release.update_job = Some(job),
            }
        }
    }

    /// Hide the update banner for a release tag until a newer one appears.
    pub fn dismiss_update(&mut self, tag: &str) {
        self.release.prefs.dismissed_update_version = Some(tag.to_string());
        self.save_release_prefs();
    }

    /// Upload the pending crash report once after the user pressed Send. The
    /// local file is removed after a successful upload.
    pub fn send_crash_report(&mut self) {
        if self.release.crash_job.is_some() {
            return;
        }
        let Some(pending) = self.release.pending_crash.clone() else {
            return;
        };
        let endpoint = crash_endpoint();
        if endpoint.is_empty() || !endpoint.starts_with("https://") {
            self.release.crash_error =
                Some("No crash report endpoint is configured in this build.".into());
            return;
        }
        let (os, os_version) = os_info();
        let payload = CrashPayload {
            install_id: self.ensure_install_id(),
            app_version: crate::version::STAMP.to_string(),
            os,
            os_version,
            crash_id: pending.crash_id.clone(),
            timestamp: pending.timestamp.clone(),
            report: pending.report.clone(),
        };
        let body = payload.to_json();
        let key = telemetry_api_key();
        let path = pending.path.clone();
        self.release.crash_error = None;
        self.release.crash_job = Some(self.io_job(move || {
            telemetry::post_json(&endpoint, &key, &body)?;
            if let Err(e) = crash::remove_crash_file(&path) {
                tracing::warn!("crash report uploaded but local file remains: {e}");
            }
            Ok(())
        }));
    }

    /// Leave the crash file on disk and ask again on the next launch.
    pub fn keep_crash_report(&mut self) {
        if self.release.crash_job.is_some() {
            return;
        }
        self.release.pending_crash = None;
        self.release.crash_error = None;
    }

    /// Discard the pending crash report without sending it.
    pub fn delete_crash_report(&mut self) {
        if self.release.crash_job.is_some() {
            return;
        }
        let Some(pending) = self.release.pending_crash.take() else {
            return;
        };
        self.release.crash_error = None;
        let _ = self.io_job(move || {
            if let Err(e) = crash::remove_crash_file(&pending.path) {
                tracing::warn!("could not delete crash report: {e}");
            }
        });
    }

    fn poll_crash(&mut self) {
        if let Some(mut job) = self.release.crash_job.take() {
            match job.poll() {
                Some(Ok(())) => {
                    self.release.pending_crash = None;
                    self.release.crash_error = None;
                }
                Some(Err(e)) => {
                    self.release.crash_error = Some(e);
                }
                None => self.release.crash_job = Some(job),
            }
        }
    }

    /// Open the feedback page in the system browser. Placeholder or empty
    /// URLs are reported instead of launching an invalid address.
    pub fn open_external_url(&mut self, url: &str, label: &str) {
        let url = url.trim();
        if url.is_empty() || url.contains("OWNER") {
            self.toast(
                format!("{label} is not configured in this build yet."),
                true,
            );
            return;
        }
        if let Err(e) = crate::auth::open_browser(url) {
            self.toast(format!("Could not open the system browser: {e}"), true);
        }
    }

    pub fn open_feedback_page(&mut self) {
        let url = feedback_url();
        if !feedback_url_configured() {
            self.toast(
                "Feedback destination is not configured in this build yet (set CHESSTLE_FEEDBACK_URL).",
                true,
            );
            return;
        }
        self.open_external_url(&url, "Feedback page");
    }

    pub fn open_feedback_dialog(&mut self) {
        self.release.feedback_open = true;
    }

    /// Poll background release jobs and start the daily opt-in ping and
    /// on-launch update check. All actual I/O happens in worker jobs.
    pub fn pump_release(&mut self) {
        self.poll_crash();
        self.poll_update();
        self.poll_telemetry();

        #[cfg(feature = "capture-tool")]
        let capture_active = crate::capture::is_active();
        #[cfg(not(feature = "capture-tool"))]
        let capture_active = false;
        let suppress = capture_active
            || self.shot.is_some()
            || std::env::var_os("CT_SHOT_DIR").is_some()
            || std::env::var_os("CT_SHOT_DEMO").is_some();
        if suppress {
            return;
        }

        if !self.release.update_auto_started {
            self.release.update_auto_started = true;
            if self.release.prefs.update_check_on_launch {
                self.start_update_check(false);
            }
        }
        if self.active_profile().is_some() && self.release.prefs.consent == Some(true) {
            self.maybe_start_telemetry();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_legal_docs_are_drafts_and_present() {
        for doc in [DocId::Privacy, DocId::Terms] {
            let text = doc.text();
            assert!(
                text.contains("DRAFT"),
                "{} must be marked DRAFT",
                doc.file()
            );
            assert!(text.contains(EFFECTIVE_DATE_PLACEHOLDER));
        }
        let credits = DocId::Credits.text();
        assert!(credits.contains("Stockfish"));
        assert!(credits.contains("GPLv3"));
        for doc in DocId::LICENSES {
            assert!(
                doc.raw().len() > 500,
                "{} should contain the full licence text",
                doc.path()
            );
        }
        assert!(DocId::License.raw().contains("GNU GENERAL PUBLIC LICENSE"));
        assert!(DocId::License.raw().contains("Version 3"));
    }

    #[test]
    fn doc_lookup_by_file_name_matches_welcome_pages() {
        assert_eq!(doc_for_file("PRIVACY.md"), Some(DocId::Privacy));
        assert_eq!(doc_for_file("TERMS.md"), Some(DocId::Terms));
        assert_eq!(doc_for_file("CREDITS.md"), Some(DocId::Credits));
        assert_eq!(doc_for_file("COPYING.md"), Some(DocId::LichessNotice));
        assert_eq!(doc_for_file("unknown.md"), None);
    }

    #[test]
    fn placeholders_are_replaced_with_configured_values() {
        let text = DocId::Terms.raw();
        assert!(text.contains(SOURCE_URL_DOC_PLACEHOLDER));
        assert!(text.contains(CONTACT_EMAIL_PLACEHOLDER));
        let rendered = DocId::Terms.text();
        assert!(!rendered.contains(SOURCE_URL_DOC_PLACEHOLDER));
        // Until a contact address is configured the placeholder stays visible
        // so the draft is never mistaken for a finished legal notice.
        if contact_email() == CONTACT_EMAIL_PLACEHOLDER {
            assert!(rendered.contains(CONTACT_EMAIL_PLACEHOLDER));
        } else {
            assert!(!rendered.contains(CONTACT_EMAIL_PLACEHOLDER));
            assert!(rendered.contains(&contact_email()));
        }
    }

    #[test]
    fn diagnostic_has_version_and_os_only() {
        let diag = feedback_diagnostic();
        assert!(diag.starts_with("Chesstle "));
        assert!(diag.contains(&format!("OS: {}", std::env::consts::OS)));
        assert!(diag.contains("OS:"));
    }

    fn temp_release_file(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "ct-legal-{label}-{}-{nanos}.txt",
            std::process::id()
        ))
    }

    #[test]
    fn consent_toggle_creates_and_clears_install_id_and_keeps_daily_markers() {
        let mut app = crate::app::test_support::test_app();
        // Tests always start opted out.
        assert_eq!(app.release.prefs.consent, Some(false));
        assert!(app.release.prefs.install_id.is_none());

        app.set_telemetry_consent(true);
        assert_eq!(app.release.prefs.consent, Some(true));
        let install_id = app.release.prefs.install_id.clone().expect("install id");
        assert!(uuid::Uuid::parse_str(&install_id).is_ok());

        app.release.prefs.last_ping_day = Some("2026-12-19".into());
        app.release.prefs.last_ping_attempt_day = Some("2026-12-20".into());
        app.set_telemetry_consent(false);
        assert_eq!(app.release.prefs.consent, Some(false));
        assert!(app.release.prefs.install_id.is_none());
        assert_eq!(
            app.release.prefs.last_ping_day.as_deref(),
            Some("2026-12-19")
        );
        assert_eq!(
            app.release.prefs.last_ping_attempt_day.as_deref(),
            Some("2026-12-20")
        );

        // With no endpoint configured there is no network attempt at all.
        if !telemetry_enabled_in_build() {
            let mut fresh = crate::app::test_support::test_app();
            fresh.release.prefs.consent = Some(true);
            fresh.release.prefs.install_id = Some(uuid::Uuid::new_v4().to_string());
            fresh.maybe_start_telemetry();
            assert!(fresh.release.prefs.last_ping_attempt_day.is_none());
            assert!(fresh.release.telemetry_counts_job.is_none());
            assert!(fresh.release.telemetry_post_job.is_none());
        }
    }

    #[test]
    fn aggregate_counts_cover_all_profiles_and_only_leave_as_numbers() {
        let mut app = crate::app::test_support::test_app();
        let first = app.active_profile;
        let second = app.db.create_profile("Second", "Pawn").unwrap();
        let game = crate::data::NewGame {
            white: "Alice",
            black: "Bob",
            white_elo: None,
            black_elo: None,
            result: "1-0",
            time_control: Some("600+0"),
            eco: Some("C20"),
            opening: Some("King's Pawn"),
            played_at: 0,
            pgn: "1. e4 e5 1-0",
            time_class: Some("blitz"),
            player_colour: Some("white"),
        };
        let first_game = app.db.save_game(first, &game).unwrap();
        app.db.save_game(second, &game).unwrap();
        let review = crate::data::ReviewInput {
            engine_name: "Stockfish",
            engine_version: "19",
            nnue: None,
            settings_hash: "test",
            accuracy_white: Some(82.5),
            accuracy_black: Some(77.0),
            depth: Some(10),
            thresholds: None,
            accuracy_config: None,
            moves: Vec::new(),
        };
        app.db.save_review(first, first_game, &review).unwrap();
        assert_eq!(app.db.aggregate_telemetry_counts().unwrap(), (2, 1));
    }

    #[test]
    fn crash_report_keep_and_delete_handle_the_local_file() {
        let mut app = crate::app::test_support::test_app();
        let path = temp_release_file("crash");
        let report = crash::build_report(
            "11111111-2222-4333-8444-555555555555",
            "2026-12-20T17:40:00Z",
            "0.1.0",
            "linux",
            "test",
            "boom",
            None,
            "frame",
        );
        std::fs::write(&path, &report).unwrap();
        let pending = crash::load_pending_crash(&path).expect("pending crash");

        app.release.pending_crash = Some(pending);
        app.keep_crash_report();
        assert!(app.release.pending_crash.is_none());
        assert!(path.exists(), "Keep must leave the local file in place");

        let pending = crash::load_pending_crash(&path).expect("reload pending crash");
        app.release.pending_crash = Some(pending);
        app.delete_crash_report();
        assert!(app.release.pending_crash.is_none());
        app.pump_release();
        assert!(!path.exists(), "Delete must remove the local crash file");
    }

    #[test]
    fn crash_send_without_endpoint_reports_instead_of_uploading() {
        if !crash_endpoint().starts_with("https://") {
            let mut app = crate::app::test_support::test_app();
            let path = temp_release_file("crash-send");
            std::fs::write(&path, "Chesstle crash report\nMessage: boom\n").unwrap();
            app.release.pending_crash = crash::load_pending_crash(&path);
            app.send_crash_report();
            assert!(app.release.crash_job.is_none());
            assert!(app.release.crash_error.is_some());
            assert!(app.release.pending_crash.is_some());
            let _ = std::fs::remove_file(&path);
        }
    }

    #[test]
    fn update_banner_newer_only_and_dismissible() {
        let mut app = crate::app::test_support::test_app();
        app.release.prefs.dismissed_update_version = None;
        app.release.latest_update = Some(AppRelease {
            tag: "v9.9.9".into(),
            html_url: "https://example.test/releases/v9.9.9".into(),
        });
        assert!(app.release.show_update_banner());
        app.dismiss_update("v9.9.9");
        assert!(!app.release.show_update_banner());

        app.release.latest_update = Some(AppRelease {
            tag: "v0.0.1".into(),
            html_url: String::new(),
        });
        assert!(!app.release.show_update_banner());
    }

    #[test]
    fn manual_update_check_with_placeholder_feed_explains_itself() {
        if !update_feed_configured() {
            let mut app = crate::app::test_support::test_app();
            app.start_update_check(true);
            assert!(app.release.update_job.is_none());
            let status = app.release.update_status.as_deref().unwrap_or_default();
            assert!(status.contains("not configured"), "status was {status:?}");
        }
    }

    #[test]
    fn utc_helpers_have_expected_shapes() {
        let today = utc_today();
        assert_eq!(today.len(), 10);
        assert_eq!(today.as_bytes()[4], b'-');
        let stamp = utc_timestamp();
        assert_eq!(stamp.len(), 20);
        assert!(stamp.ends_with('Z'));
    }
}
