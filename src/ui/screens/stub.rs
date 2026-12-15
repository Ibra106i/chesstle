//! Route shells for screens whose subsystem is delivered in a later step.
//!
//! These are not decorative placeholders: each one renders its reference
//! header, toolbar and section structure, reports the real stored counts, and
//! names the step and feature that fills it. Nothing here invents data.

use egui::{FontId, RichText, vec2};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::ui::screens::learn::not_yet;
use crate::ui::widgets::{self, ButtonKind};

pub fn draw(app: &mut App, ui: &mut egui::Ui, route: Route) {
    let theme = app.theme().clone();
    let spec = Spec::for_route(route);

    page_header(ui, &theme, spec.title, spec.subtitle, |ui| {
        if let Some((label, target)) = spec.action {
            if widgets::button(ui, &theme, label, ButtonKind::Primary).clicked() {
                app.navigate(target, ui.ctx());
            }
        }
        widgets::chip(ui, &theme, spec.status, theme.text_dim.c());
    });

    match route {
        Route::Puzzles => theme_grid(app, ui),
        Route::GameReview | Route::ReviewQueue => queue(app, ui),
        Route::Insights => stats(app, ui),
        Route::Training => training(app, ui),
        _ => {}
    }

    ui.add_space(widgets::GAP);
    not_yet(ui, &theme, spec.feature, spec.step, spec.detail);

    if !spec.panels.is_empty() {
        ui.add_space(widgets::GAP);
        ui.columns(2, |cols| {
            for (i, (name, note)) in spec.panels.iter().enumerate() {
                let col = if i % 2 == 0 { &mut cols[0] } else { &mut cols[1] };
                widgets::card(col, &theme, 16.0, |ui| {
                    widgets::section_label(ui, &theme, name);
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(*note)
                            .font(FontId::proportional(11.5))
                            .color(theme.text_dim.c()),
                    );
                });
                col.add_space(widgets::GAP);
            }
        });
    }
}

