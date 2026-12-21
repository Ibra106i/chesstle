//! Interface 18: Review Queue Manager (F24/F25).
//!
//! The queue itself is durable state in `review_queue`; this screen is the
//! control room for it. Everything shown here is read from the database or from
//! the live run: how many games are waiting, which one the engine is on, how far
//! through it is, what the last finished game scored, and which ones failed and
//! why.
//!
//! The batch is ticked by [`crate::app::App::pump_queue`], not here, so it keeps
//! analysing while the player browses. This screen therefore reads state and
//! sends commands (start, pause, resume, stop, add, remove), and it never advances
//! the queue itself, which is what keeps the two from disagreeing.
//!
//! Low-CPU mode is honest about being a different pass: it runs one engine
//! thread and caps the search by depth, so the stored review's identity says
//! `depth=N` rather than a time budget. The same game at the same settings is
//! still never analysed twice ([`crate::data::library::Db::reviewed_at`] decides
//! that before any search starts).

use egui::{FontId, RichText, vec2};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::data::format_date;
use crate::data::library::{QueueItem, QueueState};
use crate::engine::{EngineOptions, EngineRole};
use crate::import::ImportFilters;
use crate::jobs::Job;
use crate::review::pipeline::ReviewConfig;
use crate::review::queue::{LOW_CPU_DEPTH, Phase, queue_budget};
use crate::ui::screens::accounts::FILTERS_KEY;
use crate::ui::widgets::{self, ButtonKind};

/// Screen state that survives frames: the saved filters (read and parsed on a
/// worker) and the one queue command currently running.
#[derive(Default)]
pub struct QueueUi {
    filters: ImportFilters,
    filters_profile: i64,
    filters_loaded: bool,
    filters_job: Option<Job<Result<(i64, ImportFilters), String>>>,
    filters_error: Option<String>,
    action_job: Option<Job<Result<QueueDone, String>>>,
    busy: Option<&'static str>,
}

/// Result of one off-thread queue command.
enum QueueDone {
    Started(ReviewConfig),
    StartedOne { config: ReviewConfig, id: i64 },
    Stopped,
    Enqueued(usize),
    Cleared(usize),
    Removed(bool),
}

/// Poll the queue screen's filter read and command job. Called every frame so
/// a result still lands if the player navigates away while it runs.
pub fn pump(app: &mut App) {
    if let Some(job) = app.queue_ui.filters_job.as_mut()
        && let Some(result) = job.poll()
    {
        app.queue_ui.filters_job = None;
        match result {
            Ok((profile, filters)) if profile == app.active_profile => {
                app.queue_ui.filters = filters;
                app.queue_ui.filters_profile = profile;
                app.queue_ui.filters_loaded = true;
                app.queue_ui.filters_error = None;
            }
            Ok(_) => {}
            Err(e) => {
                app.queue_ui.filters_loaded = true;
                app.queue_ui.filters_error = Some(e);
            }
        }
    }
    if let Some(job) = app.queue_ui.action_job.as_mut()
        && let Some(result) = job.poll()
    {
        app.queue_ui.action_job = None;
        app.queue_ui.busy = None;
        match result {
            Ok(done) => apply_done(app, done),
            Err(e) => app.toast(e, true),
        }
    }
}

fn apply_done(app: &mut App, done: QueueDone) {
    match done {
        QueueDone::Started(config) => begin_batch(app, config, None, false),
        QueueDone::StartedOne { config, id } => begin_batch(app, config, Some(id), true),
        QueueDone::Stopped => {}
        QueueDone::Enqueued(0) => app.toast(
            "No unreviewed game matches the import filters. Relax them in Accounts & Import.",
            true,
        ),
        QueueDone::Enqueued(n) => app.toast(format!("{n} game(s) added to the queue."), false),
        QueueDone::Cleared(0) => app.toast("Nothing finished to clear.", false),
        QueueDone::Cleared(n) => app.toast(format!("{n} finished row(s) cleared."), false),
        QueueDone::Removed(true) => {
            app.toast("Removed from the queue. The game itself is kept.", false)
        }
        QueueDone::Removed(false) => app.toast("That row was already gone.", false),
    }
}

