//! Section 4: local data safety flows on the app side — startup recovery,
//! backup restore, profile export/import and deleting the active profile.

use std::path::PathBuf;

use tracing::warn;

use crate::app::{App, prepare_profile_switch};
use crate::auth::{Provider, store};
use crate::data::Db;
use crate::data::Profile;
use crate::ui::screens::recovery::RecoveryUi;

/// Outcome of an off-thread profile export or import.
pub enum DataOutcome {
    Exported(PathBuf),
    Imported { id: i64, name: String },
}

/// Settings > Data state.
#[derive(Default)]
pub struct DataUi {
    pub job: Option<crate::jobs::Job<Result<DataOutcome, String>>>,
    pub busy: Option<&'static str>,
    pub message: Option<String>,
    pub error: Option<String>,
    /// Reload the profile list after an import.
    pub profiles_job: Option<crate::jobs::Job<Result<Vec<Profile>, String>>>,
    /// Typed confirmation for deleting the active profile.
    pub delete_prompt: bool,
    pub delete_text: String,
}

impl App {
    /// Start restoring the newest automatic backup. The live connection is
    /// dropped first so the worker can replace the database file safely.
    pub fn begin_restore_backup(&mut self, ctx: &egui::Context) {
        if self.recovery.restore_job.is_some() {
            return;
        }
        let Some(backup) = self.recovery.latest.clone() else {
            self.recovery.error = Some("No automatic backup is available yet.".into());
            return;
        };
        let db_path = self.db_path.clone();
        self.recovery.error = None;
        {
            let _suspend = crate::ui_thread::suspend_ui_thread();
            match Db::open_in_memory() {
                Ok(placeholder) => self.db = placeholder,
                Err(e) => {
                    self.recovery.error = Some(format!("Could not prepare recovery: {e}"));
                    return;
                }
            }
        }
        let job = self.io_job(move || {
            crate::data::safety::restore_backup(&backup, &db_path).map_err(|e| e.to_string())
        });
        self.recovery.restore_job = Some(job);
        ctx.request_repaint();
    }

    /// Continue using the database even though its integrity check failed.
    pub fn dismiss_recovery(&mut self) {
        self.recovery.issue = None;
        self.recovery.latest = None;
        self.recovery.allow_continue = false;
        self.recovery.error = None;
    }

    /// Poll the recovery restore once per frame.
    pub fn pump_recovery(&mut self, ctx: &egui::Context) {
        let Some(job) = self.recovery.restore_job.as_mut() else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        self.recovery.restore_job = None;
        match result {
            Ok(()) => {
                if let Err(e) = self.reopen_after_restore(ctx) {
                    self.recovery.error = Some(e);
                }
            }
            Err(e) => self.recovery.error = Some(format!("Could not restore the backup: {e}")),
        }
        ctx.request_repaint();
    }

    fn reopen_after_restore(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let _suspend = crate::ui_thread::suspend_ui_thread();
        let mut db = Db::open(&self.db_path)
            .map_err(|e| format!("The database could not be opened after restoring: {e}"))?;
        let profiles = db.profiles().map_err(|e| e.to_string())?;
        if profiles.is_empty() {
            self.db = db;
            self.profiles.clear();
            self.active_profile = 0;
            self.dismiss_recovery();
            return Ok(());
        }
        let marked = crate::app::read_active_profile(&profiles);
        let id = if marked != 0 {
            marked
        } else if profiles.iter().any(|p| p.id == self.active_profile) {
            self.active_profile
        } else {
            profiles[0].id
        };
        let (name, data) = prepare_profile_switch(&mut db, id)?;
        self.db = db;
        self.profiles = profiles;
        self.apply_profile_switch(id, data, ctx);
        self.persist_active_profile(id);
        self.dismiss_recovery();
        self.toast(format!("Restored backup for {name}"), false);
        Ok(())
    }

    /// Export the active profile to a single JSON file (PGN games + settings).
    pub fn export_profile(&mut self, path: PathBuf, ctx: &egui::Context) {
        if self.data.job.is_some() {
            return;
        }
        self.data.error = None;
        self.data.message = None;
        let profile = self.active_profile;
        self.data.busy = Some("Exporting profile…");
        let job = self.db_job(move |db| {
            let export = db
                .export_profile(profile)
                .map_err(|e| format!("Could not export the profile: {e}"))?;
            let json = serde_json::to_string_pretty(&export)
                .map_err(|e| format!("Could not encode the export: {e}"))?;
            crate::data::safety::write_atomic(&path, json.as_bytes())
                .map_err(|e| format!("Could not write the export: {e}"))?;
            Ok(DataOutcome::Exported(path))
        });
        self.data.job = Some(job);
        ctx.request_repaint();
    }

    /// Import a profile export file as a new local profile, leaving the
    /// active profile and every other profile untouched.
    pub fn import_profile(&mut self, path: PathBuf, ctx: &egui::Context) {
        if self.data.job.is_some() {
            return;
        }
        self.data.error = None;
        self.data.message = None;
        self.data.busy = Some("Importing profile…");
        let job = self.db_job(move |db| {
            let json = std::fs::read_to_string(&path)
                .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
            let id = db.import_profile(&json).map_err(|e| e.to_string())?;
            let name = db
                .profiles()
                .ok()
                .and_then(|list| list.into_iter().find(|p| p.id == id))
                .map(|p| p.name)
                .unwrap_or_else(|| "Imported profile".into());
            Ok(DataOutcome::Imported { id, name })
        });
        self.data.job = Some(job);
        ctx.request_repaint();
    }