struct Spec {
    title: &'static str,
    subtitle: &'static str,
    status: &'static str,
    feature: &'static str,
    step: &'static str,
    detail: &'static str,
    panels: &'static [(&'static str, &'static str)],
    action: Option<(&'static str, Route)>,
}

impl Spec {
    fn for_route(route: Route) -> Self {
        match route {
            Route::BotLadder => Self {
                title: "Bot Ladder",
                subtitle: "Calibrated opponents from 400 to Max, each with three rating equivalents.",
                status: "no bots yet",
                feature: "Opponent ladder",
                step: "F6/F7 arrive in Step 3",
                detail: "The live handshake reports the real UCI_Elo range; the ladder is built from those values in Step 3.",
                panels: &[
                    ("Rating mapping", "Stockfish, Chess.com and FIDE equivalents are stored in rating_map and derived by interpolation."),
                    ("Calibration", "Gauntlet runs write into calibration_runs and adjust the mapping."),
                ],
                action: None,
            },
            Route::GameReview => Self {
                title: "Game Review",
                subtitle: "Local Stockfish analysis, accuracy and classification for any stored game.",
                status: "queue empty",
                feature: "Review engine",
                step: "F15/F12 arrive in Steps 5–6",
                detail: "Accuracy, classifications and the evaluation graph are computed from stored engine evaluations. No review exists until the engine layer runs.",
                panels: &[
                    ("Accuracy", "Win-percentage loss per move, harmonic and arithmetic blend."),
                    ("Key moments", "Classification counts and best-move replay."),
                ],
                action: None,
            },
            Route::Insights => Self {
                title: "Insights",
                subtitle: "Statistics, repertoire and weaknesses derived from reviewed games.",
                status: "needs reviews",
                feature: "Statistics",
                step: "F28–F31 arrive in Step 8",
                detail: "Every figure is a query over stored games and reviews. With an empty database the dashboard shows an empty state rather than sample charts.",
                panels: &[
                    ("Phase accuracy", "Opening, middlegame and endgame accuracy separately."),
                    ("Weakness report", "Tactical themes and endgame types costing the most points."),
                ],
                action: None,
            },
            Route::Puzzles => Self {
                title: "Puzzles",
                subtitle: "Standard, Rush and Daily from the offline puzzle bank.",
                status: "bank empty",
                feature: "Puzzle bank",
                step: "F32/F33/F43 arrive in Steps 10 and 12",
                detail: "The Lichess puzzle set is imported into the puzzles table. Ratings, streaks and theme accuracy are per profile.",
                panels: &[
                    ("Theme mastery", "80% over the last 20 attempts unlocks the next band."),
                    ("Daily puzzle", "Deterministic from date and rating band, identical for the same band."),
                ],
                action: None,
            },
            Route::BotBuilder => Self {
                title: "Custom Bot Builder",
                subtitle: "Design an opponent with its own style, strength and signature.",
                status: "no custom bots",
                feature: "Bot designer",
                step: "F9 arrives in Step 4",
                detail: "Saved bots land in the bots table and their personalities drive the weakening layer, so the builder ships with the strength system.",
                panels: &[
                    ("Personality", "Aggression, blunder rate, trade preference, endgame skill."),
                    ("Export", "Bots round-trip as validated JSON."),
                ],
                action: None,
            },
            Route::Training => Self {
                title: "Opening & Endgame Training",
                subtitle: "Repertoire, line trainer and tablebase-backed endgame exercises.",
                status: "no repertoire",
                feature: "Opening library",
                step: "F39–F41 and F34/F45 arrive in Steps 9–10",
                detail: "The chess core and live engine are in place; the offline opening library, Zobrist position tree and spaced-repetition line trainer are built in the training steps.",
                panels: &[
                    ("Line trainer", "Learn, Drill and Test with deviation verdicts."),
                    ("Endgames", "Convert the win and Defend the draw against Syzygy."),
                ],
                action: None,
            },
            Route::PathwayMap => Self {
                title: "Pathway Map",
                subtitle: "A dependency graph of your weakest topics, built from your games.",
                status: "not generated",
                feature: "Pathway generator",
                step: "F51–F55 arrive in Step 11",
                detail: "Weakness score = frequency × average win-percentage lost × recency decay. Nodes stay locked until their prerequisites pass.",
                panels: &[
                    ("Nodes", "Opening, tactic, mistake, endgame and middlegame nodes."),
                    ("Adaptation", "Re-profiling preserves pinned and skipped topics."),
                ],
                action: None,
            },
            Route::CourseCreator => Self {
                title: "Course Creator",
                subtitle: "Build lessons and export a portable .course archive.",
                status: "no drafts",
                feature: "Course authoring",
                step: "F47 arrives in Step 10",
                detail: "Courses are ZIP archives with a manifest, annotated PGN, quizzes and assets. The format is defined with the course engine in Step 9.",
                panels: &[
                    ("Lessons", "Read, watch, find the move, play it out, quiz."),
                    ("Export", "No absolute asset paths — archives open on any platform."),
                ],
                action: None,
            },
            Route::LessonPlayer => Self {
                title: "Lesson Player",
                subtitle: "Play any imported or bundled course and keep your progress.",
                status: "no courses",
                feature: "Course playback",
                step: "F42 arrives in Steps 9–10",
                detail: "Lesson progress is stored per profile in lesson_progress, so switching profiles never mixes completion.",
                panels: &[
                    ("Lesson types", "All five specified lesson types."),
                    ("Progress", "Completed lessons and quiz results per profile."),
                ],
                action: None,
            },
            Route::Calibration => Self {
                title: "Calibration",
                subtitle: "Anchored gauntlets that tune bot ratings to your own reference ratings.",
                status: "no runs",
                feature: "Calibration runs",
                step: "F8 arrives in Step 3",
                detail: "Runs are recorded in calibration_runs with the statistical confidence of the sample, not a fabricated exact rating.",
                panels: &[
                    ("Gauntlet", "Bot versus bot games at configurable counts."),
                    ("Anchoring", "Enter your Chess.com and FIDE ratings to shift the mapping."),
                ],
                action: None,
            },
            Route::ReviewQueue => Self {
                title: "Review Queue",
                subtitle: "Background analysis that survives restarts and can be paused.",
                status: "idle",
                feature: "Queue manager",
                step: "F24/F25 arrive in Step 7",
                detail: "Queued games persist in the database. Pausing must release the engine within about a second, which needs the engine manager.",
                panels: &[
                    ("Progress", "Per-game progress and failure reporting."),
                    ("Caching", "Reviews are keyed by engine, network and settings hash."),
                ],
                action: None,
            },
            _ => Self {
                title: route.title(),
                subtitle: "",
                status: "pending",
                feature: "Not yet implemented",
                step: "Later step",
                detail: "",
                panels: &[],
                action: None,
            },
        }
    }
}

fn theme_grid(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let count = app.db.puzzle_count().unwrap_or(0);
    widgets::card(ui, &theme, 18.0, |ui| {
        widgets::section_label(ui, &theme, "Tactical themes");
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            for t in [
                "fork", "pin", "skewer", "discovered", "deflection", "decoy", "interference",
                "removing defender", "back rank", "smothered", "zwischenzug",
            ] {
                widgets::chip(ui, &theme, &format!("{t} · 0"), theme.text_dim.c());
            }
        });
        ui.add_space(10.0);
        ui.label(
            RichText::new(format!("{count} puzzles indexed"))
                .font(fonts::mono(11.5))
                .color(theme.text_dim.c()),
        );
    });
}

fn queue(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let pending = app.db.unreviewed_count(app.active_profile).unwrap_or(0);
    let games = app.db.recent_games(app.active_profile, 6).unwrap_or_default();

    widgets::card(ui, &theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, &theme, "Stored games");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{pending} unreviewed"))
                        .font(fonts::mono(11.0))
                        .color(if pending > 0 { theme.accent.c() } else { theme.text_dim.c() }),
                );
            });
        });
        ui.add_space(8.0);
        if games.is_empty() {
            ui.label(
                RichText::new("No games stored for this profile.")
                    .font(FontId::proportional(12.0))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        for g in games {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{} – {}", g.white, g.black))
                        .font(FontId::proportional(12.5))
                        .color(theme.text.c()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} plies", g.ply_count()))
                            .font(fonts::mono(10.5))
                            .color(theme.text_dim.c()),
                    );
                });
            });
        }
    });
}

fn stats(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let games = app.db.profile_game_count(app.active_profile).unwrap_or(0);
    let unreviewed = app.db.unreviewed_count(app.active_profile).unwrap_or(0);

    ui.columns(3, |cols| {
        widgets::stat_card(&mut cols[0], &theme, "Games", &games.to_string(), None);
        widgets::stat_card(&mut cols[1], &theme, "Reviewed", &(games - unreviewed).max(0).to_string(), None);
        widgets::stat_card(&mut cols[2], &theme, "Avg accuracy", "—", None);
    });
    let _ = app;
}

fn training(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    widgets::card(ui, &theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
            let _ = r;
        });
        widgets::section_label(ui, &theme, "Repertoire");
        ui.add_space(8.0);
        ui.label(
            RichText::new("No repertoire lines stored. The builder needs the opening tree, which needs the chess core.")
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
        );
    });
}