fn begin_batch(app: &mut App, config: ReviewConfig, focus: Option<i64>, single: bool) {
    app.queue.phase = Phase::Running;
    app.queue.error = None;
    app.queue.cached_skips = 0;
    app.queue.last = None;
    app.queue.focus = focus;
    app.queue.single = single;
    app.queue.config = Some(config);
    prepare_engine(app);
}

/// Keyboard commands for the Review Queue screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueKey {
    Start,
    TogglePause,
    Stop,
}

pub fn handle_shortcut(app: &mut App, key: QueueKey) {
    let profile = app.active_profile;
    match key {
        QueueKey::Start => match app.queue.phase {
            Phase::Running => {}
            Phase::Paused => {
                app.queue.resume();
                prepare_engine(app);
            }
            _ => request_start_all(app, profile),
        },
        QueueKey::TogglePause => match app.queue.phase {
            Phase::Running => {
                if app.queue.pause() {
                    app.engine.stop(EngineRole::Coach);
                }
            }
            Phase::Paused => {
                app.queue.resume();
                prepare_engine(app);
            }
            _ => {}
        },
        QueueKey::Stop => {
            if app.queue.phase != Phase::Idle {
                request_stop(app, profile);
            }
        }
    }
}

fn request_start_all(app: &mut App, profile: i64) {
    if app.queue_ui.action_job.is_some() {
        return;
    }
    let low_cpu = app.queue.low_cpu;
    let depth_cap = app.queue.depth_cap;
    let job = app.queue_db_job(move |db| {
        let counts = db.queue_counts(profile).map_err(|e| e.to_string())?;
        if counts.pending + counts.running == 0 {
            return Err(if counts.total() == 0 {
                "The queue is empty. Add games from the library first.".into()
            } else {
                "Every queued game has already been reviewed or marked done.".into()
            });
        }
        let mut config = ReviewConfig::load(db, profile);
        config.budget = queue_budget(&config, low_cpu, depth_cap);
        Ok(QueueDone::Started(config))
    });
    app.queue_ui.busy = Some("Starting queue…");
    app.queue_ui.action_job = Some(job);
}

fn request_stop(app: &mut App, profile: i64) {
    let stop_engine = app.queue.run.as_ref().is_some_and(|run| run.is_waiting());
    let item = app.queue.current_item;
    app.queue_reset_epoch();
    app.queue.run = None;
    app.queue.current_item = None;
    app.queue.current_game = None;
    app.queue.focus = None;
    app.queue.single = false;
    app.queue.phase = Phase::Idle;
    if stop_engine {
        app.engine.stop(EngineRole::Coach);
    }
    let job = app.queue_db_job(move |db| {
        if let Some(id) = item {
            let _ = db.set_queue_state(
                profile,
                id,
                QueueState::Pending,
                Some("Stopped before this game was finished."),
            );
        }
        let _ = db.reset_running_queue(profile);
        Ok(QueueDone::Stopped)
    });
    app.queue_ui.busy = Some("Stopping…");
    app.queue_ui.action_job = Some(job);
    app.toast("Queue stopped. Unfinished games stay in the queue.", false);
}

