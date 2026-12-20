//! Additional interface: Calibration Tool.
//!
//! Three things live here, all of them backed by real measurements:
//!
//! 1. **Gauntlets.** Two ladder bots play each other a configurable number of
//!    games. The score becomes an Elo estimate with an interval at a
//!    confidence level the user chooses. Nothing is written unless the sample
//!    supports it.
//! 2. **Mapping updates.** A measured point replaces the provisional value in
//!    the rating map, and the before/after table shows exactly which bots
//!    changed and by how much.
//! 3. **Anchoring.** The player's own results against the ladder produce a
//!    performance rating; with their Chess.com and FIDE ratings entered, that
//!    one real data point re-anchors the whole map to their scale.
//!
//! The engine work runs on its own thread, so the board and the rest of the
//! shell stay responsive while a gauntlet plays.

use std::time::Duration;

use egui::{FontId, RichText, vec2};

use crate::app::App;
use crate::app::shell::page_header;
use crate::assets::fonts;
use crate::chess_core::pgn_date_from_unix;
use crate::data::ladder::Bot;
use crate::data::ratings::{RatingCurve, RatingPoint};
use crate::engine::{
    CalibrationReport, Gauntlet, GauntletConfig, GauntletEvent, MAX_MARGIN_FOR_MEASUREMENT,
    MIN_GAMES_FOR_MEASUREMENT, PairingResult, StrengthBand, StrengthPlan, apply_report,
    elo_from_score, expected_score, z_for_confidence,
};
use crate::jobs::Job;
use crate::ui::widgets::{self, ButtonKind};

const GAME_CHOICES: [u32; 4] = [8, 12, 20, 32];
const MOVE_CHOICES: [u64; 3] = [60, 120, 250];
const CONFIDENCE_CHOICES: [f64; 3] = [0.90, 0.95, 0.99];

/// Everything the calibration tool owns between frames.
pub struct CalibrationState {
    pub tested: i64,
    pub opponent: i64,
    games: usize,
    move_choice: usize,
    confidence: usize,
    run_id: Option<i64>,
    gauntlet: Option<Gauntlet>,
    progress: PairingResult,
    total: u32,
    pub report: Option<CalibrationReport>,
    error: Option<String>,
    chesscom_input: String,
    fide_input: String,
    map_job: Option<Job<Result<String, String>>>,
    map_busy: Option<&'static str>,
    /// Opening a calibration run row on a worker before the gauntlet starts.
    start_job: Option<Job<Result<OpenedRun, String>>>,
    start_request: Option<StartRequest>,
    /// Storing a finished gauntlet report and its map point on a worker.
    report_job: Option<Job<Result<String, String>>>,
    /// Storing or removing the player's anchor on a worker.
    anchor_job: Option<Job<Result<String, String>>>,
    /// Parsed calibration history, loaded and parsed off the interface thread.
    history: Vec<HistoryEntry>,
    history_profile: i64,
    history_generation: u64,
    history_loaded: bool,
    history_job: Option<Job<Result<LoadedHistory, String>>>,
    history_error: Option<String>,
}

type OpenedRun = (i64, Vec<RatingPoint>);
type LoadedHistory = (i64, u64, Vec<HistoryEntry>);

/// Everything needed to start a gauntlet once its run row is open.
struct StartRequest {
    binary: crate::engine::EngineBinary,
    config: GauntletConfig,
    anchor: u32,
    tested_blunder: f32,
    opponent_blunder: f32,
    total: u32,
}

/// One history row with its report already parsed on a worker.
#[derive(Clone)]
struct HistoryEntry {
    id: i64,
    started_at: i64,
    games: u32,
    finished: bool,
    tested_bot: Option<i64>,
    measured_elo: Option<u32>,
}

impl CalibrationState {
    pub fn new(ladder: &[Bot]) -> Self {
        // Default pairing: the weakest bot against one roughly 400 points up,
        // which is the gap a 12-game gauntlet can resolve.
        let tested = ladder.first().map(|b| b.id).unwrap_or(0);
        let base = ladder.first().map(|b| b.reference_elo).unwrap_or(800);
        let opponent = ladder
            .iter()
            .min_by_key(|b| (b.reference_elo as i64 - (base as i64 + 400)).unsigned_abs())
            .map(|b| b.id)
            .unwrap_or(tested);
        Self {
            tested,
            opponent,
            games: 1,
            move_choice: 1,
            confidence: 1,
            run_id: None,
            gauntlet: None,
            progress: PairingResult::default(),
            total: GAME_CHOICES[1],
            report: None,
            error: None,
            chesscom_input: String::new(),
            fide_input: String::new(),
            map_job: None,
            map_busy: None,
            start_job: None,
            start_request: None,
            report_job: None,
            anchor_job: None,
            history: Vec::new(),
            history_profile: 0,
            history_generation: 0,
            history_loaded: false,
            history_job: None,
            history_error: None,
        }
    }

