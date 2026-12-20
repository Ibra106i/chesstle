//! Application-side account state: starting browser flows, linking external
//! identities to local profiles, storing tokens in the credential store and
//! refreshing Clerk sessions without ever blocking local play.

use crate::app::{App, ProfileEvent, prepare_profile_switch};
use crate::auth::{AuthError, AuthOutcome, Provider, RefreshOutcome, flow, store};
use crate::data::Profile;

pub const CLERK_EMAIL_KEY: &str = "account.clerk.email";
pub const CLERK_NAME_KEY: &str = "account.clerk.name";
pub const CLERK_SUBJECT_KEY: &str = "account.clerk.subject";
pub const CLERK_EXPIRES_KEY: &str = "account.clerk.expires_at";
pub const CLERK_REFRESH_FAILED_KEY: &str = "account.clerk.refresh_failed";
pub const LICHESS_USER_KEY: &str = "account.lichess.username";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    Existing(i64),
    New,
}

/// A completed account link produced off the interface thread.
pub struct LinkDone {
    pub profiles: Vec<Profile>,
    pub event: Option<ProfileEvent>,
    pub switch_to: Option<i64>,
    pub storage: store::StorageKind,
    pub message: &'static str,
}

fn sanitize_profile_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let name: String = trimmed.chars().take(24).collect();
    if name.trim().is_empty() {
        "Player".to_string()
    } else {
        name
    }
}

impl App {
    /// Start Clerk OIDC sign-in in the system browser.
    pub fn begin_clerk_sign_in(&mut self, ctx: &egui::Context) {
        if self.auth.job.is_some() {
            return;
        }
        let Some(config) = crate::auth::ClerkConfig::from_env() else {
            let message = AuthError::Config.to_string();
            if self.active_profile == 0 {
                self.welcome.error = Some(message);
            } else {
                self.toast(message, true);
            }
            return;
        };
        self.auth.error = None;
        self.welcome.error = None;
        self.auth.waiting = true;
        self.auth.waiting_label = Some("Waiting for browser…".into());
        self.auth.job = Some(flow::start_clerk(config, ctx.clone()));
        ctx.request_repaint();
    }

    /// Start the Lichess OAuth PKCE flow for the active profile.
    pub fn begin_lichess_sign_in(&mut self, ctx: &egui::Context) {
        if self.auth.job.is_some() {
            return;
        }
        self.auth.error = None;
        self.auth.waiting = true;
        self.auth.waiting_label = Some("Waiting for browser…".into());
        self.auth.job = Some(flow::start_lichess(ctx.clone()));
        ctx.request_repaint();
    }

    pub fn cancel_auth(&mut self) {
        if let Some(job) = self.auth.job.take() {
            job.cancel();
        }
        self.auth.waiting = false;
        self.auth.waiting_label = None;
        self.auth.error = Some(AuthError::Cancelled.to_string());
        if self.active_profile == 0 {
            self.welcome.error = Some(AuthError::Cancelled.to_string());
        }
    }

    /// Poll the sign-in job once per frame. Results either finish linking or
    /// wait for the keep-or-create choice on the welcome screen.
    pub fn pump_auth(&mut self, ctx: &egui::Context) {
        let Some(job) = self.auth.job.as_mut() else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        let kind = job.kind;
        self.auth.job = None;
        self.auth.waiting = false;
        self.auth.waiting_label = None;
        match result {
            Ok(outcome) => match kind {
                flow::AuthJobKind::Clerk => self.on_clerk_outcome(outcome, ctx),
                flow::AuthJobKind::Lichess => self.on_lichess_outcome(outcome, ctx),
            },
            Err(err) => {
                let message = err.to_string();
                if self.active_profile == 0 {
                    self.auth.error = Some(message.clone());
                    self.welcome.error = Some(message);
                } else {
                    self.auth.error = Some(message.clone());
                    self.toast(message, true);
                }
            }
        }
        ctx.request_repaint();
    }

