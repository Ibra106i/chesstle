//! Local crash report capture.
//!
//! A panic writes a plain-text report to the app data directory. Nothing is
//! uploaded automatically: the next launch offers to report the crash, shows
//! the full text in the app first, and only opens a prefilled GitHub issue in
//! the browser (and copies the report to the clipboard) when the user clicks
//! **Open GitHub issue**. The report contains the app version, OS, panic
//! message and backtrace; the home directory is replaced with `~` and the
//! working directory and account name are scrubbed.

use std::path::{Path, PathBuf};

/// File name inside the app data directory.
pub const CRASH_FILE_NAME: &str = "crash-report.txt";

/// A crash report waiting for the user's decision on the next launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingCrash {
    pub path: PathBuf,
    pub crash_id: String,
    pub timestamp: String,
    /// Full text shown in the overlay and copied/attached to the issue.
    pub report: String,
}

/// Install the global panic hook. Call once before starting eframe.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let path = default_crash_path();
        let _ = write_panic_report(info, &path);
        previous(info);
    }));
}

/// Where a real launch writes the crash file: the same per-user data
/// directory as the database.
pub fn default_crash_path() -> PathBuf {
    crate::app::data_dir().join(CRASH_FILE_NAME)
}

/// Build the report text from explicit pieces. Kept pure so tests can check
/// the format and that no user paths leak.
#[allow(clippy::too_many_arguments)]
pub fn build_report(
    crash_id: &str,
    timestamp: &str,
    app_version: &str,
    os: &str,
    os_version: &str,
    message: &str,
    location: Option<&str>,
    backtrace: &str,
) -> String {
    let mut out = String::new();
    out.push_str("Chesstle crash report\n");
    out.push_str("This file was written locally after a crash and is not sent automatically.\n");
    out.push_str(&format!("Crash ID: {crash_id}\n"));
    out.push_str(&format!("Timestamp: {timestamp}\n"));
    out.push_str(&format!("App version: {app_version}\n"));
    out.push_str(&format!("OS: {os}\n"));
    out.push_str(&format!("OS version: {os_version}\n"));
    out.push_str(&format!("Message: {}\n", single_line(message)));
    if let Some(location) = location {
        out.push_str(&format!("Location: {}\n", single_line(location)));
    }
    out.push_str("Backtrace:\n");
    let clean = sanitize_private(backtrace);
    out.push_str(clean.trim_end());
    out.push('\n');
    out
}

fn single_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

/// Remove home/cwd paths and the OS user name from text that may include
/// stack paths. The home directory becomes `~`; the app never adds
/// environment variables or profile data.
pub fn sanitize_private(text: &str) -> String {
    let mut out = text.to_string();
    let mut replacements: Vec<(String, &'static str)> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        let cwd = cwd.to_string_lossy().to_string();
        if cwd.len() > 1 {
            replacements.push((cwd, "<cwd>"));
        }
    }
    for var in ["HOME", "USERPROFILE"] {
        if let Ok(home) = std::env::var(var) {
            let home = home.trim().to_string();
            if home.len() > 1 {
                replacements.push((home, "~"));
            }
        }
    }
    // Longest first so the home directory wins over a prefix of it.
    replacements.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
    for (needle, replacement) in replacements {
        out = out.replace(&needle, replacement);
    }
    for var in ["USER", "USERNAME"] {
        if let Ok(user) = std::env::var(var) {
            let user = user.trim();
            if user.len() >= 3 {
                out = out.replace(user, "<user>");
            }
        }
    }
    out
}

fn panic_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

/// Write the crash report for a panic. Any failure is ignored: the hook must
/// never panic itself.
pub fn write_panic_report(
    info: &std::panic::PanicHookInfo<'_>,
    path: &Path,
) -> std::io::Result<()> {
    let (os, os_version) = super::os_info();
    let message = panic_message(info);
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
    let backtrace = std::backtrace::Backtrace::force_capture().to_string();
    let crash_id = uuid::Uuid::new_v4().to_string();
    let timestamp = super::utc_timestamp();
    let report = build_report(
        &crash_id,
        &timestamp,
        crate::version::STAMP,
        &os,
        &os_version,
        &message,
        location.as_deref(),
        &backtrace,
    );
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    crate::data::safety::write_atomic(path, report.as_bytes())
        .map_err(|e| std::io::Error::other(format!("{e:#}")))
}

/// Read a local crash report if one exists. Called off the interface thread
/// during startup.
pub fn load_pending_crash(path: &Path) -> Option<PendingCrash> {
    crate::ui_thread_guard!("read crash report");
    let report = std::fs::read_to_string(path).ok()?;
    if report.trim().is_empty() {
        return None;
    }
    let crash_id = field(&report, "Crash ID: ").unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let timestamp = field(&report, "Timestamp: ").unwrap_or_else(super::utc_timestamp);
    Some(PendingCrash {
        path: path.to_path_buf(),
        crash_id,
        timestamp,
        report,
    })
}