    /// A visible loading label for whichever blocking operation is in flight.
    fn busy(&self) -> Option<&'static str> {
        if let Some(label) = self.map_busy {
            return Some(label);
        }
        if self.start_job.is_some() || self.start_request.is_some() {
            return Some("Opening calibration run…");
        }
        if self.report_job.is_some() {
            return Some("Saving gauntlet result…");
        }
        if self.anchor_job.is_some() {
            return Some("Saving anchor…");
        }
        if self.history_job.is_some() {
            return Some("Loading history…");
        }
        None
    }

    fn config(&self, ladder: &[Bot]) -> Option<GauntletConfig> {
        let tested = ladder.iter().find(|b| b.id == self.tested)?;
        let opponent = ladder.iter().find(|b| b.id == self.opponent)?;
        Some(GauntletConfig {
            tested_bot: Some(tested.id),
            tested_reference: tested.reference_elo,
            opponent_reference: opponent.reference_elo,
            games: GAME_CHOICES[self.games],
            move_ms: MOVE_CHOICES[self.move_choice],
            max_plies: 260,
            confidence: CONFIDENCE_CHOICES[self.confidence],
        })
    }

    fn running(&self) -> bool {
        self.gauntlet.is_some()
    }
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let ladder = app.db.ladder().unwrap_or_default();
    if app.calibration.is_none() {
        app.calibration = Some(CalibrationState::new(&ladder));
    }
    poll(app, ui);
    pump_jobs(app);
    pump_map_job(app);
    ensure_history(app);

    let range = app.engine.engine_info().and_then(|i| i.elo_range());
    let can_run = range.is_some() && app.engine.is_ready(crate::engine::EngineRole::Opponent);

    page_header(
        ui,
        &theme,
        "Calibration",
        "Measure the ladder against itself, then anchor the map to your own ratings.",
        |ui| {
            let busy = app.calibration.as_ref().and_then(|s| s.busy());
            if let Some(label) = busy {
                widgets::chip(ui, &theme, label, theme.text_dim.c());
            }
            let map_busy = app
                .calibration
                .as_ref()
                .is_some_and(|s| s.map_job.is_some());
            if widgets::button(ui, &theme, "Export map", ButtonKind::Secondary).clicked()
                && !map_busy
            {
                export_map(app, ui);
            }
            if widgets::button(ui, &theme, "Import map", ButtonKind::Secondary).clicked()
                && !map_busy
            {
                import_map(app, ui);
            }
        },
    );

    if ladder.is_empty() {
        widgets::card(ui, &theme, 18.0, |ui| {
            ui.label(
                RichText::new("The ladder is empty, so there is nothing to calibrate.")
                    .font(FontId::proportional(12.5))
                    .color(theme.text_dim.c()),
            );
        });
        return;
    }

    let total = ui.available_width();
    let rail_w = (total * 0.36).clamp(300.0, 400.0);
    let main_w = total - rail_w - widgets::GAP;

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(main_w);
            gauntlet_card(app, ui, &theme, &ladder, can_run, range);
            ui.add_space(widgets::GAP);
            result_card(app, ui, &theme, &ladder);
        });
        ui.add_space(widgets::GAP);
        ui.vertical(|ui| {
            ui.set_width(rail_w);
            anchor_card(app, ui, &theme, &ladder);
            ui.add_space(widgets::GAP);
            history_card(app, ui, &theme, &ladder);
        });
    });

    if app.calibration.as_ref().is_some_and(|s| s.running()) {
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
}

/// Drain the gauntlet channel. Persisting happens here, on the UI thread,
/// where the database handle lives.
fn poll(app: &mut App, ui: &egui::Ui) {
    let event = app.calibration.as_mut().and_then(|s| {
        let gauntlet = s.gauntlet.as_ref()?;
        gauntlet.rx.try_recv().ok()
    });
    let Some(event) = event else {
        return;
    };
    match event {
        GauntletEvent::Progress {
            played,
            total,
            result,
        } => {
            if let Some(state) = app.calibration.as_mut() {
                state.progress = result;
                state.total = total;
                let _ = played;
            }
            ui.ctx().request_repaint();
        }
        GauntletEvent::Finished(report) => {
            let run_id = app.calibration.as_mut().and_then(|s| {
                s.gauntlet = None;
                s.run_id.take()
            });
            let Some(run_id) = run_id else {
                return;
            };
            let report = *report;
            if let Some(state) = app.calibration.as_mut() {
                state.report = Some(report.clone());
            }
            let to_apply = report.clone();
            let job = app.db_job(move |db| match apply_report(db, run_id, &to_apply) {
                Ok(applied) => {
                    let message = match (applied.bot_updated, applied.point) {
                        (true, Some(point)) => format!(
                            "Measured {} for this bot; map point {} now calibrated (Chess.com {}, FIDE {})",
                            point.stockfish, point.stockfish, point.chesscom, point.fide
                        ),
                        (true, None) => "Measured the bot; the map already held that point".into(),
                        _ => "Run recorded. The sample was not strong enough to move any rating".into(),
                    };
                    Ok(message)
                }
                Err(e) => Err(format!("Could not store the run: {e}")),
            });
            if let Some(state) = app.calibration.as_mut() {
                state.report_job = Some(job);
            }
            ui.ctx().request_repaint();
        }
        GauntletEvent::Failed(message) => {
            if let Some(state) = app.calibration.as_mut() {
                state.gauntlet = None;
                state.run_id = None;
                state.error = Some(message.clone());
            }
            app.toast(format!("Gauntlet failed: {message}"), true);
            ui.ctx().request_repaint();
        }
    }
}

