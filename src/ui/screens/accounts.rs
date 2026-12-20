//! Screen 5: Accounts & Import.
//!
//! Four sections, in the reference's order: linked accounts, the importer's
//! filters, the sync history, and the Lichess token. Everything on the screen
//! is real state: an account row exists because a row exists in
//! `linked_accounts`, a history row because a sync actually ran, and a count
//! because games were actually stored.
//!
//! The import itself runs on a worker thread (see [`crate::import::worker`]),
//! so this screen never blocks: it shows what the importer is doing and offers
//! Cancel while it does. Games already stored are kept if it is cancelled.
//!
//! The filters are the same [`ImportFilters`] the review queue is built from,
//! and they persist per profile, so the answer to "which games do I want to
//! study" is asked once.

use egui::{FontId, RichText, vec2};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::data::library::LinkedAccount;
use crate::data::{format_date, parse_date};
use crate::import::lichess::StreamFormat;
use crate::import::sync::AccountTarget;
use crate::import::worker::{SyncJob, SyncRequest};
use crate::import::{ImportFilters, Platform, PlayerResult, TimeClass, validate_username};
use crate::jobs::Job;
use crate::ui::widgets::{self, ButtonKind};

/// The Lichess token, stored per profile and never written to a log or a run.
pub const TOKEN_KEY: &str = "lichess.token";
/// The filters, as JSON, so the importer and the queue agree after a restart.
pub const FILTERS_KEY: &str = "import.filters";
/// Which Lichess export to read: NDJSON carries more per game, PGN is the
/// fallback the same endpoint offers.
pub const FORMAT_KEY: &str = "lichess.format";

/// Screen-local state, kept on the app so a route change does not lose typing.
#[derive(Default)]
pub struct AccountsUi {
    /// 0 = Chess.com, 1 = Lichess.
    pub platform: usize,
    pub username: String,
    pub error: Option<String>,
    /// Account id awaiting a second click before it is removed.
    pub confirm_unlink: Option<i64>,
    pub token: String,
    pub token_seeded: bool,
    pub filters: ImportFilters,
    /// Which Lichess export the importer should read.
    pub format: StreamFormat,
    pub seeded: bool,
    pub since_text: String,
    pub until_text: String,
    pub min_elo_text: String,
    pub max_elo_text: String,
    pub max_games_text: String,
    pub opening_text: String,
    pub notice: Option<String>,
    /// Saved filters/format/token loaded on a worker (DB + JSON parse).
    seed_job: Option<Job<Result<SeedData, String>>>,
    /// The one blocking action in flight (link, unlink, token, filters, queue).
    action_job: Option<Job<Result<AccountsDone, String>>>,
    action_kind: Option<ActionKind>,
    busy: Option<String>,
}

#[derive(Clone, Copy)]
enum ActionKind {
    Link,
    Unlink,
    Token,
    Format,
    Filters,
    Queue,
}

struct SeedData {
    filters: ImportFilters,
    format: StreamFormat,
    token: String,
}

enum AccountsDone {
    Linked {
        name: String,
        platform: Platform,
        account_id: i64,
        /// A re-link of an account that already synced resumes from here; a
        /// fresh link has no cursor and reads the whole archive.
        since: Option<i64>,
    },
    Unlinked {
        label: String,
    },
    TokenSaved {
        cleared: bool,
    },
    FormatSaved,
    FiltersSaved,
    Queued(usize),
}

impl AccountsUi {
    fn platform(&self) -> Platform {
        if self.platform == 1 {
            Platform::Lichess
        } else {
            Platform::ChessCom
        }
    }

    /// Read the stored filters and token once, off the interface thread: the
    /// JSON parse is blocking work.
    fn seed(&mut self, app: &mut App) {
        if self.seeded {
            return;
        }
        self.seeded = true;
        let profile = app.active_profile;
        self.seed_job = Some(app.db_job(move |db| {
            let filters = db
                .get_setting(profile, FILTERS_KEY)
                .ok()
                .flatten()
                .map(|text| ImportFilters::from_json(&text))
                .unwrap_or_default();
            let format = match db.get_setting(profile, FORMAT_KEY).ok().flatten() {
                Some(text) if text == StreamFormat::Pgn.accept() => StreamFormat::Pgn,
                _ => StreamFormat::NdJson,
            };
            let token = db
                .get_setting(profile, TOKEN_KEY)
                .ok()
                .flatten()
                .unwrap_or_default();
            Ok(SeedData {
                filters,
                format,
                token,
            })
        }));
    }