    fn on_clerk_outcome(&mut self, outcome: AuthOutcome, ctx: &egui::Context) {
        if self.active_profile != 0 {
            // Settings flow: link the active profile or create a new one, as
            // chosen before pressing the button.
            let target = if self.auth.create_new_on_sign_in {
                LinkTarget::New
            } else {
                LinkTarget::Existing(self.active_profile)
            };
            self.auth.create_new_on_sign_in = false;
            if let Err(e) = self.link_outcome(outcome, target, ctx) {
                self.auth.error = Some(e.clone());
                self.toast(e, true);
            }
        } else if self.profiles.is_empty() {
            if let Err(e) = self.link_outcome(outcome, LinkTarget::New, ctx) {
                self.auth.error = Some(e.clone());
                self.welcome.error = Some(e);
            }
        } else {
            // Welcome with existing local profiles: ask whether to keep one of
            // them or create a fresh profile. Nothing is uploaded either way.
            self.auth.pending = Some(outcome);
            self.auth.pending_from_welcome = true;
            self.auth.error = None;
            ctx.request_repaint();
        }
    }

    fn on_lichess_outcome(&mut self, outcome: AuthOutcome, ctx: &egui::Context) {
        if self.active_profile == 0 {
            return;
        }
        if let Err(e) = self.link_lichess_outcome(outcome, self.active_profile) {
            self.auth.error = Some(e.clone());
            self.toast(e, true);
        }
        ctx.request_repaint();
    }

    /// Complete a Clerk outcome by linking an existing profile or creating a
    /// new one. Tokens go only to the credential store; metadata (email, name,
    /// expiry) is non-secret and kept in settings.
    pub fn link_outcome(
        &mut self,
        outcome: AuthOutcome,
        target: LinkTarget,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let subject = outcome.subject.clone();
        let display = sanitize_profile_name(&outcome.display_name);
        let email = outcome.email.clone();
        let expires = outcome.expires_at;
        let stored = outcome.to_stored();
        let job = self.db_job(move |db| {
            // If this account is already linked to a local profile, reuse it
            // so signing in again continues the same games.
            let already = db
                .profile_by_linked_account(&subject)
                .map_err(|e| e.to_string())?;
            let target = match (target, already) {
                (LinkTarget::Existing(id), Some(existing)) if existing.id != id => {
                    LinkTarget::Existing(existing.id)
                }
                (LinkTarget::New, Some(existing)) => LinkTarget::Existing(existing.id),
                (other, _) => other,
            };
            let mut switch_to = None;
            let mut event = None;
            let (profile_id, profile_uuid, profiles) = match target {
                LinkTarget::Existing(id) => {
                    db.link_profile_account(id, &subject)
                        .map_err(|e| e.to_string())?;
                    let profiles = db.profiles().map_err(|e| e.to_string())?;
                    let uuid = profiles
                        .iter()
                        .find(|p| p.id == id)
                        .map(|p| p.uuid.clone())
                        .ok_or_else(|| "Profile not found".to_string())?;
                    switch_to = Some(id);
                    (id, uuid, profiles)
                }
                LinkTarget::New => {
                    let id = db
                        .create_profile(&display, "Knight")
                        .map_err(|e| e.to_string())?;
                    db.link_profile_account(id, &subject)
                        .map_err(|e| e.to_string())?;
                    let profiles = db.profiles().map_err(|e| e.to_string())?;
                    let uuid = profiles
                        .iter()
                        .find(|p| p.id == id)
                        .map(|p| p.uuid.clone())
                        .ok_or_else(|| "Profile not found".to_string())?;
                    let (name, data) = prepare_profile_switch(db, id)?;
                    event = Some(ProfileEvent::Created {
                        id,
                        name,
                        profiles: profiles.clone(),
                        data,
                    });
                    (id, uuid, profiles)
                }
            };

            if let Some(email) = &email {
                db.set_setting(profile_id, CLERK_EMAIL_KEY, email)
                    .map_err(|e| e.to_string())?;
            }
            db.set_setting(profile_id, CLERK_NAME_KEY, &display)
                .map_err(|e| e.to_string())?;
            db.set_setting(profile_id, CLERK_SUBJECT_KEY, &subject)
                .map_err(|e| e.to_string())?;
            db.set_setting(profile_id, CLERK_EXPIRES_KEY, &expires.to_string())
                .map_err(|e| e.to_string())?;
            db.set_setting(profile_id, CLERK_REFRESH_FAILED_KEY, "0")
                .map_err(|e| e.to_string())?;

            let storage = store::save_tokens(&profile_uuid, &stored).map_err(|e| e.to_string())?;
            Ok(LinkDone {
                profiles,
                event,
                switch_to,
                storage,
                message: "Signed in",
            })
        });
        self.finish_link_job(job, ctx)
    }

