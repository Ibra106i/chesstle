//! Install-level release preferences stored in `release.json` beside the
//! database. They are deliberately separate from per-profile settings: the
//! telemetry choice, random install id and update preferences belong to the
//! installation, not to a profile or account.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tracing::warn;

/// The file name beside `chess-trainer.sqlite`.
pub const RELEASE_PREFS_FILE: &str = "release.json";

fn default_true() -> bool {
    true
}

/// Preferences that survive profile switches and deletions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallPrefs {
    /// `None` means the first-run consent dialog has not been answered yet.
    #[serde(default)]
    pub consent: Option<bool>,
    /// Random local UUID, only created when the user opts in to the ping (or
    /// sends a crash report). Never tied to an account.
    #[serde(default)]
    pub install_id: Option<String>,
    /// Last UTC day (YYYY-MM-DD) whose ping was delivered successfully.
    #[serde(default)]
    pub last_ping_day: Option<String>,
    /// Last UTC day a ping was attempted, so at most one attempt is made per
    /// day even when the network is down.
    #[serde(default)]
    pub last_ping_attempt_day: Option<String>,
    /// Automatic update check on launch; on by default, can be switched off.
    #[serde(default = "default_true")]
    pub update_check_on_launch: bool,
    /// Release tag the user dismissed from the update banner.
    #[serde(default)]
    pub dismissed_update_version: Option<String>,
}

impl Default for InstallPrefs {
    fn default() -> Self {
        Self {
            consent: None,
            install_id: None,
            last_ping_day: None,
            last_ping_attempt_day: None,
            update_check_on_launch: true,
            dismissed_update_version: None,
        }
    }
}

impl InstallPrefs {
    /// Preferred preferences file beside the database. In-memory test
    /// databases have no file.
    pub fn path_for(db_path: &Path) -> Option<PathBuf> {
        if db_path == Path::new(":memory:") {
            return None;
        }
        db_path
            .parent()
            .map(|dir| dir.join(RELEASE_PREFS_FILE))
            .or_else(|| Some(PathBuf::from(RELEASE_PREFS_FILE)))
    }

    /// Read the preferences file. Missing or unreadable files fall back to
    /// defaults without touching the file on disk.
    pub fn load(path: &Path) -> Self {
        crate::ui_thread_guard!("read release preferences");
        match std::fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<Self>(&text) {
                Ok(prefs) => prefs,
                Err(e) => {
                    warn!("could not parse {}: {e}; using defaults", path.display());
                    Self::default()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                warn!("could not read {}: {e}; using defaults", path.display());
                Self::default()
            }
        }
    }

    /// Write the preferences atomically. Called from the ordered writer
    /// worker, never from the interface thread.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        crate::ui_thread_guard!("write release preferences");
        let json = serde_json::to_vec_pretty(self)
            .map_err(|e| std::io::Error::other(format!("could not encode preferences: {e}")))?;
        crate::data::safety::write_atomic(path, &json)
            .map_err(|e| std::io::Error::other(format!("{e:#}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "ct-release-prefs-{label}-{}-{nanos}.json",
            std::process::id()
        ))
    }

    #[test]
    fn defaults_are_off_for_consent_and_on_for_update_checks() {
        let prefs = InstallPrefs::default();
        assert_eq!(prefs.consent, None);
        assert!(prefs.install_id.is_none());
        assert!(prefs.update_check_on_launch);
    }

    #[test]
    fn round_trip_and_missing_file_defaults() {
        let path = temp_path("roundtrip");
        let missing = InstallPrefs::load(&path);
        assert_eq!(missing, InstallPrefs::default());

        let prefs = InstallPrefs {
            consent: Some(true),
            install_id: Some("b3f1c0e2-9c74-4a55-9f7e-2d1a8c6e4b10".into()),
            last_ping_day: Some("2026-12-20".into()),
            last_ping_attempt_day: Some("2026-12-20".into()),
            update_check_on_launch: false,
            dismissed_update_version: Some("v0.2.0".into()),
        };
        prefs.save(&path).unwrap();
        assert_eq!(InstallPrefs::load(&path), prefs);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn memory_database_has_no_preferences_path() {
        assert!(InstallPrefs::path_for(Path::new(":memory:")).is_none());
        assert_eq!(
            InstallPrefs::path_for(Path::new("/tmp/foo/chess-trainer.sqlite")),
            Some(PathBuf::from("/tmp/foo/release.json"))
        );
    }
}