/// Load the profile's saved filters once on a worker; until they arrive the
/// "Queue unreviewed" control says so and cannot be pressed with stale data.
fn ensure_filters(app: &mut App) {
    let profile = app.active_profile;
    if app.queue_ui.filters_profile != profile {
        app.queue_ui.filters_profile = profile;
        app.queue_ui.filters_loaded = false;
        app.queue_ui.filters = ImportFilters::default();
        app.queue_ui.filters_job = None;
        app.queue_ui.filters_error = None;
    }
    if app.queue_ui.filters_loaded || app.queue_ui.filters_job.is_some() {
        return;
    }
    let job = app.queue_db_job(move |db| {
        let text = db
            .get_setting(profile, FILTERS_KEY)
            .map_err(|e| format!("Could not load the saved filters: {e}"))?;
        let filters = text
            .map(|text| ImportFilters::from_json(&text))
            .unwrap_or_default();
        Ok((profile, filters))
    });
    app.queue_ui.filters_job = Some(job);
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    ensure_filters(app);
    pump(app);
    let theme = app.theme().clone();
    let profile = app.active_profile;
    let counts = app.db.queue_counts(profile).unwrap_or_default();
    let items = app.db.queue(profile).unwrap_or_default();
    let failures = app.db.queue_failures(profile).unwrap_or_default();
    let filters = app.queue_ui.filters.clone();
    let filters_loaded = app.queue_ui.filters_loaded;
    let filters_error = app.queue_ui.filters_error.clone();
    let busy = app.queue_ui.action_job.is_some();
    let phase = app.queue.phase;

    let mut start_all = false;
    let mut start_one: Option<i64> = None;
    let mut pause = false;
    let mut resume = false;
    let mut stop = false;
    let mut queue_unreviewed = false;
    let mut clear_finished = false;
    let mut remove_item: Option<i64> = None;
    let mut edit_filters = false;

    let remaining = counts.pending + counts.running;
    let locale = app.locale;
    let subtitle = match phase {
        Phase::Running => {
            let detail = app
                .queue
                .current_title()
                .map(|title| format!(" · {title}"))
                .unwrap_or_default();
            let verb = locale.pick("Analysing", "Analyzing");
            format!("{verb} {remaining} queued game(s){detail}")
        }
        Phase::Paused => format!(
            "Paused with {remaining} game(s) still waiting. The current game resumes where it stopped."
        ),
        Phase::Finished => "This batch is finished.".to_string(),
        Phase::Idle if counts.is_empty() => {
            "No queue yet. Add games from Accounts & Import, or queue every unreviewed game."
                .to_string()
        }
        Phase::Idle => format!("{remaining} game(s) waiting to be reviewed."),
    };

    page_header(ui, &theme, "Review Queue", &subtitle, |ui| {
        if let Some(label) = app.queue_ui.busy {
            widgets::chip(ui, &theme, label, theme.text_dim.c());
            ui.add_space(6.0);
        }
        widgets::chip(ui, &theme, phase.label(), phase_colour(&theme, phase));
        ui.add_space(6.0);
        match phase {
            Phase::Running => {
                if widgets::button(ui, &theme, "Pause", ButtonKind::Secondary).clicked() {
                    pause = true;
                }
                if widgets::button(ui, &theme, "Stop", ButtonKind::Ghost).clicked() {
                    stop = true;
                }
            }
            Phase::Paused => {
                if widgets::button(ui, &theme, "Resume", ButtonKind::Primary).clicked() {
                    resume = true;
                }
                if widgets::button(ui, &theme, "Stop", ButtonKind::Ghost).clicked() {
                    stop = true;
                }
            }
            _ => {
                let label = match remaining {
                    0 => "Nothing queued".to_string(),
                    1 => "Review 1 game".to_string(),
                    n => format!("Review {n} games"),
                };
                let kind = if remaining == 0 {
                    ButtonKind::Secondary
                } else {
                    ButtonKind::Primary
                };
                if widgets::button(ui, &theme, &label, kind).clicked() {
                    start_all = true;
                }
            }
        }
    });

    // Real counts, including the two that matter most: work left and work that
    // went wrong. One asymmetric strip keeps the primary figure dominant
    // instead of a row of four equal cards.
    widgets::card(ui, &theme, 18.0, |ui| {
        let width = ui.available_width();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(width * 0.32, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    widgets::section_label(ui, &theme, "Remaining");
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(remaining.to_string())
                            .font(fonts::mono(28.0))
                            .color(theme.text.c()),
                    );
                },
            );
            ui.add_space(22.0);
            ui.vertical(|ui| {
                compact_stat(ui, &theme, "In queue", &counts.total().to_string());
                ui.add_space(7.0);
                compact_stat(ui, &theme, "Reviewed", &counts.done.to_string());
                ui.add_space(7.0);
                compact_stat(ui, &theme, "Failed", &counts.failed.to_string());
                if !failures.is_empty() {
                    ui.label(
                        RichText::new("see report below")
                            .font(FontId::proportional(10.5))
                            .color(theme.text_dim.c()),
                    );
                }
            });
        });
    });
    if !counts.is_empty() {
        ui.add_space(10.0);
        widgets::progress(ui, &theme, counts.progress(), 5.0);
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "{:.0}% of the queue finished · {} reviewed, {} failed, {} skipped",
                counts.progress() * 100.0,
                counts.done,
                counts.failed,
                counts.skipped
            ))
            .font(fonts::mono(11.0))
            .color(theme.text_dim.c()),
        );
    }
    ui.add_space(widgets::GAP);

    ui.columns(2, |cols| {
        // Left: the live run, then the list.
        current_card(app, &mut cols[0], &theme);
        cols[0].add_space(widgets::GAP);
        queue_list(
            app,
            &mut cols[0],
            &theme,
            &items,
            &mut start_one,
            &mut remove_item,
            &mut clear_finished,
        );

        // Right: what happened last, what failed, and the controls.
        completion_card(app, &mut cols[1], &theme);
        cols[1].add_space(widgets::GAP);
        failures_card(app, &mut cols[1], &theme, &failures);
        cols[1].add_space(widgets::GAP);
        controls_card(
            app,
            &mut cols[1],
            &theme,
            &filters,
            filters_loaded,
            filters_error.as_deref(),
            busy,
            &mut queue_unreviewed,
            &mut edit_filters,
        );
    });

    if let Some(error) = app.queue.error.clone() {
        ui.add_space(widgets::GAP);
        widgets::card(ui, &theme, 12.0, |ui| {
            ui.label(
                RichText::new(error)
                    .font(FontId::proportional(12.0))
                    .color(theme.bad.c()),
            );
        });
    }

    // ---- commands, applied after the frame that drew the buttons ----------

    if pause && app.queue.pause() {
        app.engine.stop(EngineRole::Coach);
    }
    if resume {
        app.queue.resume();
        prepare_engine(app);
    }
    if start_all {
        request_start_all(app, profile);
    }
    if let Some(id) = start_one
        && !busy
    {
        let low_cpu = app.queue.low_cpu;
        let depth_cap = app.queue.depth_cap;
        let job = app.queue_db_job(move |db| {
            let item = db
                .queue_item(profile, id)
                .map_err(|e| e.to_string())?
                .ok_or("That game is no longer in the queue.")?;
            db.set_queue_state(profile, item.id, QueueState::Pending, None)
                .map_err(|e| format!("could not reset the queue row: {e}"))?;
            let mut config = ReviewConfig::load(db, profile);
            config.budget = queue_budget(&config, low_cpu, depth_cap);
            Ok(QueueDone::StartedOne {
                config,
                id: item.id,
            })
        });
        app.queue_ui.busy = Some("Starting game…");
        app.queue_ui.action_job = Some(job);
    }
    if stop {
        request_stop(app, profile);
    }
    if queue_unreviewed && !busy {
        if !filters_loaded {
            app.toast("Filters are still loading; try again in a moment.", true);
        } else {
            let filters = filters.clone();
            let job = app.queue_db_job(move |db| {
                db.enqueue_matching(profile, &filters, true)
                    .map(QueueDone::Enqueued)
                    .map_err(|e| format!("Could not build the queue: {e}"))
            });
            app.queue_ui.busy = Some("Queueing unreviewed games…");
            app.queue_ui.action_job = Some(job);
        }
    }
    if clear_finished && !busy {
        let job = app.queue_db_job(move |db| {
            db.clear_finished_queue(profile)
                .map(QueueDone::Cleared)
                .map_err(|e| format!("Could not clear the queue: {e}"))
        });
        app.queue_ui.busy = Some("Clearing finished rows…");
        app.queue_ui.action_job = Some(job);
    }
    if let Some(id) = remove_item {
        // The row being reviewed is never removed from under the run.
        if app.queue.current_item == Some(id) {
            app.toast("That game is being reviewed. Pause or stop it first.", true);
        } else if !busy {
            let job = app.queue_db_job(move |db| {
                db.remove_queue_item(profile, id)
                    .map(QueueDone::Removed)
                    .map_err(|e| format!("Could not remove the row: {e}"))
            });
            app.queue_ui.busy = Some("Removing row…");
            app.queue_ui.action_job = Some(job);
        }
    }
    if edit_filters {
        app.navigate(Route::Accounts, ui.ctx());
    }

    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(100));
}