    /// Apply finished worker results once per frame.
    fn pump(&mut self, app: &mut App) {
        if let Some(job) = self.seed_job.as_mut()
            && let Some(result) = job.poll()
        {
            self.seed_job = None;
            if let Ok(seed) = result {
                self.filters = seed.filters;
                self.format = seed.format;
                if !self.token_seeded || self.token.is_empty() {
                    self.token = seed.token;
                }
                self.token_seeded = true;
                self.sync_text_from_filters();
            }
        }
        let Some(job) = self.action_job.as_mut() else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        self.action_job = None;
        self.busy = None;
        let kind = self.action_kind.take();
        match result {
            Ok(AccountsDone::Linked {
                name,
                platform,
                account_id,
                since,
            }) => {
                if self.username.trim() == name {
                    self.username.clear();
                }
                self.error = None;
                // Linking is asking to import: do not leave the player looking
                // at "never synced" and waiting for a second, easy-to-miss
                // click on the row's Sync button.
                let already_running = app.sync_job.is_some();
                let target = AccountTarget {
                    account_id,
                    platform,
                    username: name.clone(),
                    since,
                };
                start_sync(app, self, target);
                self.notice = Some(if already_running {
                    format!(
                        "{name} linked, but another import is already running. Select Sync on the row once it finishes."
                    )
                } else {
                    format!("{name} linked. Importing its games now.")
                });
            }
            Ok(AccountsDone::Unlinked { label }) => {
                app.toast(
                    format!("{label} unlinked. Its imported games are kept."),
                    false,
                );
                self.notice = Some(format!(
                    "{label} was removed. Games already imported stay in your library."
                ));
            }
            Ok(AccountsDone::TokenSaved { cleared }) => app.toast(
                if cleared {
                    "Lichess token cleared."
                } else {
                    "Lichess token saved for this profile."
                },
                false,
            ),
            Ok(AccountsDone::FormatSaved) | Ok(AccountsDone::FiltersSaved) => {}
            Ok(AccountsDone::Queued(0)) => app.toast(
                "No unreviewed game matches those filters. Import first, or relax them.",
                true,
            ),
            Ok(AccountsDone::Queued(n)) => {
                app.toast(format!("{n} games queued for review."), false)
            }
            Err(message) => match kind {
                Some(ActionKind::Link) => self.error = Some(message),
                _ => app.toast(message, true),
            },
        }
    }

    fn start_action<F>(&mut self, app: &mut App, kind: ActionKind, label: &str, work: F)
    where
        F: FnOnce(&mut crate::data::Db) -> Result<AccountsDone, String> + Send + 'static,
    {
        if self.action_job.is_some() {
            return;
        }
        self.action_kind = Some(kind);
        self.busy = Some(label.to_string());
        self.action_job = Some(app.db_job(work));
    }

    fn sync_text_from_filters(&mut self) {
        self.since_text = self.filters.since.map(format_date).unwrap_or_default();
        self.until_text = self.filters.until.map(format_date).unwrap_or_default();
        self.min_elo_text = self
            .filters
            .min_opponent_elo
            .map(|v| v.to_string())
            .unwrap_or_default();
        self.max_elo_text = self
            .filters
            .max_opponent_elo
            .map(|v| v.to_string())
            .unwrap_or_default();
        self.max_games_text = self
            .filters
            .max_games
            .map(|v| v.to_string())
            .unwrap_or_default();
        self.opening_text = self.filters.opening.clone().unwrap_or_default();
    }

    /// Read the text fields back into the structured filters.
    ///
    /// A date that cannot be parsed is not silently dropped: the field is
    /// marked and the previous value stays, so a typo cannot quietly widen an
    /// import to every game.
    fn commit_text(&mut self) -> Result<(), String> {
        let mut next = self.filters.clone();
        next.since = self.optional_date(&self.since_text, "Since")?;
        next.until = self.optional_date(&self.until_text, "Until")?;
        next.min_opponent_elo = self.optional_number(&self.min_elo_text, "Minimum Elo")?;
        next.max_opponent_elo = self.optional_number(&self.max_elo_text, "Maximum Elo")?;
        next.max_games = self
            .optional_number::<u32>(&self.max_games_text, "Maximum games")?
            .filter(|v| *v > 0);
        let opening = self.opening_text.trim();
        next.opening = (!opening.is_empty()).then(|| opening.to_string());
        if let (Some(a), Some(b)) = (next.min_opponent_elo, next.max_opponent_elo)
            && a > b
        {
            return Err("The Elo range is inverted.".into());
        }
        if let (Some(a), Some(b)) = (next.since, next.until)
            && a > b
        {
            return Err("The date range is inverted.".into());
        }
        self.filters = next;
        Ok(())
    }

    fn optional_date(&self, text: &str, name: &str) -> Result<Option<i64>, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        parse_date(text)
            .map(Some)
            .ok_or_else(|| format!("{name} must be a date like 2024-03-02."))
    }

    fn optional_number<T: std::str::FromStr>(
        &self,
        text: &str,
        name: &str,
    ) -> Result<Option<T>, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        text.parse::<T>()
            .map(Some)
            .map_err(|_| format!("{name} must be a whole number."))
    }
}

/// Keyboard actions for Accounts & Import.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountsKey {
    SyncFirst,
}