/// Poll the calibration screen's worker jobs and apply their results.
fn pump_jobs(app: &mut App) {
    let start_done = app.calibration.as_mut().and_then(|state| {
        let job = state.start_job.as_mut()?;
        let result = job.poll()?;
        state.start_job = None;
        Some(result)
    });
    if let Some(result) = start_done {
        let request = app
            .calibration
            .as_mut()
            .and_then(|state| state.start_request.take());
        match (result, request) {
            (Ok((run_id, before)), Some(request)) => {
                let gauntlet = crate::engine::spawn(
                    request.binary,
                    request.config,
                    before,
                    request.anchor,
                    request.tested_blunder,
                    request.opponent_blunder,
                );
                if let Some(state) = app.calibration.as_mut() {
                    state.gauntlet = Some(gauntlet);
                    state.run_id = Some(run_id);
                    state.progress = PairingResult::default();
                    state.total = request.total;
                    state.error = None;
                    state.report = None;
                }
                app.toast("Gauntlet started", false);
            }
            (Err(e), _) => app.toast(e, true),
            (Ok(_), None) => {}
        }
    }

    let report_done = app.calibration.as_mut().and_then(|state| {
        let job = state.report_job.as_mut()?;
        let result = job.poll()?;
        state.report_job = None;
        Some(result)
    });
    if let Some(result) = report_done {
        match result {
            Ok(message) => app.toast(message, false),
            Err(e) => app.toast(e, true),
        }
    }

    let anchor_done = app.calibration.as_mut().and_then(|state| {
        let job = state.anchor_job.as_mut()?;
        let result = job.poll()?;
        state.anchor_job = None;
        Some(result)
    });
    if let Some(result) = anchor_done {
        match result {
            Ok(message) => app.toast(message, false),
            Err(e) => app.toast(e, true),
        }
    }

    let history_done = app.calibration.as_mut().and_then(|state| {
        let job = state.history_job.as_mut()?;
        let result = job.poll()?;
        state.history_job = None;
        Some(result)
    });
    if let Some(result) = history_done {
        match result {
            Ok((profile, generation, entries)) => {
                if let Some(state) = app.calibration.as_mut() {
                    if profile == app.active_profile && state.history_generation == generation {
                        state.history = entries;
                        state.history_loaded = true;
                        state.history_error = None;
                    } else if profile == app.active_profile {
                        // A write landed while the history was loading: reload.
                        state.history_loaded = false;
                    }
                }
            }
            Err(e) => {
                if let Some(state) = app.calibration.as_mut() {
                    state.history_error = Some(e);
                    state.history_loaded = true;
                }
            }
        }
    }
}

enum CalibAction {
    Start,
    Stop,
    Toast(String, bool),
}