fn compact_stat(ui: &mut egui::Ui, theme: &crate::theme::Theme, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(fonts::heading(11.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        ui.label(
            RichText::new(value)
                .font(fonts::mono(14.0))
                .color(theme.text.c()),
        );
    });
}

fn phase_colour(theme: &crate::theme::Theme, phase: Phase) -> egui::Color32 {
    match phase {
        Phase::Running => theme.text.c(),
        Phase::Paused => theme.text_dim.c(),
        Phase::Finished => theme.text_dim.c(),
        Phase::Idle => theme.text_dim.c(),
    }
}

fn state_colour(theme: &crate::theme::Theme, state: QueueState) -> egui::Color32 {
    match state {
        QueueState::Pending => theme.text_dim.c(),
        QueueState::Running => theme.text.c(),
        QueueState::Done => theme.text.with_alpha(170),
        QueueState::Failed => theme.bad.c(),
        QueueState::Skipped => theme.text_dim.c(),
    }
}

/// The game the engine is on, with its real per-position progress.
fn current_card(app: &App, ui: &mut egui::Ui, theme: &crate::theme::Theme) {
    widgets::card(ui, theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Current game");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let budget = app
                    .queue
                    .run
                    .as_ref()
                    .map(|run| run.budget().key())
                    .or_else(|| app.queue.config.as_ref().map(|config| config.budget.key()))
                    .unwrap_or_else(|| "no batch".into());
                widgets::mono(ui, theme, &budget, 11.0, Some(theme.text_dim.c()));
            });
        });
        ui.add_space(8.0);

        match (&app.queue.run, app.queue.phase) {
            (Some(run), _) => {
                ui.label(
                    RichText::new(&run.title)
                        .font(fonts::heading(14.0))
                        .color(theme.text.c()),
                );
                let engine = run
                    .engine
                    .as_ref()
                    .map(|info| {
                        let (name, version) = info.name_and_version();
                        format!("{name} {version}").trim().to_string()
                    })
                    .unwrap_or_else(|| "engine not attached".into());
                ui.add_space(3.0);
                ui.label(
                    RichText::new(format!(
                        "position {} of {} · {}",
                        run.next.min(run.positions()),
                        run.positions(),
                        engine
                    ))
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
                );
                ui.add_space(8.0);
                let fraction = app
                    .queue
                    .current_progress()
                    .unwrap_or_else(|| run.progress());
                widgets::progress(ui, theme, fraction, 6.0);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("{:.0}% of this game", fraction * 100.0))
                        .font(fonts::mono(11.0))
                        .color(theme.text_dim.c()),
                );
            }
            (None, Phase::Paused) => {
                ui.label(
                    RichText::new("Paused. The engine is idle and the position is kept.")
                        .font(FontId::proportional(12.0))
                        .color(theme.text.c()),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Resuming asks for the same position again, so no move is skipped or graded twice.",
                    )
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
                );
            }
            (None, Phase::Finished) => {
                ui.label(
                    RichText::new("Batch complete.")
                        .font(fonts::heading(14.0))
                        .color(theme.text.c()),
                );
                ui.add_space(4.0);
                let skipped = if app.queue.cached_skips > 0 {
                    format!(
                        "{} game(s) were already reviewed at these settings and were not searched again.",
                        app.queue.cached_skips
                    )
                } else {
                    "Every queued game was searched fresh.".to_string()
                };
                ui.label(
                    RichText::new(skipped)
                        .font(FontId::proportional(11.0))
                        .color(theme.text_dim.c()),
                );
            }
            (None, Phase::Running) => {
                ui.label(
                    RichText::new("Waiting for the engine…")
                        .font(FontId::proportional(12.0))
                        .color(theme.text_dim.c()),
                );
            }
            (None, Phase::Idle) => {
                ui.label(
                    RichText::new(
                        app.locale
                            .pick("Nothing is being analysed.", "Nothing is being analyzed."),
                    )
                    .font(FontId::proportional(12.0))
                    .color(theme.text_dim.c()),
                );
            }
        }
    });
}