pub fn handle_shortcut(app: &mut App, key: AccountsKey) {
    match key {
        AccountsKey::SyncFirst => {
            let mut state = std::mem::take(&mut app.accounts_ui);
            state.seed(app);
            state.pump(app);
            let accounts = app
                .db
                .linked_accounts(app.active_profile)
                .unwrap_or_default();
            if let Some(account) = accounts.first() {
                let target = AccountTarget {
                    account_id: account.id,
                    platform: account.platform,
                    username: account.username.clone(),
                    since: account.last_sync_at,
                };
                start_sync(app, &mut state, target);
            } else {
                state.error = Some("Link a Chess.com or Lichess username first.".into());
            }
            app.accounts_ui = state;
        }
    }
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let mut state = std::mem::take(&mut app.accounts_ui);
    state.seed(app);
    state.pump(app);

    let accounts = app
        .db
        .linked_accounts(app.active_profile)
        .unwrap_or_default();
    let running = app.sync_job.as_ref().map(|job| job.username.clone());

    page_header(
        ui,
        &theme,
        "Accounts & Import",
        "Link Chess.com and Lichess usernames, import your games and keep them in sync.",
        |ui| {
            let (label, colour) = match (&running, accounts.len()) {
                (Some(name), _) => (format!("importing {name}"), theme.text_dim.c()),
                (None, 0) => ("nothing linked".to_string(), theme.text_dim.c()),
                (None, n) => (format!("{n} linked"), theme.text_dim.c()),
            };
            widgets::chip(ui, &theme, &label, colour);
            if let Some(busy) = state.busy.clone() {
                ui.add_space(6.0);
                widgets::chip(ui, &theme, &busy, theme.text_dim.c());
            }
        },
    );

    // The live import sits above the panels: it is the one thing that is
    // changing while the player looks at the screen.
    if app.sync_job.is_some() {
        import_banner(app, ui, &theme);
        ui.add_space(widgets::GAP);
    }

    ui.columns(2, |cols| {
        accounts_column(app, &mut cols[0], &theme, &mut state);
        import_column(app, &mut cols[1], &theme, &mut state, &accounts);
    });

    app.accounts_ui = state;
}

fn import_banner(app: &mut App, ui: &mut egui::Ui, theme: &crate::theme::Theme) {
    let Some(job) = app.sync_job.as_mut() else {
        return;
    };
    let progress = job.progress.clone();
    let elapsed = job.elapsed().as_secs();
    let cancelled = job.is_cancelled();
    let mut cancel = false;

    widgets::card(ui, theme, 16.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Importing");
            ui.label(
                RichText::new(&job.username)
                    .font(fonts::heading(13.0))
                    .color(theme.text.c()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if cancelled { "Stopping…" } else { "Cancel" };
                if widgets::button(ui, theme, label, ButtonKind::Ghost).clicked() && !cancelled {
                    cancel = true;
                }
                ui.add_space(6.0);
                widgets::mono(
                    ui,
                    theme,
                    &format!("{elapsed}s"),
                    11.0,
                    Some(theme.text_dim.c()),
                );
            });
        });
        ui.add_space(6.0);
        let stage = if progress.stage.is_empty() {
            "starting".to_string()
        } else {
            progress.stage.clone()
        };
        ui.label(
            RichText::new(format!(
                "{} · {} games read · {} stored · {} skipped",
                stage, progress.seen, progress.added, progress.skipped
            ))
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
    });

    if cancel && let Some(job) = app.sync_job.as_mut() {
        job.cancel();
    }
}

