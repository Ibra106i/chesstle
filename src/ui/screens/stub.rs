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
        if let Some((label, target)) = spec.action
            && widgets::button(ui, &theme, label, ButtonKind::Primary).clicked() {
                app.navigate(target, ui.ctx());
            }
        widgets::chip(ui, &theme, spec.status, theme.text_dim.c());
    });

    match route {
        Route::Puzzles => {
            theme_grid(app, ui);
            ui.add_space(widgets::GAP);
            practice_session(app, ui);
        }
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
                    ("Export", "No absolute asset paths: archives open on any platform."),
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

/// What the Puzzles shell says about the prepared mistake session.
#[derive(Clone, Debug, PartialEq)]
struct PracticeState {
    summary: String,
    themes: Vec<(crate::review::commentary::Theme, u32)>,
    explanation: String,
    stored_reviews_lack_themes: bool,
}

fn practice_state(
    request: Option<&crate::data::analytics::MistakePracticeRequest>,
) -> PracticeState {
    match request {
        None => PracticeState {
            summary: "No mistake session prepared".into(),
            themes: Vec::new(),
            explanation:
                "Open Insights and use Practice My Mistakes to prepare a session from reviewed problem moves."
                    .into(),
            stored_reviews_lack_themes: false,
        },
        Some(request) if request.is_empty() => PracticeState {
            summary: "No reviewed problem moves".into(),
            themes: Vec::new(),
            explanation:
                "Review a game in Game Review to collect problem moves, then prepare a session from Insights."
                    .into(),
            stored_reviews_lack_themes: false,
        },
        Some(request) => PracticeState {
            summary: format!(
                "{} problem moves from {} reviewed games are ready.",
                request.len(),
                request.source_games()
            ),
            themes: request.theme_counts(),
            explanation: "Solving this session arrives with Step 11 F54.".into(),
            stored_reviews_lack_themes: request.items.iter().all(|item| item.theme.is_none()),
        },
    }
}

fn practice_session(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let state = practice_state(app.mistake_request.as_ref());
    widgets::card(ui, &theme, 18.0, |ui| {
        widgets::section_label(ui, &theme, "Prepared mistake session");
        ui.add_space(8.0);
        ui.label(
            RichText::new(&state.summary)
                .font(FontId::proportional(12.5))
                .color(theme.text.c()),
        );
        if !state.themes.is_empty() {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (theme_item, count) in &state.themes {
                    widgets::chip(
                        ui,
                        &theme,
                        &format!("{} {}", theme_item.label(), count),
                        theme.accent.c(),
                    );
                }
            });
        } else if state.stored_reviews_lack_themes {
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Stored reviews have no theme tags; the session uses the stored problem moves.",
                )
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
            );
        }
        ui.add_space(10.0);
        widgets::disabled_button(ui, &theme, "Start mistake session");
        ui.add_space(6.0);
        ui.label(
            RichText::new(&state.explanation)
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_specs_only_describe_routes_still_waiting_on_a_step() {
        for route in [Route::Puzzles, Route::Training] {
            assert_ne!(Spec::for_route(route).status, "pending");
        }
        // Screens that now have dedicated modules must not fall back to stale
        // "arrives in Step N" copy.
        for route in [
            Route::Insights,
            Route::BotLadder,
            Route::GameReview,
            Route::ReviewQueue,
            Route::BotBuilder,
            Route::Calibration,
        ] {
            assert_eq!(Spec::for_route(route).status, "pending");
        }
    }

    #[test]
    fn puzzles_shell_reports_a_prepared_mistake_session_without_solving_it() {
        let none = practice_state(None);
        assert!(none.summary.contains("No mistake session"));
        assert!(none.explanation.contains("Insights"));
        assert!(none.themes.is_empty());

        let empty = crate::data::analytics::MistakePracticeRequest::default();
        let no_moves = practice_state(Some(&empty));
        assert!(no_moves.summary.contains("No reviewed problem moves"));

        let request = crate::data::analytics::MistakePracticeRequest {
            profile_id: 1,
            filter: crate::data::analytics::PlatformFilter::Combined,
            range: crate::data::analytics::DateRange::all(),
            items: vec![
                crate::data::analytics::MistakePracticeItem {
                    game_id: 4,
                    ply: 2,
                    san: "Qh5".into(),
                    classification: "blunder".into(),
                    classification_label: "Blunder".into(),
                    theme: Some(crate::review::commentary::Theme::Fork),
                    theme_label: Some("Fork".into()),
                    win_loss: 0.42,
                },
                crate::data::analytics::MistakePracticeItem {
                    game_id: 7,
                    ply: 5,
                    san: "Nf6".into(),
                    classification: "mistake".into(),
                    classification_label: "Mistake".into(),
                    theme: Some(crate::review::commentary::Theme::Fork),
                    theme_label: Some("Fork".into()),
                    win_loss: 0.21,
                },
            ],
        };
        let prepared = practice_state(Some(&request));
        assert_eq!(
            prepared.summary,
            "2 problem moves from 2 reviewed games are ready."
        );
        assert_eq!(
            prepared.themes,
            vec![(crate::review::commentary::Theme::Fork, 2)]
        );
        assert!(prepared.explanation.contains("Step 11 F54"));
        assert!(!prepared.stored_reviews_lack_themes);
    }

    #[test]
    fn puzzles_shell_renders_with_and_without_a_prepared_session() {
        let mut app = crate::app::test_support::test_app();
        let ctx = app.ctx.clone();
        let out = ctx.run_ui(Default::default(), |ui| draw(&mut app, ui, Route::Puzzles));
        out.drop_without_applying_deltas();

        app.mistake_request = Some(crate::data::analytics::MistakePracticeRequest {
            profile_id: app.active_profile,
            filter: crate::data::analytics::PlatformFilter::Combined,
            range: crate::data::analytics::DateRange::all(),
            items: vec![crate::data::analytics::MistakePracticeItem {
                game_id: 3,
                ply: 6,
                san: "Qh5".into(),
                classification: "blunder".into(),
                classification_label: "Blunder".into(),
                theme: Some(crate::review::commentary::Theme::Fork),
                theme_label: Some("Fork".into()),
                win_loss: 0.4,
            }],
        });
        let out = ctx.run_ui(Default::default(), |ui| draw(&mut app, ui, Route::Puzzles));
        out.drop_without_applying_deltas();
    }
}