    fn link_lichess_outcome(
        &mut self,
        outcome: AuthOutcome,
        profile_id: i64,
    ) -> Result<(), String> {
        let username = outcome.subject.clone();
        let stored = outcome.to_stored();
        let job = self.db_job(move |db| {
            let profiles_before = db.profiles().map_err(|e| e.to_string())?;
            let profile = profiles_before
                .iter()
                .find(|p| p.id == profile_id)
                .cloned()
                .ok_or_else(|| "Profile not found".to_string())?;
            db.set_setting(profile_id, LICHESS_USER_KEY, &username)
                .map_err(|e| e.to_string())?;
            // Identity link like Clerk, kept in the profile record when it is
            // not already linked to a Clerk subject.
            if profile.linked_account_id.is_none() {
                db.link_profile_account(profile_id, &username)
                    .map_err(|e| e.to_string())?;
            }
            let storage = store::save_tokens(&profile.uuid, &stored).map_err(|e| e.to_string())?;
            // Clear any legacy plaintext setting so tokens exist only in the
            // credential store (or owner-only fallback file).
            let _ = db.set_setting(profile_id, crate::ui::screens::accounts::TOKEN_KEY, "");
            let profiles = db.profiles().map_err(|e| e.to_string())?;
            Ok(LinkDone {
                profiles,
                event: None,
                switch_to: None,
                storage,
                message: "Lichess account connected",
            })
        });
        self.finish_link_job(job, &egui::Context::default())
    }

    fn finish_link_job(
        &mut self,
        job: crate::jobs::Job<Result<LinkDone, String>>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.auth_link_job = Some(job);
        self.poll_auth_link(ctx)
    }

    /// Poll a background account-link job once; returns the immediate result
    /// when the job has already finished (in-memory test apps).
    pub fn poll_auth_link(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let Some(job) = self.auth_link_job.as_mut() else {
            return Ok(());
        };
        let Some(result) = job.poll() else {
            return Ok(());
        };
        self.auth_link_job = None;
        match result {
            Ok(done) => {
                self.finish_link(done, ctx);
                Ok(())
            }
            Err(e) => {
                self.auth.error = Some(e.clone());
                if self.active_profile == 0 {
                    self.welcome.error = Some(e.clone());
                }
                if self.active_profile != 0 {
                    self.toast(e.clone(), true);
                }
                Err(e)
            }
        }
    }

    pub fn pump_auth_link(&mut self, ctx: &egui::Context) {
        let _ = self.poll_auth_link(ctx);
    }

    fn finish_link(&mut self, done: LinkDone, ctx: &egui::Context) {
        self.note_storage_kind(done.storage);
        self.profiles = done.profiles;
        if let Some(event) = done.event {
            let _ = self.apply_profile_event(event, ctx);
        } else if let Some(id) = done.switch_to
            && self.active_profile != id
        {
            self.switch_profile(id, ctx);
        }
        self.auth.pending = None;
        self.auth.pending_from_welcome = false;
        self.auth.expired_prompt = false;
        self.auth.error = None;
        self.welcome.error = None;
        if self.active_profile != 0 {
            self.toast(done.message, false);
        }
    }

    fn note_storage_kind(&mut self, kind: store::StorageKind) {
        if kind == store::StorageKind::FallbackFile && !self.auth.fallback_noticed {
            self.auth.fallback_noticed = true;
            self.toast(
                "System credential storage is unavailable. Sign-in tokens are kept in an owner-only file in the app data folder.",
                false,
            );
        }
    }