fn field(report: &str, prefix: &str) -> Option<String> {
    report.lines().find_map(|line| {
        line.strip_prefix(prefix)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    })
}

/// Build a prefilled GitHub new-issue URL from a crash report. The URL is
/// capped because GitHub rejects very long request URLs; an oversized report is
/// truncated with a clear marker (the full text is also copied to the
/// clipboard by the UI).
pub fn github_issue_url(base: &str, report: &str) -> Option<String> {
    let base = base.trim();
    if base.is_empty() {
        return None;
    }
    let separator = if base.contains('?') { '&' } else { '?' };
    let prefix = format!("{base}{separator}title={}&body=", url_encode("Chesstle crash report"));
    let mut body = String::from("```\n");
    body.push_str(report.trim_end());
    body.push_str("\n```\n");
    let budget = MAX_ISSUE_URL_LEN.saturating_sub(prefix.len());
    let mut encoded = String::new();
    let suffix = url_encode("\n[report truncated for URL length]\n```\n");
    let room = budget.saturating_sub(suffix.len());
    let mut truncated = false;
    for ch in body.chars() {
        let piece = url_encode(&ch.to_string());
        if encoded.len() + piece.len() > room {
            truncated = true;
            break;
        }
        encoded.push_str(&piece);
    }
    if truncated {
        encoded.push_str(&suffix);
    }
    Some(format!("{prefix}{encoded}"))
}

/// Keep the whole new-issue URL comfortably under common 8 KiB limits.
pub const MAX_ISSUE_URL_LEN: usize = 7600;

fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

/// Remove the local crash file. Called from Delete or after the user opens
/// the prefilled GitHub issue.
pub fn remove_crash_file(path: &Path) -> std::io::Result<()> {
    crate::ui_thread_guard!("delete crash report");
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_contains_required_fields_and_no_user_paths() {
        let home = std::env::var("HOME").unwrap_or_default();
        let backtrace = format!("at {home}/secret/project/src/main.rs:10\nat /usr/lib/libfoo.so");
        let report = build_report(
            "a6d0e6c4-1e52-4f2c-8c0a-6b1d7e1f9a44",
            "2026-12-20T17:40:00Z",
            "0.1.0+abc1234",
            "linux",
            "6.8.0",
            "assertion failed",
            Some("src/main.rs:10:5"),
            &backtrace,
        );
        assert!(report.contains("Crash ID: a6d0e6c4-1e52-4f2c-8c0a-6b1d7e1f9a44"));
        assert!(report.contains("App version: 0.1.0+abc1234"));
        assert!(report.contains("OS: linux"));
        assert!(report.contains("Message: assertion failed"));
        assert!(report.contains("Backtrace:"));
        if !home.is_empty() {
            assert!(!report.contains(&home), "home path leaked: {report}");
            assert!(report.contains("~"), "home path should become ~: {report}");
        }
    }

    #[test]
    fn github_issue_url_prefills_title_body_and_caps_length() {
        let url = github_issue_url("https://github.com/example/chesstle/issues/new", "Message: boom\n")
            .expect("url");
        assert!(url.starts_with("https://github.com/example/chesstle/issues/new?title=Chesstle%20crash%20report&body="));
        assert!(url.contains("Message%3A%20boom"));
        let with_query = github_issue_url("https://example.test/issues/new?labels=crash", "x").unwrap();
        assert!(with_query.contains("?labels=crash&title="));
        let huge = "a".repeat(20_000);
        let capped = github_issue_url("https://example.test/issues/new", &huge).unwrap();
        assert!(capped.len() <= MAX_ISSUE_URL_LEN, "url was {} bytes", capped.len());
        assert!(capped.contains("truncated"));
        assert!(github_issue_url("   ", "x").is_none());
    }

    #[test]
    fn load_and_remove_round_trip() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("ct-crash-{}-{nanos}.txt", std::process::id()));
        let report = build_report(
            "11111111-2222-4333-8444-555555555555",
            "2026-12-20T17:40:00Z",
            "0.1.0",
            "linux",
            "test",
            "boom",
            None,
            "frame",
        );
        crate::data::safety::write_atomic(&path, report.as_bytes()).unwrap();
        let pending = load_pending_crash(&path).expect("pending crash");
        assert_eq!(pending.crash_id, "11111111-2222-4333-8444-555555555555");
        assert_eq!(pending.timestamp, "2026-12-20T17:40:00Z");
        assert!(pending.report.contains("Message: boom"));
        remove_crash_file(&path).unwrap();
        assert!(load_pending_crash(&path).is_none());
    }
}