fn accounts_column(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    state: &mut AccountsUi,
) {
    let accounts = app
        .db
        .linked_accounts(app.active_profile)
        .unwrap_or_default();
    let profile = app.active_profile;

    widgets::card(ui, theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Linked accounts");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::mono(
                    ui,
                    theme,
                    &format!("{}", accounts.len()),
                    12.0,
                    Some(theme.accent.c()),
                );
            });
        });
        ui.add_space(10.0);

        if accounts.is_empty() {
            ui.label(
                RichText::new(
                    "No username is linked yet. Add one below and its games will \
                     start importing straight away.",
                )
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
            );
        }

        let mut unlink: Option<i64> = None;
        let mut sync: Option<AccountTarget> = None;
        for account in &accounts {
            account_row(app, ui, theme, account, &mut unlink, &mut sync, state);
        }

        if let Some(id) = unlink {
            let label = accounts
                .iter()
                .find(|a| a.id == id)
                .map(|a| a.label())
                .unwrap_or_else(|| "Account".into());
            if state.confirm_unlink == Some(id) {
                start_action(app, state, ActionKind::Unlink, "Unlinking…", move |db| {
                    db.unlink_account(profile, id)
                        .map_err(|e| format!("Could not unlink the account: {e}"))?;
                    Ok(AccountsDone::Unlinked { label })
                });
                state.confirm_unlink = None;
            } else {
                state.confirm_unlink = Some(id);
                state.notice = Some(
                    "Click Remove again to unlink. Imported games are kept either way.".into(),
                );
            }
        }

        if let Some(target) = sync {
            start_sync(app, state, target);
        }

        ui.add_space(12.0);
        widgets::divider(ui, theme);
        ui.add_space(12.0);

        // The add form. Each platform holds one account, so a platform that
        // is already linked shows who holds it instead of accepting a second
        // username; removing the account above frees the slot.
        widgets::section_label(ui, theme, "Link a username");
        ui.add_space(6.0);
        let mut platform = state.platform;
        let platform_labels = Platform::ALL.map(|p| p.label());
        if widgets::segmented(
            ui,
            theme,
            egui::Id::unique("account-platform"),
            &platform_labels,
            &mut platform,
        ) {
            state.platform = platform;
            state.error = None;
        }
        ui.add_space(6.0);
        let linked_here = accounts
            .iter()
            .find(|a| a.platform == state.platform())
            .cloned();
        if let Some(existing) = linked_here {
            ui.label(
                RichText::new(format!(
                    "{} is linked as {}. One account per platform is allowed. Remove it above to switch usernames. Your imported games are kept if you do.",
                    existing.platform.label(),
                    existing.username
                ))
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
            );
        } else {
            let hint = match state.platform() {
                Platform::ChessCom => "Chess.com username",
                Platform::Lichess => "Lichess username",
            };
            let entry = widgets::text_field(ui, theme, &mut state.username, hint, false);
            let submitted = entry.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let link =
                    widgets::button(ui, theme, "Link account", ButtonKind::Secondary).clicked();
                if link || submitted {
                    match validate_username(state.platform(), &state.username) {
                        Ok(name) => {
                            let platform = state.platform();
                            let to_store = name.clone();
                            start_action(app, state, ActionKind::Link, "Linking…", move |db| {
                                let account_id = db
                                    .link_account(profile, platform, &to_store)
                                    .map_err(|e| e.to_string())?;
                                // A repeated link of the same username
                                // returns its existing row; resume from its
                                // last successful sync instead of rereading
                                // every archive.
                                let accounts =
                                    db.linked_accounts(profile).map_err(|e| e.to_string())?;
                                let since = resume_since(&accounts, account_id);
                                Ok(AccountsDone::Linked {
                                    name,
                                    platform,
                                    account_id,
                                    since,
                                })
                            });
                        }
                        Err(message) => state.error = Some(message),
                    }
                }
                if !state.username.is_empty()
                    && widgets::button(ui, theme, "Clear", ButtonKind::Ghost).clicked()
                {
                    state.username.clear();
                    state.error = None;
                }
            });
        }
        if let Some(error) = &state.error {
            ui.add_space(4.0);
            ui.label(
                RichText::new(error)
                    .font(FontId::proportional(11.5))
                    .color(theme.bad.c()),
            );
        }
        if let Some(note) = &state.notice {
            ui.add_space(4.0);
            ui.label(
                RichText::new(note)
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
        }
    });

    ui.add_space(widgets::GAP);
    sync_history(app, ui, theme);
}

fn account_row(
    app: &App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    account: &LinkedAccount,
    unlink: &mut Option<i64>,
    sync: &mut Option<AccountTarget>,
    state: &AccountsUi,
) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        widgets::chip(ui, theme, account.platform.label(), theme.text_dim.c());
        ui.label(
            RichText::new(&account.username)
                .font(fonts::heading(13.0))
                .color(theme.text.c()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let busy = state
                .confirm_unlink
                .filter(|id| *id == account.id)
                .is_some();
            if widgets::button(
                ui,
                theme,
                if busy { "Remove?" } else { "Remove" },
                ButtonKind::Danger,
            )
            .clicked()
            {
                *unlink = Some(account.id);
            }
            if widgets::button(ui, theme, "Sync", ButtonKind::Secondary).clicked() {
                *sync = Some(AccountTarget {
                    account_id: account.id,
                    platform: account.platform,
                    username: account.username.clone(),
                    since: account.last_sync_at,
                });
            }
        });
    });

    // The second line: how much is stored and when it last synced.
    let ratings = app
        .db
        .latest_ratings(app.active_profile, account.id)
        .unwrap_or_default();
    let mut detail = format!("{} games", account.games);
    if account.has_synced() {
        if let Some(at) = account.last_sync_at {
            detail.push_str(&format!(" · last sync {}", relative(at)));
        }
    } else {
        detail.push_str(" · never synced");
    }
    if !ratings.is_empty() {
        let text: Vec<String> = ratings
            .iter()
            .map(|(category, value)| format!("{category} {value}"))
            .collect();
        detail.push_str(&format!(" · {}", text.join(", ")));
    }
    if let Some(status) = &account.last_status
        && status == "failed"
    {
        detail.push_str(" · last attempt failed");
    }
    ui.label(
        RichText::new(detail)
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
    );
}