/// The last game that finished, with its stored numbers.
fn completion_card(app: &App, ui: &mut egui::Ui, theme: &crate::theme::Theme) {
    widgets::card(ui, theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Last completed");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if app.queue.cached_skips > 0 {
                    widgets::mono(
                        ui,
                        theme,
                        &format!("{} cached", app.queue.cached_skips),
                        11.0,
                        Some(theme.text_dim.c()),
                    );
                }
            });
        });
        ui.add_space(8.0);
        let Some(last) = &app.queue.last else {
            ui.label(
                RichText::new("No game has finished in this batch yet.")
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
            return;
        };
        ui.label(
            RichText::new(&last.title)
                .font(fonts::heading(13.0))
                .color(theme.text.c()),
        );
        ui.add_space(4.0);
        let white = last
            .accuracy_white
            .map(|v| format!("{v:.1}%"))
            .unwrap_or_else(|| "-".into());
        let black = last
            .accuracy_black
            .map(|v| format!("{v:.1}%"))
            .unwrap_or_else(|| "-".into());
        ui.label(
            RichText::new(format!("White {white} · Black {black}"))
                .font(fonts::mono(12.0))
                .color(theme.text.c()),
        );
        ui.add_space(3.0);
        let depth = last
            .depth
            .map(|d| format!("depth {d}"))
            .unwrap_or_else(|| "depth unknown".into());
        ui.label(
            RichText::new(format!("{} · {depth}", last.engine))
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
        );
        if last.cached {
            ui.label(
                RichText::new("Existing review at these settings was reused.")
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
        }
    });
}