    /// Poll export/import jobs and reload the profile list afterwards.
    pub fn pump_data_jobs(&mut self, _ctx: &egui::Context) {
        if let Some(job) = self.data.job.as_mut()
            && let Some(result) = job.poll()
        {
            self.data.job = None;
            self.data.busy = None;
            match result {
                Ok(DataOutcome::Exported(path)) => {
                    self.data.message = Some(format!("Profile exported to {}", path.display()));
                    self.toast("Profile exported", false);
                }
                Ok(DataOutcome::Imported { id, name }) => {
                    self.data.message = Some(format!("Imported profile “{name}”"));
                    self.toast(format!("Imported profile {name}"), false);
                    let job = self.db_job(move |db| db.profiles().map_err(|e| e.to_string()));
                    self.data.profiles_job = Some(job);
                    let _ = id;
                }
                Err(e) => {
                    self.data.error = Some(e.clone());
                    self.toast(e, true);
                }
            }
        }
        if let Some(job) = self.data.profiles_job.as_mut()
            && let Some(result) = job.poll()
        {
            self.data.profiles_job = None;
            match result {
                Ok(profiles) => self.profiles = profiles,
                Err(e) => {
                    self.data.error = Some(e.clone());
                    self.toast(e, true);
                }
            }
        }
    }

    /// Delete the active profile and all of its local data. Other profiles
    /// are left untouched. The app returns to the welcome screen.
    pub fn delete_active_profile(&mut self, ctx: &egui::Context) {
        let Some(profile) = self.active_profile().cloned() else {
            return;
        };
        let id = profile.id;
        let uuid = profile.uuid.clone();
        let _ = store::delete_tokens(Provider::Clerk, &uuid);
        let _ = store::delete_tokens(Provider::Lichess, &uuid);
        self.spawn_db_bg(move |db| {
            if let Err(e) = db.remove_profile(id) {
                warn!("could not delete profile: {e}");
            }
        });
        self.profiles.retain(|p| p.id != id);
        self.active_profile = 0;
        self.clear_active_profile_marker();
        self.data.delete_prompt = false;
        self.data.delete_text.clear();
        self.data.message = None;
        self.data.error = None;
        self.data.busy = None;
        self.route = crate::app::Route::Home;
        self.live = None;
        self.review = None;
        self.opponent = None;
        self.calibration = None;
        self.builder = None;
        self.setup = None;
        self.engine.stop(crate::engine::EngineRole::Coach);
        self.auth.pending = None;
        self.auth.expired_prompt = false;
        self.auth.error = None;
        self.welcome = crate::ui::screens::welcome::WelcomeUi::default();
        self.toast("Local profile data deleted", false);
        ctx.request_repaint();
    }

    pub fn clear_active_profile_marker(&self) {
        if self.db_path == std::path::Path::new(":memory:") {
            return;
        }
        let _ = std::fs::remove_file(crate::app::active_profile_path());
    }
}

/// Open the database at startup, checking integrity and taking the daily
/// backup on success. On failure a safe in-memory placeholder is returned so
/// the recovery overlay can be shown instead of crashing.
pub(crate) fn open_startup_db(db_path: &std::path::Path) -> anyhow::Result<(Db, RecoveryUi)> {
    match Db::open(db_path) {
        Ok(db) => {
            let mut recovery = RecoveryUi::default();
            match db.integrity_ok() {
                Ok(true) => {
                    if let Err(e) = db.ensure_daily_backup(db_path) {
                        warn!("could not write the daily backup: {e}");
                    }
                }
                Ok(false) => {
                    recovery.issue = Some(
                        "The local database failed its integrity check and may be damaged.".into(),
                    );
                    recovery.latest = crate::data::safety::latest_backup(db_path);
                    recovery.allow_continue = true;
                }
                Err(e) => {
                    recovery.issue = Some(format!("The local database could not be checked: {e}"));
                    recovery.latest = crate::data::safety::latest_backup(db_path);
                    recovery.allow_continue = true;
                }
            }
            Ok((db, recovery))
        }
        Err(e) => {
            warn!("could not open database: {e}");
            let db = Db::open_in_memory()?;
            let recovery = RecoveryUi {
                issue: Some(format!("The local database could not be opened: {e}")),
                latest: crate::data::safety::latest_backup(db_path),
                ..Default::default()
            };
            Ok((db, recovery))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "ct-app-data-{label}-{}-{nanos}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn corrupt_database_opens_into_recovery_state_with_placeholder() {
        let dir = temp_dir("corrupt");
        let path = dir.join("chess-trainer.sqlite");
        std::fs::write(&path, b"this is not a sqlite database, not even close").unwrap();
        let (db, recovery) = open_startup_db(&path).expect("placeholder db");
        assert!(recovery.issue.is_some());
        assert!(recovery.latest.is_none());
        // The in-memory placeholder is usable so the overlay can draw safely.
        assert!(db.profiles().is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn healthy_database_takes_daily_backup_without_recovery() {
        let dir = temp_dir("healthy");
        let path = dir.join("chess-trainer.sqlite");
        drop(Db::open(&path).unwrap());
        let (_db, recovery) = open_startup_db(&path).expect("open db");
        assert!(recovery.issue.is_none());
        assert!(!recovery.allow_continue);
        assert_eq!(crate::data::safety::list_backups(&path).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