fn sync_history(app: &App, ui: &mut egui::Ui, theme: &crate::theme::Theme) {
    let runs = app.db.sync_runs(app.active_profile, 8).unwrap_or_default();
    widgets::card(ui, theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Sync history");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::mono(
                    ui,
                    theme,
                    &format!("{}", runs.len()),
                    11.0,
                    Some(theme.text_dim.c()),
                );
            });
        });
        ui.add_space(8.0);

        if runs.is_empty() {
            ui.label(
                RichText::new("No sync has run for this profile yet.")
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
            return;
        }

        egui::Grid::new("sync-history-grid")
            .num_columns(4)
            .spacing(vec2(14.0, 6.0))
            .show(ui, |ui| {
                for header in ["When", "Platform", "Added / read", "Result"] {
                    ui.label(
                        RichText::new(header)
                            .font(fonts::mono(10.0))
                            .color(theme.text_dim.c()),
                    );
                }
                ui.end_row();

                for run in &runs {
                    ui.label(
                        RichText::new(format_date(run.started_at))
                            .font(fonts::mono(11.0))
                            .color(theme.text_dim.c()),
                    );
                    ui.label(
                        RichText::new(
                            Platform::parse(&run.platform)
                                .map(|p| p.label())
                                .unwrap_or(run.platform.as_str()),
                        )
                        .font(FontId::proportional(11.5))
                        .color(theme.text.c()),
                    );
                    ui.label(
                        RichText::new(format!("{} / {}", run.games_added, run.games_seen))
                            .font(fonts::mono(11.0))
                            .color(theme.text.c()),
                    );
                    let colour = if run.is_running() || run.status == "done" {
                        theme.text_dim.c()
                    } else {
                        theme.bad.c()
                    };
                    let label = run
                        .error
                        .as_deref()
                        .filter(|e| !e.is_empty())
                        .map(|e| format!("{} · {e}", run.status))
                        .unwrap_or_else(|| run.status.clone());
                    ui.label(
                        RichText::new(label)
                            .font(FontId::proportional(11.0))
                            .color(colour),
                    );
                    ui.end_row();
                }
            });
    });
}

fn import_column(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    state: &mut AccountsUi,
    accounts: &[LinkedAccount],
) {
    filters_card(app, ui, theme, state);
    ui.add_space(widgets::GAP);
    token_card(app, ui, theme, state);
    ui.add_space(widgets::GAP);
    queue_card(app, ui, theme, state, accounts);
}

fn filters_card(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    state: &mut AccountsUi,
) {
    let mut changed = false;
    let locale = app.locale;
    widgets::card(ui, theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Importers");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let active = state.filters.active_count();
                let label = match active {
                    0 => "no filters".to_string(),
                    1 => "1 filter".to_string(),
                    n => format!("{n} filters"),
                };
                widgets::mono(
                    ui,
                    theme,
                    &label,
                    11.0,
                    Some(if active == 0 {
                        theme.text_dim.c()
                    } else {
                        theme.accent.c()
                    }),
                );
            });
        });
        if state.seed_job.is_some() {
            ui.add_space(4.0);
            widgets::mono(
                ui,
                theme,
                "loading saved filters…",
                10.5,
                Some(theme.accent.c()),
            );
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "The same filters decide what an import stores and which games the review \
                 queue is built from.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);

        let half = pair_width(ui);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                field_label(ui, theme, "Since");
                if widgets::text_field_sized(
                    ui,
                    theme,
                    &mut state.since_text,
                    "2024-01-01",
                    false,
                    half,
                )
                .changed()
                {
                    changed = true;
                }
            });
            ui.vertical(|ui| {
                field_label(ui, theme, "Until");
                if widgets::text_field_sized(
                    ui,
                    theme,
                    &mut state.until_text,
                    "2024-12-31",
                    false,
                    half,
                )
                .changed()
                {
                    changed = true;
                }
            });
        });
        ui.add_space(8.0);

        let mut rated = state.filters.rated_only;
        if widgets::toggle(ui, theme, &mut rated, "Rated games only").changed() {
            state.filters.rated_only = rated;
            changed = true;
        }

        ui.add_space(8.0);
        field_label(ui, theme, "Time control");
        let mut class = state
            .filters
            .time_class
            .and_then(|wanted| TimeClass::ALL.iter().position(|c| *c == wanted))
            .map(|i| i + 1)
            .unwrap_or(0);
        let mut class_labels = vec!["Any"];
        class_labels.extend(TimeClass::ALL.iter().map(|c| c.label()));
        if widgets::segmented(
            ui,
            theme,
            egui::Id::unique("filter-class"),
            &class_labels,
            &mut class,
        ) {
            state.filters.time_class = class
                .checked_sub(1)
                .and_then(|i| TimeClass::ALL.get(i).copied());
            changed = true;
        }

        ui.add_space(8.0);
        // Stacked rather than side by side: two segmented controls in one row
        // want the full column width each, and together they overflow it.
        field_label(ui, theme, locale.pick("Colour", "Color"));
        let mut colour = match state.filters.colour {
            Some(shakmaty::Color::White) => 1,
            Some(shakmaty::Color::Black) => 2,
            None => 0,
        };
        if widgets::segmented(
            ui,
            theme,
            egui::Id::unique("filter-colour"),
            &["Any", "White", "Black"],
            &mut colour,
        ) {
            state.filters.colour = match colour {
                1 => Some(shakmaty::Color::White),
                2 => Some(shakmaty::Color::Black),
                _ => None,
            };
            changed = true;
        }

        ui.add_space(8.0);
        field_label(ui, theme, "Result");
        let mut result = match state.filters.result {
            Some(PlayerResult::Win) => 1,
            Some(PlayerResult::Draw) => 2,
            Some(PlayerResult::Loss) => 3,
            _ => 0,
        };
        let result_labels = [
            "Any",
            PlayerResult::Win.label(),
            PlayerResult::Draw.label(),
            PlayerResult::Loss.label(),
        ];
        if widgets::segmented(
            ui,
            theme,
            egui::Id::unique("filter-result"),
            &result_labels,
            &mut result,
        ) {
            state.filters.result = match result {
                1 => Some(PlayerResult::Win),
                2 => Some(PlayerResult::Draw),
                3 => Some(PlayerResult::Loss),
                _ => None,
            };
            changed = true;
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                field_label(ui, theme, "Opponent Elo from");
                if widgets::text_field_sized(ui, theme, &mut state.min_elo_text, "any", false, half)
                    .changed()
                {
                    changed = true;
                }
            });
            ui.vertical(|ui| {
                field_label(ui, theme, "to");
                if widgets::text_field_sized(ui, theme, &mut state.max_elo_text, "any", false, half)
                    .changed()
                {
                    changed = true;
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                field_label(ui, theme, "Opening");
                if widgets::text_field_sized(
                    ui,
                    theme,
                    &mut state.opening_text,
                    "Sicilian",
                    false,
                    half,
                )
                .changed()
                {
                    changed = true;
                }
            });
            ui.vertical(|ui| {
                field_label(ui, theme, "Maximum games");
                if widgets::text_field_sized(
                    ui,
                    theme,
                    &mut state.max_games_text,
                    "all",
                    false,
                    half,
                )
                .changed()
                {
                    changed = true;
                }
            });
        });

        if changed {
            match state.commit_text() {
                Ok(()) => {
                    state.error = None;
                    save_filters(app, state);
                }
                Err(message) => state.error = Some(message),
            }
        }

        if let Some(error) = &state.error {
            ui.add_space(6.0);
            ui.label(
                RichText::new(error)
                    .font(FontId::proportional(11.5))
                    .color(theme.bad.c()),
            );
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, theme, "Reset filters", ButtonKind::Ghost).clicked() {
                state.filters = ImportFilters::default();
                state.sync_text_from_filters();
                state.error = None;
                save_filters(app, state);
            }
        });
    });
}