fn gauntlet_card(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    ladder: &[Bot],
    can_run: bool,
    range: Option<(i64, i64)>,
) {
    let running = app.calibration.as_ref().is_some_and(|s| s.running());
    let action = {
        let Some(state) = app.calibration.as_mut() else {
            return;
        };
        widgets::card(ui, theme, 18.0, |ui| {
            let mut action: Option<CalibAction> = None;

            widgets::section_label(ui, theme, "Bot versus bot gauntlet");
            ui.add_space(8.0);

            ui.columns(2, |cols| {
                bot_picker(
                    &mut cols[0],
                    theme,
                    "Tested bot",
                    ladder,
                    &mut state.tested,
                    "tested",
                );
                bot_picker(
                    &mut cols[1],
                    theme,
                    "Opponent",
                    ladder,
                    &mut state.opponent,
                    "opponent",
                );
            });
            ui.add_space(8.0);

            let tested = ladder.iter().find(|b| b.id == state.tested);
            let opponent = ladder.iter().find(|b| b.id == state.opponent);
            if let (Some(t), Some(o)) = (tested, opponent) {
                pairing_line(ui, theme, t, range, "plays");
                pairing_line(ui, theme, o, range, "against");
                if let Some(range) = range {
                    let (t_plan, o_plan) = (plan_for(t, range), plan_for(o, range));
                    let both_limited = t_plan.band == StrengthBand::Calibrated
                        && o_plan.band == StrengthBand::Calibrated;
                    if both_limited {
                        let gap = f64::from(o.reference_elo) - f64::from(t.reference_elo);
                        ui.label(
                            RichText::new(format!(
                                "Both play through the engine's limiter, so a {gap:+.0} Elo gap \
                                 implies a {:.0}% score for {}. Below that band the weakening \
                                 layer means the reference is nominal, so no expectation is shown.",
                                expected_score(gap) * 100.0,
                                t.name
                            ))
                            .font(fonts::mono(9.5))
                            .color(theme.text_dim.c()),
                        );
                    }
                }
                if t.id == o.id {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "A bot cannot calibrate itself: pick two different opponents.",
                        )
                        .font(FontId::proportional(11.0))
                        .color(theme.bad.c()),
                    );
                }
            }
            ui.add_space(10.0);

            let half = (ui.available_width() - widgets::GAP) * 0.5;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(half);
                    widgets::section_label(ui, theme, "Games");
                    let labels: Vec<String> = GAME_CHOICES.iter().map(|g| g.to_string()).collect();
                    let labels: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
                    let mut sel = state.games;
                    if widgets::segmented(
                        ui,
                        theme,
                        egui::Id::unique("calib-games"),
                        &labels,
                        &mut sel,
                    ) {
                        state.games = sel;
                    }
                });
                ui.add_space(widgets::GAP);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "Milliseconds per move");
                    let labels = ["60", "120", "250"];
                    let mut sel = state.move_choice;
                    if widgets::segmented(
                        ui,
                        theme,
                        egui::Id::unique("calib-ms"),
                        &labels,
                        &mut sel,
                    ) {
                        state.move_choice = sel;
                    }
                });
            });
            ui.add_space(8.0);

            widgets::section_label(ui, theme, "Confidence level");
            let labels = ["90%", "95%", "99%"];
            let mut sel = state.confidence;
            if widgets::segmented(ui, theme, egui::Id::unique("calib-conf"), &labels, &mut sel) {
                state.confidence = sel;
            }
            ui.add_space(4.0);

            let config = state.config(ladder);
            if let Some(c) = &config {
                let plies = 70.0;
                let secs = f64::from(c.games) * plies * (c.move_ms as f64 / 1000.0);
                ui.label(
                    RichText::new(format!(
                        "{} games per side at {} ms a move. Estimated {:.0} min at roughly {:.0} \
                         plies a game; a longer game is recorded as unfinished at {} plies.",
                        c.games / 2,
                        c.move_ms,
                        secs / 60.0,
                        plies,
                        c.max_plies
                    ))
                    .font(fonts::mono(10.0))
                    .color(theme.text_dim.c()),
                );
                ui.add_space(3.0);
                ui.label(
                    RichText::new(format!(
                        "A measured value needs at least {MIN_GAMES_FOR_MEASUREMENT} finished games \
                         and a {:.0}% interval no wider than ±{:.0} Elo. The multiplier is {:.3}, so a \
                         stricter level needs a bigger sample.",
                        c.confidence * 100.0,
                        MAX_MARGIN_FOR_MEASUREMENT,
                        z_for_confidence(c.confidence)
                    ))
                    .font(fonts::mono(10.0))
                    .color(theme.text_dim.c()),
                );
            }

            ui.add_space(12.0);
            if running {
                let played = state.progress.games;
                let total = state.total.max(1);
                widgets::progress(ui, theme, played as f32 / total as f32, 6.0);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{played} of {total} games finished"))
                            .font(fonts::mono(11.0))
                            .color(theme.text.c()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(score_line(&state.progress))
                                .font(fonts::mono(11.0))
                                .color(theme.text_dim.c()),
                        );
                    });
                });
                ui.add_space(8.0);
                if widgets::button(ui, theme, "Stop gauntlet", ButtonKind::Danger).clicked() {
                    action = Some(CalibAction::Stop);
                }
            } else {
                let pending = state.start_job.is_some()
                    || state.start_request.is_some()
                    || state.report_job.is_some();
                ui.horizontal(|ui| {
                    let distinct = state.tested != state.opponent;
                    let known = ladder.iter().any(|b| b.id == state.tested)
                        && ladder.iter().any(|b| b.id == state.opponent);
                    ui.add_enabled_ui(!pending, |ui| {
                        if widgets::button(ui, theme, "Run gauntlet", ButtonKind::Primary).clicked()
                        {
                            action = Some(if !can_run {
                                CalibAction::Toast("The engine is still starting".into(), true)
                            } else if !distinct || !known {
                                CalibAction::Toast("Pick two different bots first".into(), true)
                            } else {
                                CalibAction::Start
                            });
                        }
                    });
                    if pending {
                        ui.label(
                            RichText::new("finishing the previous result")
                                .font(fonts::mono(10.0))
                                .color(theme.text_dim.c()),
                        );
                    }
                    if !can_run {
                        ui.label(
                            RichText::new("engine starting")
                                .font(fonts::mono(10.0))
                                .color(theme.text_dim.c()),
                        );
                    }
                });
            }

            if let Some(error) = &state.error {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(error)
                        .font(FontId::proportional(11.0))
                        .color(theme.bad.c()),
                );
            }
            action
        })
    };

    match action {
        Some(CalibAction::Start) => start(app),
        Some(CalibAction::Stop) => {
            if let Some(g) = app.calibration.as_ref().and_then(|s| s.gauntlet.as_ref()) {
                g.stop();
            }
        }
        Some(CalibAction::Toast(message, error)) => app.toast(message, error),
        None => {}
    }
}

fn bot_picker(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    label: &str,
    ladder: &[Bot],
    value: &mut i64,
    id: &str,
) {
    widgets::section_label(ui, theme, label);
    let current = ladder
        .iter()
        .find(|b| b.id == *value)
        .map(|b| b.name.clone())
        .unwrap_or_else(|| "choose a bot".into());
    egui::ComboBox::from_id_salt(id)
        .selected_text(
            RichText::new(current)
                .font(fonts::heading(12.5))
                .color(theme.text.c()),
        )
        .width(ui.available_width().min(240.0))
        .show_ui(ui, |ui| {
            for bot in ladder {
                let label = format!("{} · SF {}", bot.name, bot.reference_elo);
                if widgets::selectable_row(ui, theme, *value == bot.id, &label).clicked() {
                    *value = bot.id;
                }
            }
        });
}

/// The plan a bot would play with, for the engine it is running on.
fn plan_for(bot: &Bot, range: (i64, i64)) -> StrengthPlan {
    let floor = range.0.clamp(0, u32::MAX as i64) as u32;
    StrengthPlan::for_bot(bot.reference_elo, bot.blunder_rate, Some(range), floor, 64)
}

/// One bot's configured strength on the gauntlet's two sides.
fn pairing_line(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    bot: &Bot,
    range: Option<(i64, i64)>,
    verb: &str,
) {
    let mechanism = match range {
        Some(range) => plan_for(bot, range).mechanism(),
        None => "engine starting".into(),
    };
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("{} {verb}", bot.name))
                .font(fonts::heading(11.5))
                .color(theme.text.c()),
        );
        ui.label(
            RichText::new(format!(
                "SF {} · Chess.com {} · FIDE {}",
                bot.reference_elo, bot.chesscom, bot.fide
            ))
            .font(fonts::mono(10.0))
            .color(theme.text_dim.c()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(mechanism)
                    .font(fonts::mono(9.5))
                    .color(theme.text_dim.c()),
            );
        });
    });
}