    /// Sign out of Clerk on a profile: revoke the refresh token when possible,
    /// then delete local tokens and non-secret metadata. The local profile and
    /// its games stay untouched.
    pub fn sign_out_clerk(&mut self, profile_id: i64) {
        let Some(profile) = self.profiles.iter().find(|p| p.id == profile_id).cloned() else {
            return;
        };
        let uuid = profile.uuid.clone();
        let config = crate::auth::ClerkConfig::from_env();
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == profile_id) {
            p.linked_account_id = None;
        }
        self.spawn_db_bg(move |db| {
            if let Ok(Some(tokens)) = store::load_tokens(Provider::Clerk, &uuid)
                && let Some(cfg) = config
            {
                if let Some(refresh) = tokens.refresh_token.clone() {
                    let c = cfg.clone();
                    let _ = std::thread::Builder::new()
                        .name("ct-revoke".into())
                        .spawn(move || flow::revoke_clerk_token(&c, &refresh, true));
                }
                let access = tokens.access_token.clone();
                let _ = std::thread::Builder::new()
                    .name("ct-revoke".into())
                    .spawn(move || flow::revoke_clerk_token(&cfg, &access, false));
            }
            let _ = store::delete_tokens(Provider::Clerk, &uuid);
            let _ = db.unlink_profile_account(profile_id);
            for key in [
                CLERK_EMAIL_KEY,
                CLERK_NAME_KEY,
                CLERK_SUBJECT_KEY,
                CLERK_EXPIRES_KEY,
                CLERK_REFRESH_FAILED_KEY,
            ] {
                let _ = db.set_setting(profile_id, key, "");
            }
        });
        self.auth.expired_prompt = false;
        self.auth.pending = None;
        self.auth.error = None;
        self.toast("Signed out", false);
    }

    /// Disconnect Lichess: revoke the token at lichess.org and delete it
    /// locally. Games already imported are kept.
    pub fn disconnect_lichess(&mut self, profile_id: i64) {
        let Some(profile) = self.profiles.iter().find(|p| p.id == profile_id).cloned() else {
            return;
        };
        let uuid = profile.uuid.clone();
        let subjects: Vec<String> = self
            .profiles
            .iter()
            .filter(|p| p.id == profile_id)
            .filter_map(|p| p.linked_account_id.clone())
            .collect();
        self.spawn_db_bg(move |db| {
            if let Ok(Some(tokens)) = store::load_tokens(Provider::Lichess, &uuid) {
                let access = tokens.access_token.clone();
                let _ = std::thread::Builder::new()
                    .name("ct-revoke".into())
                    .spawn(move || {
                        let _ = flow::revoke_lichess_token(&access);
                    });
            }
            let _ = store::delete_tokens(Provider::Lichess, &uuid);
            let _ = db.set_setting(profile_id, LICHESS_USER_KEY, "");
            let _ = db.set_setting(profile_id, crate::ui::screens::accounts::TOKEN_KEY, "");
            // Unlink the identity only when it is not a Clerk subject.
            let clerk_subject = db.get_setting(profile_id, CLERK_SUBJECT_KEY).ok().flatten();
            if let Some(linked) = subjects.first()
                && clerk_subject.as_deref() != Some(linked.as_str())
            {
                let _ = db.unlink_profile_account(profile_id);
            }
        });
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == profile_id) {
            p.linked_account_id = None;
        }
        self.auth.error = None;
        self.toast("Lichess disconnected", false);
    }

    /// Access token for Lichess imports. Uses the credential store first and
    /// falls back to a legacy plaintext setting for older profiles.
    pub fn lichess_access_token(&self, profile_id: i64) -> Option<String> {
        if let Some(profile) = self.profiles.iter().find(|p| p.id == profile_id)
            && let Ok(Some(tokens)) = store::load_tokens(Provider::Lichess, &profile.uuid)
        {
            return Some(tokens.access_token);
        }
        self.db
            .get_setting(profile_id, crate::ui::screens::accounts::TOKEN_KEY)
            .ok()
            .flatten()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
    }

    /// Refresh the active profile's Clerk token when it is close to expiry.
    /// Failures fall back to the local profile and ask the player to sign in
    /// again; play is never blocked.
    pub fn maybe_refresh_clerk(&mut self, ctx: &egui::Context) {
        if self.auth.refresh_in_flight || self.auth_link_job.is_some() {
            return;
        }
        if let Some(last) = self.auth.last_refresh_check
            && last.elapsed() < std::time::Duration::from_secs(60)
        {
            return;
        }
        let Some(profile) = self.active_profile().cloned() else {
            return;
        };
        self.auth.last_refresh_check = Some(std::time::Instant::now());
        let Some(config) = crate::auth::ClerkConfig::from_env() else {
            return;
        };
        self.auth.refresh_in_flight = true;
        self.auth.refresh_profile = profile.id;
        let uuid = profile.uuid.clone();
        let ctx2 = ctx.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("ct-auth-refresh".into())
            .spawn(move || {
                let outcome = match store::load_tokens(Provider::Clerk, &uuid) {
                    Ok(Some(tokens)) => {
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0);
                        if !tokens.expires_soon(now) {
                            RefreshOutcome::Unchanged
                        } else if tokens.refresh_token.is_none() {
                            RefreshOutcome::Failed
                        } else {
                            match flow::refresh_clerk(&config, &tokens) {
                                Ok(next) => match store::save_tokens(&uuid, &next) {
                                    Ok(_) => RefreshOutcome::Refreshed(next),
                                    Err(_) => RefreshOutcome::Failed,
                                },
                                Err(_) => RefreshOutcome::Failed,
                            }
                        }
                    }
                    _ => RefreshOutcome::Unchanged,
                };
                let _ = tx.send(outcome);
                ctx2.request_repaint();
            });
        self.auth.refresh_job = Some(crate::jobs::Job::pending(rx));
    }

    /// Poll any in-flight Clerk refresh.
    pub fn pump_clerk_refresh(&mut self) {
        let Some(job) = self.auth.refresh_job.as_mut() else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        self.auth.refresh_job = None;
        self.auth.refresh_in_flight = false;
        let profile_id = self.auth.refresh_profile;
        match result {
            RefreshOutcome::Refreshed(tokens) => {
                let expires = tokens.expires_at.to_string();
                self.spawn_db_bg(move |db| {
                    let _ = db.set_setting(profile_id, CLERK_EXPIRES_KEY, &expires);
                    let _ = db.set_setting(profile_id, CLERK_REFRESH_FAILED_KEY, "0");
                });
                self.auth.expired_prompt = false;
                self.auth.error = None;
            }
            RefreshOutcome::Failed => {
                self.spawn_db_bg(move |db| {
                    let _ = db.set_setting(profile_id, CLERK_REFRESH_FAILED_KEY, "1");
                });
                self.auth.expired_prompt = true;
            }
            RefreshOutcome::Unchanged => {}
        }
    }

    /// Create a profile from the welcome screen with a validated guest name.
    pub fn create_welcome_profile(&mut self, name: &str, ctx: &egui::Context) {
        if self.profile_busy {
            return;
        }
        self.welcome.error = None;
        match self.create_named_profile(name, ctx) {
            Ok(()) => {}
            Err(e) => self.welcome.error = Some(format!("Could not create profile: {e}")),
        }
    }

    /// Remove a profile from the welcome screen. Allowed even for the last
    /// local profile, since the welcome screen can create or sign in again.
    pub fn remove_welcome_profile(&mut self, id: i64, ctx: &egui::Context) {
        if self.profile_busy {
            return;
        }
        if let Some(profile) = self.profiles.iter().find(|p| p.id == id).cloned() {
            let uuid = profile.uuid.clone();
            let _ = store::delete_tokens(Provider::Clerk, &uuid);
            let _ = store::delete_tokens(Provider::Lichess, &uuid);
        }
        self.spawn_db_bg(move |db| {
            let _ = db.remove_profile(id);
        });
        self.profiles.retain(|p| p.id != id);
        self.welcome.stage = crate::ui::screens::welcome::WelcomeStage::Choice;
        self.welcome.error = None;
        if self.active_profile == id {
            self.active_profile = 0;
            self.clear_active_profile_marker();
        }
        self.toast("Profile removed", false);
        ctx.request_repaint();
    }

    /// Pick which local profile to link a pending Clerk outcome to from the
    /// welcome screen, or create a fresh local profile.
    pub fn finish_pending_clerk(&mut self, target: LinkTarget, ctx: &egui::Context) {
        let Some(outcome) = self.auth.pending.take() else {
            return;
        };
        self.auth.pending_from_welcome = false;
        if let Err(e) = self.link_outcome(outcome, target, ctx) {
            self.auth.error = Some(e.clone());
            self.welcome.error = Some(e);
        }
    }
}