fn token_card(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    state: &mut AccountsUi,
) {
    let stored = !state.token.trim().is_empty();

    widgets::card(ui, theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Tokens");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (label, colour) = if stored {
                    ("Lichess token saved", theme.text_dim.c())
                } else {
                    ("no token", theme.text_dim.c())
                };
                widgets::chip(ui, theme, label, colour);
            });
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "An optional Lichess personal API token raises your rate limit and reaches your \
                 private games. It is stored in this profile's settings on this machine and is \
                 never written to a log or a sync record.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
        ui.add_space(8.0);
        let response = widgets::text_field(ui, theme, &mut state.token, "lip_…", true);
        let submitted = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, theme, "Save token", ButtonKind::Secondary).clicked()
                || submitted
            {
                let value = state.token.trim().to_string();
                let profile = app.active_profile;
                let store = value.clone();
                start_action(app, state, ActionKind::Token, "Saving token…", move |db| {
                    db.set_setting(profile, TOKEN_KEY, &store)
                        .map_err(|e| format!("Could not save the token: {e}"))?;
                    Ok(AccountsDone::TokenSaved {
                        cleared: value.is_empty(),
                    })
                });
            }
            if stored && widgets::button(ui, theme, "Clear", ButtonKind::Ghost).clicked() {
                state.token.clear();
                let profile = app.active_profile;
                start_action(
                    app,
                    state,
                    ActionKind::Token,
                    "Clearing token…",
                    move |db| {
                        db.set_setting(profile, TOKEN_KEY, "")
                            .map_err(|e| format!("Could not clear the token: {e}"))?;
                        Ok(AccountsDone::TokenSaved { cleared: true })
                    },
                );
            }
        });

        // Which export to read. NDJSON is the default because it keeps the
        // platform's opening and speed; PGN is the plain alternative.
        ui.add_space(12.0);
        widgets::divider(ui, theme);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            field_label(ui, theme, "Lichess export format");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::mono(
                    ui,
                    theme,
                    if state.format == StreamFormat::Pgn {
                        "one PGN after another"
                    } else {
                        "one JSON object per line"
                    },
                    10.5,
                    Some(theme.text_dim.c()),
                );
            });
        });
        ui.add_space(4.0);
        let mut choice = if state.format == StreamFormat::Pgn {
            1
        } else {
            0
        };
        let format_labels = [StreamFormat::NdJson.label(), StreamFormat::Pgn.label()];
        if widgets::segmented(
            ui,
            theme,
            egui::Id::unique("lichess-format"),
            &format_labels,
            &mut choice,
        ) {
            state.format = if choice == 1 {
                StreamFormat::Pgn
            } else {
                StreamFormat::NdJson
            };
            let profile = app.active_profile;
            let accept = state.format.accept();
            start_action(
                app,
                state,
                ActionKind::Format,
                "Saving format…",
                move |db| {
                    db.set_setting(profile, FORMAT_KEY, accept)
                        .map_err(|e| format!("Could not save the export format: {e}"))?;
                    Ok(AccountsDone::FormatSaved)
                },
            );
        }
    });
}