fn score_line(result: &PairingResult) -> String {
    format!(
        "{}W {}D {}L · {:.0}%",
        result.wins,
        result.draws,
        result.losses,
        result.score() * 100.0
    )
}

/// Keyboard actions for the Calibration tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalibrationKey {
    Start,
    Stop,
}

pub fn handle_shortcut(app: &mut App, key: CalibrationKey) {
    match key {
        CalibrationKey::Start => start(app),
        CalibrationKey::Stop => {
            if let Some(g) = app.calibration.as_ref().and_then(|s| s.gauntlet.as_ref()) {
                g.stop();
            }
        }
    }
}

/// Launch the configured gauntlet on its own thread and open a run row.
fn start(app: &mut App) {
    let ladder = app.db.ladder().unwrap_or_default();
    let Some((config, tested_blunder, opponent_blunder, anchor)) = ({
        let state = app.calibration.as_ref();
        state.and_then(|state| {
            let config = state.config(&ladder)?;
            let tested = ladder.iter().find(|b| b.id == state.tested)?;
            let opponent = ladder.iter().find(|b| b.id == state.opponent)?;
            Some((
                config,
                tested.blunder_rate,
                opponent.blunder_rate,
                opponent.display_elo(),
            ))
        })
    }) else {
        app.toast("Pick two different bots first", true);
        return;
    };

    let Some(binary) = app
        .engine
        .engine_info()
        .map(|i| crate::engine::EngineBinary {
            path: i.path.clone(),
            bundled: i.bundled,
        })
    else {
        app.toast("The engine is still starting", true);
        return;
    };

    if app
        .calibration
        .as_ref()
        .is_some_and(|state| state.start_job.is_some() || state.report_job.is_some())
    {
        return;
    }
    let total = app
        .calibration
        .as_ref()
        .map(|state| GAME_CHOICES[state.games])
        .unwrap_or(GAME_CHOICES[1]);
    let profile = app.active_profile;
    let job = app.db_job(move |db| {
        let run_id = db
            .start_calibration_run(profile)
            .map_err(|e| format!("Could not open a calibration run: {e}"))?;
        let before = db
            .rating_curve()
            .map(|c| c.points().to_vec())
            .unwrap_or_default();
        Ok((run_id, before))
    });
    if let Some(state) = app.calibration.as_mut() {
        state.start_request = Some(StartRequest {
            binary,
            config,
            anchor,
            tested_blunder,
            opponent_blunder,
            total,
        });
        state.start_job = Some(job);
    }
}