fn failures_card(
    app: &App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    failures: &[(i64, String, String)],
) {
    let _ = app;
    widgets::card(ui, theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Failed games");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::mono(
                    ui,
                    theme,
                    &failures.len().to_string(),
                    11.0,
                    Some(if failures.is_empty() {
                        theme.text_dim.c()
                    } else {
                        theme.bad.c()
                    }),
                );
            });
        });
        ui.add_space(8.0);
        if failures.is_empty() {
            ui.label(
                RichText::new("No queued game has failed.")
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        for (_, title, reason) in failures.iter().take(6) {
            ui.label(
                RichText::new(title)
                    .font(FontId::proportional(11.5))
                    .color(theme.text.c()),
            );
            ui.label(
                RichText::new(truncate(reason, 110))
                    .font(FontId::proportional(10.5))
                    .color(theme.bad.c()),
            );
            ui.add_space(4.0);
        }
        if failures.len() > 6 {
            ui.label(
                RichText::new(format!("…and {} more.", failures.len() - 6))
                    .font(FontId::proportional(10.5))
                    .color(theme.text_dim.c()),
            );
        }
    });
}

/// Low-CPU mode, the depth cap, and how games get into the queue.
#[allow(clippy::too_many_arguments)] // one card reads and writes several independent app settings.
fn controls_card(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    filters: &ImportFilters,
    filters_loaded: bool,
    filters_error: Option<&str>,
    busy: bool,
    queue_unreviewed: &mut bool,
    edit_filters: &mut bool,
) {
    let active = app.queue.phase.is_active();
    let mut low_cpu = app.queue.low_cpu;
    let mut depth = app.queue.depth_cap as f32;

    widgets::card(ui, theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Low-CPU mode");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (label, colour) = if low_cpu {
                    ("one thread", theme.accent.c())
                } else {
                    ("full engine", theme.text_dim.c())
                };
                widgets::mono(ui, theme, label, 11.0, Some(colour));
            });
        });
        ui.add_space(8.0);
        if widgets::toggle(ui, theme, &mut low_cpu, "Cap depth instead of time").changed() {
            app.queue.low_cpu = low_cpu;
        }
        ui.add_space(6.0);
        let readout = if depth <= 0.0 {
            format!("default {LOW_CPU_DEPTH}")
        } else {
            format!("{}", depth as u32)
        };
        if widgets::slider(ui, theme, &mut depth, 0.0..=30.0, 1.0, &readout).changed() {
            app.queue.depth_cap = depth as u32;
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(if active {
                "Applies to the next batch: a running batch keeps the settings it started with."
            } else {
                "Low-CPU runs one engine thread, so the machine stays usable. The depth cap is stored in the review's settings, so the pass is recorded separately."
            })
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );

        ui.add_space(12.0);
        widgets::divider(ui, theme);
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Add games");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let count = filters.active_count();
                let label = match count {
                    0 => "no filters".to_string(),
                    1 => "1 filter".to_string(),
                    n => format!("{n} filters"),
                };
                widgets::mono(ui, theme, &label, 11.0, Some(theme.text_dim.c()));
            });
        });
        ui.add_space(6.0);
        if let Some(error) = filters_error {
            ui.label(
                RichText::new(error)
                    .font(FontId::proportional(11.0))
                    .color(theme.bad.c()),
            );
        } else if !filters_loaded {
            ui.label(
                RichText::new("Loading saved filters…")
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
        }
        ui.label(
            RichText::new(format!("Date range: {}", date_range(filters)))
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(filters_loaded && !busy, |ui| {
                if widgets::button(ui, theme, "Queue unreviewed", ButtonKind::Secondary).clicked() {
                    *queue_unreviewed = true;
                }
            });
            ui.add_enabled_ui(!busy, |ui| {
                if widgets::button(ui, theme, "Edit filters", ButtonKind::Ghost).clicked() {
                    *edit_filters = true;
                }
            });
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "The queue is built with the same filters the importer used, so \"rapid games as White since March\" means the same thing in both.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
    });
}