fn queue_card(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    state: &mut AccountsUi,
    accounts: &[LinkedAccount],
) {
    let profile = app.active_profile;
    let imported: i64 = accounts.iter().map(|a| a.games).sum();
    let queued = app.db.queue_counts(profile).unwrap_or_default();

    widgets::card(ui, theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Library");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::mono(
                    ui,
                    theme,
                    &format!("{imported} imported"),
                    11.0,
                    Some(theme.text_dim.c()),
                );
            });
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!(
                "{} queued · {} pending",
                queued.total(),
                queued.pending + queued.running
            ))
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );

        // A short preview of what the filters currently match, read from the
        // stored library with the same filter the queue and the importer use.
        // It is the honest answer to "what will this queue?".
        let preview: Vec<_> = app
            .db
            .library(profile, 400)
            .unwrap_or_default()
            .into_iter()
            .filter(|row| state.filters.matches(row))
            .take(4)
            .collect();
        ui.add_space(8.0);
        if preview.is_empty() {
            ui.label(
                RichText::new("No imported game matches the current filters.")
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
        } else {
            for row in &preview {
                ui.horizontal(|ui| {
                    widgets::chip(ui, theme, row.player_result().label(), theme.text_dim.c());
                    ui.label(
                        RichText::new(row.title())
                            .font(FontId::proportional(11.5))
                            .color(theme.text.c()),
                    );
                    if let Some(at) = row.played_at {
                        widgets::mono(ui, theme, &format_date(at), 10.5, Some(theme.text_dim.c()));
                    }
                });
            }
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let label = match state.filters.active_count() {
                0 => "Queue matching games".to_string(),
                n => format!("Queue matching games ({n} filters)"),
            };
            if widgets::button(ui, theme, &label, ButtonKind::Secondary).clicked() {
                let filters = state.filters.clone();
                start_action(
                    app,
                    state,
                    ActionKind::Queue,
                    "Building queue…",
                    move |db| {
                        db.enqueue_matching(profile, &filters, true)
                            .map(AccountsDone::Queued)
                            .map_err(|e| format!("Could not build the queue: {e}"))
                    },
                );
            }
            if widgets::button(ui, theme, "Open review queue", ButtonKind::Ghost).clicked() {
                app.navigate(Route::ReviewQueue, ui.ctx());
            }
        });
    });
}

fn field_label(ui: &mut egui::Ui, theme: &crate::theme::Theme, text: &str) {
    ui.label(
        RichText::new(text)
            .font(fonts::mono(10.0))
            .color(theme.text_dim.c()),
    );
}

/// Persist the filters off the interface thread (JSON encode + write).
fn start_action<F>(app: &mut App, state: &mut AccountsUi, kind: ActionKind, label: &str, work: F)
where
    F: FnOnce(&mut crate::data::Db) -> Result<AccountsDone, String> + Send + 'static,
{
    state.start_action(app, kind, label, work);
}

fn save_filters(app: &mut App, state: &mut AccountsUi) {
    let profile = app.active_profile;
    let filters = state.filters.clone();
    start_action(
        app,
        state,
        ActionKind::Filters,
        "Saving filters…",
        move |db| {
            db.set_setting(profile, FILTERS_KEY, &filters.to_json())
                .map_err(|e| format!("Could not save the filters: {e}"))?;
            Ok(AccountsDone::FiltersSaved)
        },
    );
}

/// Width of one field in a two-field row, leaving a gap between them.
fn pair_width(ui: &egui::Ui) -> f32 {
    ((ui.available_width() - 10.0) / 2.0).max(60.0)
}

/// The sync cursor to resume from after linking `account_id`.
///
/// A freshly linked account has not synced yet, so this resolves to `None`
/// and the importer reads the whole archive. Re-linking an account that already
/// synced returns its existing row and its `last_sync_at`, so only newer games
/// are fetched.
fn resume_since(accounts: &[LinkedAccount], account_id: i64) -> Option<i64> {
    accounts
        .iter()
        .find(|a| a.id == account_id)
        .and_then(|a| a.last_sync_at)
}

/// The request a Sync click (or a fresh link) hands to the import worker.
fn sync_request_for(app: &App, state: &AccountsUi, target: AccountTarget) -> SyncRequest {
    let mut request = SyncRequest::new(target);
    request.filters = state.filters.clone();
    request.format = state.format;
    // Connected Lichess accounts keep their access token in the credential
    // store; older profiles may still have a token in settings.
    request.token = app
        .lichess_access_token(app.active_profile)
        .filter(|t| !t.trim().is_empty());
    if request.target.platform == Platform::ChessCom {
        // Chess.com's public API takes no token; sending one would be noise.
        request.token = None;
    }
    request
}

fn start_sync(app: &mut App, state: &mut AccountsUi, target: AccountTarget) {
    if app.sync_job.is_some() {
        state.error = Some("An import is already running. Wait for it or cancel it.".into());
        return;
    }
    let request = sync_request_for(app, state, target);
    let username = request.target.username.clone();
    let job: SyncJob = SyncJob::spawn(app.db_path.clone(), app.active_profile, request);
    app.sync_job = Some(job);
    state.error = None;
    app.toast(format!("Importing games from {username}…"), false);
}

