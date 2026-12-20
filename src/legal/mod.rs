//! Release-facing features: privacy and licence documents, credits, local
//! crash reporting and feedback, and app update checks.
//!
//! Chesstle has no telemetry or analytics endpoint. Every network-facing
//! feature here is explicit:
//! - crash reports are written locally; the app only opens a prefilled GitHub
//!   issue (and copies the report to the clipboard) when the user clicks the
//!   button after reviewing the text;
//! - the launch update check only reads a GitHub release tag and can be turned off;
//! - feedback opens an external page in the system browser and sends nothing itself.

pub mod crash;
pub mod credits;
pub mod markdown;
pub mod prefs;
pub mod ui;
pub mod update;

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::app::App;
use crate::jobs::Job;
use prefs::InstallPrefs;
use update::AppRelease;

/// Placeholder source code URL used until the release build supplies one.
pub const SOURCE_URL_PLACEHOLDER: &str = "https://github.com/OWNER/chesstle";
/// Placeholder feedback destination.
pub const FEEDBACK_URL_PLACEHOLDER: &str = "https://github.com/OWNER/chesstle/issues/new";
/// Placeholder GitHub new-issue URL for prefilled crash reports.
pub const ISSUES_URL_PLACEHOLDER: &str = "https://github.com/OWNER/chesstle/issues/new";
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

/// GitHub new-issue URL used to prefill crash reports. Configurable with
/// `CHESSTLE_ISSUES_URL` at build time or run time.
pub fn issues_url() -> String {
    configured(
        "CHESSTLE_ISSUES_URL",
        option_env!("CHESSTLE_ISSUES_URL").unwrap_or(ISSUES_URL_PLACEHOLDER),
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

pub fn issues_url_configured() -> bool {
    let url = issues_url();
    !url.is_empty() && !url.contains("OWNER") && url.starts_with("https://")
}

/// Operating system family and version string, short enough for a report.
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
    /// True while the crash overlay shows the report contents instead of the
    /// initial "Report this crash" offer.
    pub crash_review_open: bool,
    pub latest_update: Option<AppRelease>,
    pub update_job: Option<Job<Result<AppRelease, String>>>,
    pub update_error: Option<String>,
    pub update_status: Option<String>,
    update_auto_started: bool,
    pub feedback_open: bool,
}

impl Default for ReleaseState {
    fn default() -> Self {
        Self {
            prefs: InstallPrefs::default(),
            prefs_path: None,
            pending_crash: None,
            crash_review_open: false,
            latest_update: None,
            update_job: None,
            update_error: None,
            update_status: None,
            update_auto_started: false,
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

    /// State for headless tests: no preferences file, no crash file and no
    /// automatic update check, so no overlay or network activity interferes
    /// with existing tests.
    #[cfg(test)]
    pub fn for_tests() -> Self {
        Self {
            prefs: InstallPrefs {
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

    /// Leave the local crash file on disk and clear the overlay until the
    /// next launch.
    pub fn keep_crash_report(&mut self) {
        self.release.pending_crash = None;
        self.release.crash_review_open = false;
    }

    /// Discard the pending crash report and remove the local file.
    pub fn delete_crash_report(&mut self) {
        let Some(pending) = self.release.pending_crash.take() else {
            self.release.crash_review_open = false;
            return;
        };
        self.release.crash_review_open = false;
        let _ = self.io_job(move || -> Result<(), String> {
            if let Err(e) = crash::remove_crash_file(&pending.path) {
                tracing::warn!("could not delete crash report: {e}");
            }
            Ok(())
        });
    }

    /// Copy the pending crash report to the clipboard and open a prefilled
    /// GitHub new-issue page in the system browser. Nothing is sent by the
    /// app itself; the user submits the issue on GitHub. The local crash file
    /// is removed once the browser launch succeeds.
    pub fn open_crash_issue(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.release.pending_crash.clone() else {
            return;
        };
        ctx.copy_text(pending.report.clone());
        if !issues_url_configured() {
            self.toast(
                "The GitHub issues page is not configured in this build (set CHESSTLE_ISSUES_URL). The crash report was copied to your clipboard.",
                true,
            );
            return;
        }
        let Some(url) = crash::github_issue_url(&issues_url(), &pending.report) else {
            self.toast("Could not build a GitHub issue link for this report.", true);
            return;
        };
        if let Err(e) = crate::auth::open_browser(&url) {
            self.toast(
                format!("Could not open the browser: {e}. The report was copied to your clipboard."),
                true,
            );
            return;
        }
        self.toast(
            "Opening a prefilled GitHub issue. The crash report is also on your clipboard.",
            false,
        );
        let path = pending.path.clone();
        self.release.pending_crash = None;
        self.release.crash_review_open = false;
        let _ = self.io_job(move || -> Result<(), String> {
            if let Err(e) = crash::remove_crash_file(&path) {
                tracing::warn!("could not remove reported crash file: {e}");
            }
            Ok(())
        });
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

    /// Poll background release jobs and start the on-launch update check.
    /// All actual I/O happens in worker jobs.
    pub fn pump_release(&mut self) {
        self.poll_update();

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
        app.release.crash_review_open = true;
        app.keep_crash_report();
        assert!(app.release.pending_crash.is_none());
        assert!(!app.release.crash_review_open);
        assert!(path.exists(), "Keep must leave the local file in place");

        let pending = crash::load_pending_crash(&path).expect("reload pending crash");
        app.release.pending_crash = Some(pending);
        app.delete_crash_report();
        assert!(app.release.pending_crash.is_none());
        app.pump_release();
        assert!(!path.exists(), "Delete must remove the local crash file");
    }

    #[test]
    fn crash_issue_url_is_configurable_and_nothing_is_auto_sent() {
        let mut app = crate::app::test_support::test_app();
        let path = temp_release_file("crash-issue");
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
        app.release.pending_crash = crash::load_pending_crash(&path);
        app.release.crash_review_open = true;
        // There is no upload job or endpoint in the crash flow at all.
        let ctx = egui::Context::default();
        app.open_crash_issue(&ctx);
        if !issues_url_configured() {
            assert!(app.release.pending_crash.is_some());
            let copied = ctx.output_mut(|o| {
                o.commands.iter().find_map(|cmd| match cmd {
                    egui::OutputCommand::CopyText(text) => Some(text.clone()),
                    _ => None,
                })
            });
            assert!(copied.unwrap_or_default().contains("Message: boom"));
        }
        let _ = std::fs::remove_file(&path);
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
    fn utc_timestamp_has_expected_shape() {
        let stamp = utc_timestamp();
        assert_eq!(stamp.len(), 20);
        assert_eq!(stamp.as_bytes()[4], b'-');
        assert!(stamp.ends_with('Z'));
    }
}