fn result_card(app: &mut App, ui: &mut egui::Ui, theme: &crate::theme::Theme, ladder: &[Bot]) {
    let Some(report) = app.calibration.as_ref().and_then(|s| s.report.clone()) else {
        widgets::card(ui, theme, 18.0, |ui| {
            widgets::section_label(ui, theme, "Result");
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "No run in this session yet. A finished gauntlet writes its score, its Elo \
                     estimate with an interval, and the map change it caused here.",
                )
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
            );
        });
        return;
    };

    let after_curve = app.db.rating_curve().unwrap_or_default();
    let before_curve = RatingCurve::new(report.before.clone());
    let tested = report
        .config
        .tested_bot
        .and_then(|id| ladder.iter().find(|b| b.id == id));

    widgets::card(ui, theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Last run");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::chip(
                    ui,
                    theme,
                    &format!("{:.0}% confidence", report.config.confidence * 100.0),
                    theme.text_dim.c(),
                );
            });
        });
        ui.add_space(8.0);

        let width = ui.available_width();
        ui.horizontal_top(|ui| {
            let measured = report
                .measured_elo
                .map(|e| e.to_string())
                .unwrap_or_else(|| "not available".into());
            let interval = report
                .margin
                .map(|m| format!("±{m:.0}"))
                .unwrap_or_else(|| "not available".into());
            ui.allocate_ui_with_layout(
                vec2(width * 0.30, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| metric(ui, theme, "Score", &score_line(&report.result)),
            );
            ui.allocate_ui_with_layout(
                vec2(width * 0.22, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| metric(ui, theme, "Elo gap", &format!("{:+.0}", report.elo_gap())),
            );
            ui.allocate_ui_with_layout(
                vec2(width * 0.22, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| metric(ui, theme, "Measured", &measured),
            );
            ui.allocate_ui_with_layout(
                vec2(width * 0.22, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| metric(ui, theme, "Interval", &interval),
            );
        });
        ui.add_space(10.0);
        ui.label(
            RichText::new(&report.note)
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );

        if let Some(elo) = report.measured_elo {
            ui.add_space(12.0);
            widgets::section_label(ui, theme, "Before and after");
            ui.add_space(6.0);
            egui::Grid::new("calib-before-after")
                .num_columns(4)
                .spacing(vec2(18.0, 6.0))
                .show(ui, |ui| {
                    for head in ["", "Stockfish", "Chess.com", "FIDE"] {
                        ui.label(
                            RichText::new(head)
                                .font(fonts::mono(9.5))
                                .color(theme.text_dim.c()),
                        );
                    }
                    ui.end_row();

                    let before_triple = before_curve
                        .triple(report.config.tested_reference)
                        .unwrap_or((
                            report.config.tested_reference,
                            report.config.tested_reference,
                            report.config.tested_reference,
                        ));
                    row(
                        ui,
                        theme,
                        "before",
                        report.config.tested_reference,
                        before_triple,
                        false,
                    );

                    let after_triple = after_curve.triple(elo).unwrap_or((elo, elo, elo));
                    row(ui, theme, "after", elo, after_triple, true);
                });
            ui.add_space(6.0);
            let anchor_note = match tested {
                Some(b) => format!(
                    "{} now displays the measured rating; the map is pinned at Stockfish {elo}.",
                    b.name
                ),
                None => format!("The map is pinned at Stockfish {elo}."),
            };
            ui.label(
                RichText::new(anchor_note)
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
            ui.label(
                RichText::new(format!(
                    "Opponent anchored at {} Stockfish; every Chess.com and FIDE column is \
                     recomputed from the map on read.",
                    report.opponent_anchor
                ))
                .font(fonts::mono(9.5))
                .color(theme.text_dim.c()),
            );
        }
    });
}

fn metric(ui: &mut egui::Ui, theme: &crate::theme::Theme, label: &str, value: &str) {
    ui.label(
        RichText::new(label)
            .font(FontId::proportional(9.5))
            .color(theme.text_dim.c()),
    );
    ui.label(
        RichText::new(value)
            .font(fonts::mono(14.0))
            .color(theme.text.c()),
    );
}

fn row(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    label: &str,
    stockfish: u32,
    triple: (u32, u32, u32),
    highlight: bool,
) {
    let colour = if highlight {
        theme.accent.c()
    } else {
        theme.text_dim.c()
    };
    ui.label(RichText::new(label).font(fonts::mono(10.0)).color(colour));
    for value in [stockfish, triple.1, triple.2] {
        ui.label(
            RichText::new(value.to_string())
                .font(fonts::mono(11.0))
                .color(if highlight {
                    theme.text.c()
                } else {
                    theme.text_dim.c()
                }),
        );
    }
    ui.end_row();
}

/// The player's performance against ladder bots, from games they actually
/// finished. Bots are weighted by the games played against them, and a clean
/// sweep or a whitewash is a bound rather than a rating, so those are left out
/// of the estimate instead of being clamped into a fake number.
struct Performance {
    elo: u32,
    games: u32,
    opponents: usize,
}

fn player_performance(app: &App, ladder: &[Bot]) -> Option<Performance> {
    let played = app.db.played_bots(app.active_profile).ok()?;
    let mut weight = 0.0f64;
    let mut total = 0.0f64;
    let mut games = 0u32;
    let mut opponents = 0usize;
    for (bot_id, wins, draws, losses) in played {
        let Some(bot) = ladder.iter().find(|b| b.id == bot_id) else {
            continue;
        };
        let n = wins + draws + losses;
        if n == 0 {
            continue;
        }
        let score = (f64::from(wins) + 0.5 * f64::from(draws)) / f64::from(n);
        // 0% or 100% only bounds the difference; it cannot set a rating.
        if score <= 0.0 || score >= 1.0 {
            continue;
        }
        // The strength that was actually faced is the configured reference,
        // not the display value: that is what set the engine's strength.
        total += f64::from(n) * (f64::from(bot.reference_elo) + elo_from_score(score));
        weight += f64::from(n);
        games += n;
        opponents += 1;
    }
    if games < MIN_GAMES_FOR_MEASUREMENT || weight <= 0.0 {
        return None;
    }
    let elo = (total / weight).round().clamp(100.0, 4000.0) as u32;
    Some(Performance {
        elo,
        games,
        opponents,
    })
}

enum AnchorAction {
    Apply { chesscom: u32, fide: u32 },
    Clear,
    Toast(String),
}

fn anchor_card(app: &mut App, ui: &mut egui::Ui, theme: &crate::theme::Theme, ladder: &[Bot]) {
    let performance = player_performance(app, ladder);
    let (played_games, played_bots) = played_totals(app, ladder);
    let stored = app.db.anchor(app.active_profile).ok().flatten();
    let Some(state) = app.calibration.as_mut() else {
        return;
    };
    if state.chesscom_input.is_empty()
        && state.fide_input.is_empty()
        && let Some(a) = stored
    {
        state.chesscom_input = a.chesscom.to_string();
        state.fide_input = a.fide.to_string();
    }

    let mut action: Option<AnchorAction> = None;
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Your anchor");
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Enter the ratings you hold elsewhere. Together with your results against the \
                 ladder, one real data point re-anchors the map to your scale.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);

        let (chesscom, fide) = anchor_inputs(ui, theme, state);

        ui.add_space(10.0);
        widgets::divider(ui, theme);
        ui.add_space(8.0);

        match &performance {
            Some(p) => {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Performance")
                            .font(FontId::proportional(10.5))
                            .color(theme.text_dim.c()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("SF {}", p.elo))
                                .font(fonts::mono(15.0))
                                .color(theme.text.c()),
                        );
                    });
                });
                ui.label(
                    RichText::new(format!(
                        "from {} finished games against {} {}",
                        p.games,
                        p.opponents,
                        if p.opponents == 1 { "bot" } else { "bots" }
                    ))
                    .font(fonts::mono(9.5))
                    .color(theme.text_dim.c()),
                );
            }
            None => {
                let (games, bots) = (played_games, played_bots);
                ui.label(
                    RichText::new(format!(
                        "{games} finished games against {bots} {}: {MIN_GAMES_FOR_MEASUREMENT} are \
                         needed, and a sweep in either direction does not count.",
                        if bots == 1 { "bot" } else { "bots" }
                    ))
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
                );
            }
        }

        ui.add_space(10.0);
        let anchor_busy = state.anchor_job.is_some();
        ui.horizontal(|ui| {
            let ready = performance.is_some() && chesscom.is_some() && fide.is_some();
            ui.add_enabled_ui(!anchor_busy, |ui| {
                if widgets::button(ui, theme, "Apply anchor", ButtonKind::Secondary).clicked() {
                    action = Some(match (performance.is_some(), chesscom, fide) {
                        (true, Some(c), Some(f)) => AnchorAction::Apply { chesscom: c, fide: f },
                        (false, ..) => AnchorAction::Toast(format!(
                            "Play at least {MIN_GAMES_FOR_MEASUREMENT} finished games against the ladder before anchoring"
                        )),
                        _ => AnchorAction::Toast(
                            "Both ratings must be numbers between 100 and 4000".into(),
                        ),
                    });
                }
                if stored.is_some()
                    && widgets::button(ui, theme, "Remove", ButtonKind::Ghost).clicked()
                {
                    action = Some(AnchorAction::Clear);
                }
            });
            if anchor_busy {
                ui.label(
                    RichText::new("saving anchor…")
                        .font(fonts::mono(9.0))
                        .color(theme.text_dim.c()),
                );
            }
            if !ready {
                ui.label(
                    RichText::new("needs a performance rating and both inputs")
                        .font(fonts::mono(9.0))
                        .color(theme.text_dim.c()),
                );
            }
        });

        if let Some(a) = stored {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "Stored anchor: SF {} · Chess.com {} · FIDE {} · {} games",
                    a.stockfish, a.chesscom, a.fide, a.games
                ))
                .font(fonts::mono(9.5))
                .color(theme.text_dim.c()),
            );
        }
    });

    let Some(action) = action else {
        return;
    };
    match action {
        AnchorAction::Toast(message) => app.toast(message, true),
        AnchorAction::Clear => {
            if app
                .calibration
                .as_ref()
                .is_some_and(|state| state.anchor_job.is_some())
            {
                return;
            }
            let profile = app.active_profile;
            let job = app.db_job(move |db| {
                db.clear_anchor(profile)
                    .map(|_| "Anchor removed; the map keeps its points".to_string())
                    .map_err(|e| format!("Could not remove the anchor: {e}"))
            });
            if let Some(state) = app.calibration.as_mut() {
                state.anchor_job = Some(job);
            }
        }
        AnchorAction::Apply { chesscom, fide } => {
            if app
                .calibration
                .as_ref()
                .is_some_and(|state| state.anchor_job.is_some())
            {
                return;
            }
            let Some(p) = performance else {
                app.toast(
                    format!(
                        "Play at least {MIN_GAMES_FOR_MEASUREMENT} finished games against the ladder first"
                    ),
                    true,
                );
                return;
            };
            if !(100..=4000).contains(&chesscom) || !(100..=4000).contains(&fide) {
                app.toast("Both ratings must be between 100 and 4000", true);
                return;
            }
            let (elo, games) = (p.elo, p.games);
            let profile = app.active_profile;
            let job = app.db_job(move |db| {
                let point = RatingPoint {
                    stockfish: elo,
                    chesscom,
                    fide,
                    calibrated: true,
                };
                let mut curve = db.rating_curve().unwrap_or_default();
                curve.set(point);
                // Never write a point that would make the map inconsistent.
                curve
                    .validate()
                    .map_err(|e| format!("That anchor breaks the map: {e}"))?;
                let anchor = crate::data::calibration::Anchor {
                    stockfish: elo,
                    chesscom,
                    fide,
                    games,
                };
                db.set_rating_point(point)
                    .and_then(|_| db.set_anchor(profile, anchor))
                    .map(|_| {
                        format!("Map anchored at SF {elo} for Chess.com {chesscom} and FIDE {fide}")
                    })
                    .map_err(|e| format!("Could not store the anchor: {e}"))
            });
            if let Some(state) = app.calibration.as_mut() {
                state.anchor_job = Some(job);
            }
        }
    }
}