/// "3 minutes ago", from a stored timestamp.
fn relative(secs: i64) -> String {
    let delta = crate::data::now() - secs;
    if delta < 0 {
        return "just now".into();
    }
    let minutes = delta / 60;
    let hours = minutes / 60;
    let days = hours / 24;
    match (days, hours, minutes) {
        (d, _, _) if d >= 1 => format!("{d} day{} ago", plural(d)),
        (_, h, _) if h >= 1 => format!("{h} hour{} ago", plural(h)),
        (_, _, m) if m >= 1 => format!("{m} minute{} ago", plural(m)),
        _ => "just now".into(),
    }
}

fn plural(n: i64) -> &'static str {
    if n == 1 { "" } else { "s" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_fields_round_trip_through_the_filters() {
        let mut state = AccountsUi {
            since_text: "2024-01-01".into(),
            until_text: "2024-06-30".into(),
            min_elo_text: "1200".into(),
            max_elo_text: "1900".into(),
            max_games_text: "50".into(),
            opening_text: " Sicilian ".into(),
            ..Default::default()
        };
        state.commit_text().unwrap();
        assert_eq!(state.filters.since, parse_date("2024-01-01"));
        assert_eq!(state.filters.until, parse_date("2024-06-30"));
        assert_eq!(state.filters.min_opponent_elo, Some(1200));
        assert_eq!(state.filters.max_opponent_elo, Some(1900));
        assert_eq!(state.filters.max_games, Some(50));
        assert_eq!(state.filters.opening.as_deref(), Some("Sicilian"));
        // Six fields were typed, but the two Elo bounds are one filter, so the
        // readout says five. The count is the number of filters, not of boxes.
        assert_eq!(state.filters.active_count(), 5);
    }

    #[test]
    fn a_typo_in_a_date_is_reported_and_the_old_value_kept() {
        let mut state = AccountsUi {
            since_text: "2024-01-01".into(),
            ..Default::default()
        };
        state.commit_text().unwrap();
        let pinned = state.filters.since;

        state.since_text = "2024-13-45".into();
        let err = state.commit_text().unwrap_err();
        assert!(err.contains("Since"), "{err}");
        // The bad text did not reach the filters.
        assert_eq!(state.filters.since, pinned);
    }

    #[test]
    fn an_inverted_range_is_refused() {
        let mut state = AccountsUi {
            since_text: "2024-06-01".into(),
            until_text: "2024-01-01".into(),
            ..Default::default()
        };
        assert!(state.commit_text().unwrap_err().contains("inverted"));
    }

    #[test]
    fn empty_fields_clear_the_filters() {
        let mut state = AccountsUi {
            since_text: "2024-01-01".into(),
            ..Default::default()
        };
        state.filters.rated_only = true;
        state.commit_text().unwrap();
        assert_eq!(state.filters.since, parse_date("2024-01-01"));

        state.since_text.clear();
        state.opening_text = "   ".into();
        state.commit_text().unwrap();
        assert_eq!(state.filters.since, None);
        assert_eq!(state.filters.opening, None);
    }

    #[test]
    fn zero_max_games_means_every_game() {
        let mut state = AccountsUi {
            max_games_text: "0".into(),
            ..Default::default()
        };
        state.commit_text().unwrap();
        assert_eq!(state.filters.max_games, None);
    }

    fn linked(id: i64, last_sync_at: Option<i64>) -> LinkedAccount {
        LinkedAccount {
            id,
            platform: Platform::ChessCom,
            username: "Ibra1006i".into(),
            last_sync_at,
            created_at: 0,
            games: 0,
            last_status: None,
        }
    }

    #[test]
    fn resume_cursor_keeps_a_synced_accounts_timestamp() {
        let accounts = vec![linked(1, None), linked(2, Some(1_700_000_000))];
        assert_eq!(resume_since(&accounts, 1), None);
        assert_eq!(resume_since(&accounts, 2), Some(1_700_000_000));
        assert_eq!(resume_since(&accounts, 99), None);
    }

    #[test]
    fn link_auto_sync_request_carries_the_new_account_and_no_chesscom_token() {
        let app = crate::app::test_support::test_app();
        let profile = app.active_profile;
        app.db
            .set_setting(profile, TOKEN_KEY, "lip_secret")
            .unwrap();
        let state = AccountsUi::default();
        let target = AccountTarget {
            account_id: 7,
            platform: Platform::ChessCom,
            username: "Ibra1006i".into(),
            since: Some(1_700_000_000),
        };
        let request = sync_request_for(&app, &state, target);
        assert_eq!(request.target.account_id, 7);
        assert_eq!(request.target.platform, Platform::ChessCom);
        assert_eq!(request.target.username, "Ibra1006i");
        assert_eq!(request.target.since, Some(1_700_000_000));
        assert_eq!(request.token, None);
    }

    #[test]
    fn relative_times_read_naturally() {
        let now = crate::data::now();
        assert_eq!(relative(now), "just now");
        assert_eq!(relative(now - 60), "1 minute ago");
        assert_eq!(relative(now - 120), "2 minutes ago");
        assert_eq!(relative(now - 3_600), "1 hour ago");
        assert_eq!(relative(now - 90_000), "1 day ago");
        assert_eq!(relative(now - 200_000), "2 days ago");
    }
}