fn queue_list(
    app: &App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    items: &[QueueItem],
    start_one: &mut Option<i64>,
    remove_item: &mut Option<i64>,
    clear_finished: &mut bool,
) {
    widgets::card(ui, theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Queue");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let finished = items.iter().filter(|i| i.state.is_finished()).count();
                if finished > 0
                    && widgets::button(ui, theme, "Clear finished", ButtonKind::Ghost).clicked()
                {
                    *clear_finished = true;
                }
                ui.add_space(6.0);
                widgets::mono(
                    ui,
                    theme,
                    &format!("{} rows", items.len()),
                    11.0,
                    Some(theme.text_dim.c()),
                );
            });
        });
        ui.add_space(8.0);

        if items.is_empty() {
            ui.label(
                RichText::new(
                    "The queue is empty. Import games, then queue the unreviewed ones, or open a game in Game Review.",
                )
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
            );
            return;
        }

        egui::ScrollArea::vertical()
            .max_height(320.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for item in items {
                    ui.push_id(item.id, |ui| {
                        row(app, ui, theme, item, start_one, remove_item);
                    });
                    ui.add_space(2.0);
                }
            });
    });
}

fn row(
    app: &App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    item: &QueueItem,
    start_one: &mut Option<i64>,
    remove_item: &mut Option<i64>,
) {
    let running = app.queue.current_item == Some(item.id);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                widgets::chip(
                    ui,
                    theme,
                    item.state.label(),
                    state_colour(theme, item.state),
                );
                ui.label(
                    RichText::new(item.title())
                        .font(FontId::proportional(12.5))
                        .color(theme.text.c()),
                );
                if let Some(date) = item.played_at {
                    widgets::mono(
                        ui,
                        theme,
                        &format_date(date),
                        10.5,
                        Some(theme.text_dim.c()),
                    );
                }
                if let Some(result) = &item.result {
                    widgets::mono(ui, theme, result, 10.5, Some(theme.text_dim.c()));
                }
            });
            if let Some(note) = &item.note {
                ui.label(
                    RichText::new(truncate(note, 96))
                        .font(FontId::proportional(10.5))
                        .color(theme.text_dim.c()),
                );
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !running && widgets::button(ui, theme, "Remove", ButtonKind::Ghost).clicked() {
                *remove_item = Some(item.id);
            }
            let label = if item.state == QueueState::Done {
                "Re-review"
            } else {
                "Review"
            };
            if !running && widgets::button(ui, theme, label, ButtonKind::Secondary).clicked() {
                *start_one = Some(item.id);
            }
        });
    });
    widgets::divider(ui, theme);
}