fn anchor_inputs(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    state: &mut CalibrationState,
) -> (Option<u32>, Option<u32>) {
    let parse = |ui: &mut egui::Ui, label: &str, buf: &mut String| -> Option<u32> {
        ui.label(
            RichText::new(label)
                .font(FontId::proportional(10.5))
                .color(theme.text_dim.c()),
        );
        let width = ui.available_width();
        widgets::text_field_sized(ui, theme, buf, "e.g. 1250", false, width);
        buf.trim()
            .parse::<u32>()
            .ok()
            .filter(|v| (100..=4000).contains(v))
    };
    let chesscom = parse(ui, "Chess.com rating", &mut state.chesscom_input);
    ui.add_space(6.0);
    let fide = parse(ui, "FIDE rating", &mut state.fide_input);
    (chesscom, fide)
}

/// Every finished game and distinct opponent for this profile.
fn played_totals(app: &App, ladder: &[Bot]) -> (u32, usize) {
    let played = app.db.played_bots(app.active_profile).unwrap_or_default();
    let mut games = 0;
    let mut bots = 0;
    for (id, w, d, l) in played {
        if ladder.iter().any(|b| b.id == id) {
            games += w + d + l;
            if w + d + l > 0 {
                bots += 1;
            }
        }
    }
    (games, bots)
}

