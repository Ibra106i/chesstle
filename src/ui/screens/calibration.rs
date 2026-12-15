//! Additional interface — Calibration Tool.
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

use crate::app::shell::page_header;
use crate::app::App;
use crate::assets::fonts;
use crate::chess_core::pgn_date_from_unix;
use crate::data::ladder::Bot;
use crate::data::ratings::{RatingCurve, RatingPoint};
use crate::engine::{
    apply_report, elo_from_score, expected_score, z_for_confidence, CalibrationReport, Gauntlet,
    GauntletConfig, GauntletEvent, PairingResult, StrengthBand, StrengthPlan,
    MAX_MARGIN_FOR_MEASUREMENT, MIN_GAMES_FOR_MEASUREMENT,
};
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
        }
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

    let range = app.engine.engine_info().and_then(|i| i.elo_range());
    let can_run = range.is_some() && app.engine.is_ready(crate::engine::EngineRole::Opponent);

    page_header(
        ui,
        &theme,
        "Calibration",
        "Measure the ladder against itself, then anchor the map to your own ratings.",
        |ui| {
            if widgets::button(ui, &theme, "Export map", ButtonKind::Secondary).clicked() {
                export_map(app, ui);
            }
            if widgets::button(ui, &theme, "Import map", ButtonKind::Secondary).clicked() {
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
            let run_id = app
                .calibration
                .as_mut()
                .map(|s| {
                    s.gauntlet = None;
                    s.run_id.take()
                })
                .flatten();
            let Some(run_id) = run_id else {
                return;
            };
            match apply_report(&app.db, run_id, &report) {
                Ok(applied) => {
                    let message = match (applied.bot_updated, applied.point) {
                        (true, Some(point)) => format!(
                            "Measured {} for this bot; map point {} now calibrated (Chess.com {}, FIDE {})",
                            point.stockfish, point.stockfish, point.chesscom, point.fide
                        ),
                        (true, None) => "Measured the bot; the map already held that point".into(),
                        _ => "Run recorded. The sample was not strong enough to move any rating".into(),
                    };
                    app.toast(message, false);
                }
                Err(e) => app.toast(format!("Could not store the run: {e}"), true),
            }
            if let Some(state) = app.calibration.as_mut() {
                state.report = Some(*report);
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
                bot_picker(&mut cols[0], theme, "Tested bot", ladder, &mut state.tested, "tested");
                bot_picker(&mut cols[1], theme, "Opponent", ladder, &mut state.opponent, "opponent");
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
                        RichText::new("A bot cannot calibrate itself: pick two different opponents.")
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
                    if widgets::segmented(ui, theme, egui::Id::unique("calib-games"), &labels, &mut sel)
                    {
                        state.games = sel;
                    }
                });
                ui.add_space(widgets::GAP);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    widgets::section_label(ui, theme, "Milliseconds per move");
                    let labels = ["60", "120", "250"];
                    let mut sel = state.move_choice;
                    if widgets::segmented(ui, theme, egui::Id::unique("calib-ms"), &labels, &mut sel) {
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
                ui.horizontal(|ui| {
                    let distinct = state.tested != state.opponent;
                    let known = ladder.iter().any(|b| b.id == state.tested)
                        && ladder.iter().any(|b| b.id == state.opponent);
                    if widgets::button(ui, theme, "Run gauntlet", ButtonKind::Primary).clicked() {
                        action = Some(if !can_run {
                            CalibAction::Toast("The engine is still starting".into(), true)
                        } else if !distinct || !known {
                            CalibAction::Toast("Pick two different bots first".into(), true)
                        } else {
                            CalibAction::Start
                        });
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
                ui.selectable_value(
                    value,
                    bot.id,
                    format!("{} · SF {}", bot.name, bot.reference_elo),
                );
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
                    .color(theme.accent.c()),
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

    let Some(binary) = app.engine.engine_info().map(|i| crate::engine::EngineBinary {
        path: i.path.clone(),
        bundled: i.bundled,
    }) else {
        app.toast("The engine is still starting", true);
        return;
    };

    let run_id = match app.db.start_calibration_run(app.active_profile) {
        Ok(id) => id,
        Err(e) => {
            app.toast(format!("Could not open a calibration run: {e}"), true);
            return;
        }
    };
    let before = app
        .db
        .rating_curve()
        .map(|c| c.points().to_vec())
        .unwrap_or_default();

    let gauntlet = crate::engine::spawn(
        binary,
        config,
        before,
        anchor,
        tested_blunder,
        opponent_blunder,
    );
    if let Some(state) = app.calibration.as_mut() {
        state.gauntlet = Some(gauntlet);
        state.run_id = Some(run_id);
        state.progress = PairingResult::default();
        state.total = GAME_CHOICES[state.games];
        state.error = None;
        state.report = None;
    }
    app.toast("Gauntlet started", false);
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
                    theme.accent.c(),
                );
            });
        });
        ui.add_space(8.0);

        ui.columns(4, |cols| {
            metric(&mut cols[0], theme, "Score", &score_line(&report.result));
            metric(
                &mut cols[1],
                theme,
                "Elo gap",
                &format!("{:+.0}", report.elo_gap()),
            );
            metric(
                &mut cols[2],
                theme,
                "Measured",
                &report
                    .measured_elo
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "—".into()),
            );
            metric(
                &mut cols[3],
                theme,
                "Interval",
                &report
                    .margin
                    .map(|m| format!("±{m:.0}"))
                    .unwrap_or_else(|| "—".into()),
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
                    row(ui, theme, "before", report.config.tested_reference, before_triple, false);

                    let after_triple = after_curve
                        .triple(elo)
                        .unwrap_or((elo, elo, elo));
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
                .color(if highlight { theme.text.c() } else { theme.text_dim.c() }),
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
    if state.chesscom_input.is_empty() && state.fide_input.is_empty() {
        if let Some(a) = stored {
            state.chesscom_input = a.chesscom.to_string();
            state.fide_input = a.fide.to_string();
        }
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
                                .color(theme.accent.c()),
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
                        "{games} finished games against {bots} {} — {MIN_GAMES_FOR_MEASUREMENT} are \
                         needed, and a sweep in either direction does not count.",
                        if bots == 1 { "bot" } else { "bots" }
                    ))
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
                );
            }
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let ready = performance.is_some() && chesscom.is_some() && fide.is_some();
            if widgets::button(ui, theme, "Apply anchor", ButtonKind::Primary).clicked() {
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
        AnchorAction::Clear => match app.db.clear_anchor(app.active_profile) {
            Ok(()) => app.toast("Anchor removed; the map keeps its points", false),
            Err(e) => app.toast(format!("Could not remove the anchor: {e}"), true),
        },
        AnchorAction::Apply { chesscom, fide } => {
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
            let point = RatingPoint {
                stockfish: p.elo,
                chesscom,
                fide,
                calibrated: true,
            };
            let mut curve = app.db.rating_curve().unwrap_or_default();
            curve.set(point);
            // Never write a point that would make the map inconsistent.
            if let Err(e) = curve.validate() {
                app.toast(format!("That anchor breaks the map: {e}"), true);
                return;
            }
            let anchor = crate::data::calibration::Anchor {
                stockfish: p.elo,
                chesscom,
                fide,
                games: p.games,
            };
            let written = app.db.set_rating_point(point);
            let written = written.and_then(|_| app.db.set_anchor(app.active_profile, anchor));
            match written {
                Ok(()) => app.toast(
                    format!("Map anchored at SF {} → Chess.com {chesscom}, FIDE {fide}", p.elo),
                    false,
                ),
                Err(e) => app.toast(format!("Could not store the anchor: {e}"), true),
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
        ui.add(
            egui::TextEdit::singleline(buf)
                .desired_width(ui.available_width())
                .font(fonts::mono(12.0))
                .hint_text("e.g. 1250"),
        );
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

fn history_card(app: &mut App, ui: &mut egui::Ui, theme: &crate::theme::Theme, ladder: &[Bot]) {
    let runs = app.db.calibration_runs(app.active_profile, 6).unwrap_or_default();
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "History");
        ui.add_space(6.0);
        if runs.is_empty() {
            ui.label(
                RichText::new("No calibration runs stored for this profile.")
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        for run in runs {
            let report: Option<CalibrationReport> = run
                .result_json
                .as_deref()
                .and_then(|j| serde_json::from_str(j).ok());
            let name = report
                .as_ref()
                .and_then(|r| r.config.tested_bot)
                .and_then(|id| ladder.iter().find(|b| b.id == id))
                .map(|b| b.name.clone())
                .unwrap_or_else(|| format!("run #{}", run.id));
            let measured = report
                .as_ref()
                .and_then(|r| r.measured_elo)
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
                            if run.finished_at.is_some() {
                                ""
                            } else {
                                " · unfinished"
                            }
                        ))
                        .font(fonts::mono(9.5))
                        .color(theme.text_dim.c()),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(measured)
                            .font(fonts::mono(10.5))
                            .color(if report.as_ref().is_some_and(|r| r.measured_elo.is_some()) {
                                theme.accent.c()
                            } else {
                                theme.text_dim.c()
                            }),
                    );
                });
            });
            ui.add_space(4.0);
            widgets::divider(ui, theme);
            ui.add_space(4.0);
        }
    });
}