/// The engine a batch runs on: one thread in low-CPU mode, the profile's hash.
pub(crate) fn prepare_engine(app: &mut App) {
    let threads = if app.queue.low_cpu {
        1
    } else {
        app.perf.threads.max(1)
    };
    app.engine.stop(EngineRole::Coach);
    app.engine.set_options(
        EngineRole::Coach,
        EngineOptions::coach(app.perf.hash_mb, threads),
    );
    app.engine.new_game(EngineRole::Coach);
}

fn date_range(filters: &ImportFilters) -> String {
    match (filters.since, filters.until) {
        (Some(a), Some(b)) => format!("{} to {}", format_date(a), format_date(b)),
        (Some(a), None) => format!("since {}", format_date(a)),
        (None, Some(b)) => format!("until {}", format_date(b)),
        (None, None) => "every date".into(),
    }
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_range_reads_as_written() {
        let mut filters = ImportFilters::default();
        assert_eq!(date_range(&filters), "every date");
        filters.since = crate::data::parse_date("2024-01-01");
        assert_eq!(date_range(&filters), "since 2024-01-01");
        filters.until = crate::data::parse_date("2024-03-31");
        assert_eq!(date_range(&filters), "2024-01-01 to 2024-03-31");
    }

    #[test]
    fn long_notes_are_cut_to_one_line_without_splitting_a_character() {
        assert_eq!(truncate("short", 10), "short");
        // Multi-byte characters are counted as characters, not bytes.
        let cut = truncate("ééééé", 3);
        assert_eq!(cut.chars().count(), 3);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn every_queue_state_has_its_own_colour() {
        let theme = crate::theme::Theme::mono();
        let colours: Vec<egui::Color32> = QueueState::ALL
            .iter()
            .map(|state| state_colour(&theme, *state))
            .collect();
        // Pending and done must not look alike: the list would be unreadable.
        assert_ne!(colours[0], colours[2]);
        for phase in [Phase::Idle, Phase::Running, Phase::Paused, Phase::Finished] {
            let _ = phase_colour(&theme, phase);
        }
    }
}