/// Keep the parsed history fresh whenever the profile or any database write
/// changes, doing the read and JSON parse on a worker.
fn ensure_history(app: &mut App) {
    let profile = app.active_profile;
    let generation = crate::data::mutation_generation();
    let should_load = {
        let Some(state) = app.calibration.as_mut() else {
            return;
        };
        if state.history_profile != profile {
            state.history_profile = profile;
            state.history_loaded = false;
            state.history.clear();
            state.history_job = None;
            state.history_error = None;
        }
        if state.history_job.is_some() {
            return;
        }
        if state.history_loaded && state.history_generation == generation {
            return;
        }
        state.history_generation = generation;
        true
    };
    if !should_load {
        return;
    }
    let job = app.db_job(move |db| {
        let runs = db
            .calibration_runs(profile, 6)
            .map_err(|e| format!("Could not read calibration history: {e}"))?;
        let entries = runs
            .into_iter()
            .map(|run| {
                let report: Option<CalibrationReport> = run
                    .result_json
                    .as_deref()
                    .and_then(|j| serde_json::from_str(j).ok());
                HistoryEntry {
                    id: run.id,
                    started_at: run.started_at,
                    games: run.games,
                    finished: run.finished_at.is_some(),
                    tested_bot: report.as_ref().and_then(|r| r.config.tested_bot),
                    measured_elo: report.as_ref().and_then(|r| r.measured_elo),
                }
            })
            .collect::<Vec<_>>();
        Ok((profile, generation, entries))
    });
    if let Some(state) = app.calibration.as_mut() {
        state.history_job = Some(job);
    }
}

fn history_card(app: &mut App, ui: &mut egui::Ui, theme: &crate::theme::Theme, ladder: &[Bot]) {
    let (runs, loading, error) = app
        .calibration
        .as_ref()
        .map(|state| {
            (
                state.history.clone(),
                state.history_job.is_some() || !state.history_loaded,
                state.history_error.clone(),
            )
        })
        .unwrap_or_default();
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "History");
        ui.add_space(6.0);
        if let Some(error) = error {
            ui.label(
                RichText::new(error)
                    .font(FontId::proportional(11.0))
                    .color(theme.bad.c()),
            );
            return;
        }
        if runs.is_empty() && loading {
            ui.label(
                RichText::new("Loading calibration history…")
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        if runs.is_empty() {
            ui.label(
                RichText::new("No calibration runs stored for this profile.")
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        for run in runs {
            let name = run
                .tested_bot
                .and_then(|id| ladder.iter().find(|b| b.id == id))
                .map(|b| b.name.clone())
                .unwrap_or_else(|| format!("run #{}", run.id));
            let measured = run
                .measured_elo
                .map(|e| format!("SF {e}"))
                .unwrap_or_else(|| "no rating".into());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(name)
                            .font(FontId::proportional(11.5))
                            .color(theme.text.c()),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {} games{}",
                            pgn_date_from_unix(run.started_at.max(0) as u64),
                            run.games,
                            if run.finished { "" } else { " · unfinished" }
                        ))
                        .font(fonts::mono(9.5))
                        .color(theme.text_dim.c()),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(measured).font(fonts::mono(10.5)).color(
                        if run.measured_elo.is_some() {
                            theme.text.c()
                        } else {
                            theme.text_dim.c()
                        },
                    ));
                });
            });
            ui.add_space(4.0);
            widgets::divider(ui, theme);
            ui.add_space(4.0);
        }
    });
}

fn pump_map_job(app: &mut App) {
    let done = app.calibration.as_mut().and_then(|state| {
        let job = state.map_job.as_mut()?;
        let result = job.poll()?;
        state.map_job = None;
        state.map_busy = None;
        Some(result)
    });
    match done {
        Some(Ok(message)) => app.toast(message, false),
        Some(Err(e)) => app.toast(e, true),
        None => {}
    }
}

fn export_map(app: &mut App, ui: &egui::Ui) {
    if app
        .calibration
        .as_ref()
        .is_some_and(|s| s.map_job.is_some())
    {
        return;
    }
    let name = format!(
        "rating-map-{}.json",
        pgn_date_from_unix(crate::data::now() as u64)
    );
    let Some(path) = rfd::FileDialog::new()
        .set_file_name(&name)
        .add_filter("JSON", &["json"])
        .save_file()
    else {
        return;
    };
    let job = app.db_job(move |db| {
        let json = db
            .export_rating_map("exported from the calibration tool")
            .map_err(|e| format!("Could not read the map: {e}"))?;
        std::fs::write(&path, json.as_bytes())
            .map_err(|e| format!("Could not write the map: {e}"))?;
        Ok(format!("Saved {}", path.display()))
    });
    if let Some(state) = app.calibration.as_mut() {
        state.map_job = Some(job);
        state.map_busy = Some("Exporting map…");
    }
    ui.ctx().request_repaint();
}

fn import_map(app: &mut App, ui: &egui::Ui) {
    if app
        .calibration
        .as_ref()
        .is_some_and(|s| s.map_job.is_some())
    {
        return;
    }
    let Some(path) = rfd::FileDialog::new()
        .add_filter("JSON", &["json"])
        .pick_file()
    else {
        return;
    };
    let job = app.db_job(move |db| {
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("Could not read that file: {e}"))?;
        // The import validates the whole file before writing anything.
        let n = db
            .import_rating_map(&text)
            .map_err(|e| format!("Import rejected: {e}"))?;
        Ok(format!("Imported {n} mapping points"))
    });
    if let Some(state) = app.calibration.as_mut() {
        state.map_job = Some(job);
        state.map_busy = Some("Importing map…");
    }
    ui.ctx().request_repaint();
}