fn export_map(app: &mut App, ui: &egui::Ui) {
    let json = match app.db.export_rating_map("exported from the calibration tool") {
        Ok(j) => j,
        Err(e) => {
            app.toast(format!("Could not read the map: {e}"), true);
            return;
        }
    };
    let name = format!("rating-map-{}.json", pgn_date_from_unix(crate::data::now() as u64));
    let Some(path) = rfd::FileDialog::new()
        .set_file_name(&name)
        .add_filter("JSON", &["json"])
        .save_file()
    else {
        return;
    };
    match std::fs::write(&path, json.as_bytes()) {
        Ok(()) => app.toast(format!("Saved {}", path.display()), false),
        Err(e) => app.toast(format!("Could not write the map: {e}"), true),
    }
    ui.ctx().request_repaint();
}

fn import_map(app: &mut App, ui: &egui::Ui) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("JSON", &["json"])
        .pick_file()
    else {
        return;
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            app.toast(format!("Could not read that file: {e}"), true);
            return;
        }
    };
    // The import validates the whole file before writing anything.
    match app.db.import_rating_map(&text) {
        Ok(n) => app.toast(format!("Imported {n} mapping points"), false),
        Err(e) => app.toast(format!("Import rejected: {e}"), true),
    }
    ui.ctx().request_repaint();
}
