//! Screen 1: Home dashboard.
//!
//! The reference layout is a hero band, a right rail (daily puzzle, review,
//! training) and a recent-games list. Every figure here comes from the
//! database; where a subsystem does not exist yet the card says so rather than
//! showing invented data.

use egui::{Align2, CornerRadius, FontId, RichText, Stroke, vec2};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::ui::widgets::{self, ButtonKind};

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let name = app
        .active_profile()
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Player".into());

    page_header(
        ui,
        &theme,
        &format!("Welcome back, {name}"),
        "Play, review and train from one place.",
        |ui| {
            if widgets::button_with_icon(ui, &theme, "play", "New game", ButtonKind::Primary)
                .clicked()
            {
                app.navigate(Route::LiveGame, ui.ctx());
            }
            if widgets::button_with_icon(ui, &theme, "sync", "Sync games", ButtonKind::Secondary)
                .clicked()
            {
                app.navigate(Route::Accounts, ui.ctx());
            }
        },
    );

    // Two-column body: main column 2/3, rail 1/3, matching the reference grid.
    let total = ui.available_width();
    let rail_w = (total * 0.32).clamp(280.0, 380.0);
    let main_w = total - rail_w - widgets::GAP;

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(main_w);
            hero(app, ui);
            ui.add_space(widgets::GAP);
            recent_games(app, ui);
        });

        ui.add_space(widgets::GAP);

        ui.vertical(|ui| {
            ui.set_width(rail_w);
            daily_puzzle(app, ui);
            ui.add_space(widgets::GAP);
            review_card(app, ui);
            ui.add_space(widgets::GAP);
            training_card(app, ui);
        });
    });
}

fn hero(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let locale = app.locale;
    widgets::card_sized(ui, &theme, 24.0, Some(232.0), |ui| {
        // Oversized watermark knight from the bespoke icon set.
        let rect = ui.max_rect();
        let mark = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 84.0, rect.center().y),
            vec2(144.0, 144.0),
        );
        crate::assets::icons::paint(ui, "route-live-game", mark, theme.accent.with_alpha(16));

        widgets::section_label(ui, &theme, "Start here");
        ui.add_space(8.0);
        ui.label(
            RichText::new("Play a game or review\nyour last one.")
                .font(fonts::heading(30.0))
                .color(theme.text.c()),
        );
        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "Play a rated game against a calibrated bot, or review an imported game with the local engine.",
            )
            .font(FontId::proportional(13.0))
            .color(theme.text_dim.c()),
        );
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, &theme, "Start game", ButtonKind::Primary).clicked() {
                app.navigate(Route::LiveGame, ui.ctx());
            }
            if widgets::button(
                ui,
                &theme,
                locale.pick("Analyse a game", "Analyze a game"),
                ButtonKind::Secondary,
            )
            .clicked()
            {
                app.navigate(Route::GameReview, ui.ctx());
            }
        });
    });
}

fn rating_card(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let games = app
        .db
        .recent_games(app.active_profile, 12)
        .unwrap_or_default();

    widgets::card(ui, &theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, &theme, "Rating trend");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} games", games.len()))
                        .font(fonts::mono(10.5))
                        .color(theme.text_dim.c()),
                );
            });
        });
        ui.add_space(8.0);

        let points: Vec<f32> = games
            .iter()
            .rev()
            .filter_map(|g| g.player_rating())
            .map(|r| r as f32)
            .collect();

        let h = 54.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
        if points.len() < 2 {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Import games to build a rating trend",
                FontId::proportional(11.5),
                theme.text_dim.c(),
            );
        } else {
            sparkline(ui, &theme, rect, &points);
        }
    });
}

fn sparkline(ui: &egui::Ui, theme: &crate::theme::Theme, rect: egui::Rect, pts: &[f32]) {
    let (min, max) = pts
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    let span = (max - min).max(1.0);
    let step = rect.width() / (pts.len().max(2) - 1) as f32;
    let xy = |i: usize, v: f32| {
        egui::pos2(
            rect.left() + step * i as f32,
            rect.bottom() - ((v - min) / span) * (rect.height() - 6.0) - 3.0,
        )
    };

    let line: Vec<egui::Pos2> = pts.iter().enumerate().map(|(i, v)| xy(i, *v)).collect();
    if let Some(last) = line.last() {
        let mut fill = line.clone();
        fill.push(egui::pos2(last.x, rect.bottom()));
        fill.push(egui::pos2(rect.left(), rect.bottom()));
        ui.painter().add(egui::Shape::convex_polygon(
            fill,
            theme.text.with_alpha(12),
            Stroke::NONE,
        ));
    }
    for pair in line.windows(2) {
        ui.painter()
            .line_segment([pair[0], pair[1]], Stroke::new(1.6, theme.text_dim.c()));
    }
    if let Some(last) = line.last() {
        ui.painter().circle_filled(*last, 3.0, theme.text.c());
    }
}

fn daily_puzzle(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let count = app.db.puzzle_count().unwrap_or(0);
    widgets::card(ui, &theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, &theme, "Daily puzzle");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::chip(
                    ui,
                    &theme,
                    if count == 0 { "no bank" } else { "ready" },
                    theme.text_dim.c(),
                );
            });
        });
        ui.add_space(10.0);
        if count == 0 {
            ui.label(
                RichText::new("Puzzle bank not installed")
                    .font(fonts::heading(15.0))
                    .color(theme.text.c()),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Import the Lichess puzzle set to enable daily puzzles and theme training.",
                )
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
            );
        } else {
            ui.label(
                RichText::new(format!("{count} puzzles installed"))
                    .font(fonts::heading(15.0))
                    .color(theme.text.c()),
            );
        }
        ui.add_space(12.0);
        if widgets::button_with_icon(
            ui,
            &theme,
            "arrow-right",
            "Solve puzzle",
            ButtonKind::Primary,
        )
        .clicked()
        {
            app.navigate(Route::Puzzles, ui.ctx());
        }
    });
}

fn review_card(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let pending = app.db.unreviewed_count(app.active_profile).unwrap_or(0);

    widgets::card(ui, &theme, 18.0, |ui| {
        widgets::section_label(ui, &theme, "Review queue");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(pending.to_string())
                    .font(fonts::mono(26.0))
                    .color(if pending > 0 {
                        theme.accent.c()
                    } else {
                        theme.text.c()
                    }),
            );
            ui.vertical(|ui| {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(if pending == 1 {
                        "game awaiting review"
                    } else {
                        "games awaiting review"
                    })
                    .font(FontId::proportional(12.0))
                    .color(theme.text_dim.c()),
                );
                ui.label(
                    RichText::new("Local engine only")
                        .font(FontId::proportional(10.5))
                        .color(theme.text_dim.c()),
                );
            });
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, &theme, "Open queue", ButtonKind::Secondary).clicked() {
                app.navigate(Route::ReviewQueue, ui.ctx());
            }
            if widgets::button(ui, &theme, "Insights", ButtonKind::Ghost).clicked() {
                app.navigate(Route::Insights, ui.ctx());
            }
        });
    });
}

fn training_card(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let courses = app.db.course_count(app.active_profile).unwrap_or(0);

    widgets::card(ui, &theme, 18.0, |ui| {
        widgets::section_label(ui, &theme, "Resume training");
        ui.add_space(8.0);
        ui.label(
            RichText::new(if courses == 0 {
                "No course yet"
            } else {
                "Course in progress"
            })
            .font(fonts::heading(15.0))
            .color(theme.text.c()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Openings, tactics, endgames and your personal pathway all live in Learn.",
            )
            .font(FontId::proportional(12.0))
            .color(theme.text_dim.c()),
        );
        ui.add_space(12.0);
        if widgets::button_with_icon(
            ui,
            &theme,
            "arrow-right",
            "Go to Learn",
            ButtonKind::Secondary,
        )
        .clicked()
        {
            app.navigate(Route::LearnHome, ui.ctx());
        }
    });
}

fn recent_games(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let games = app
        .db
        .recent_games(app.active_profile, 5)
        .unwrap_or_default();

    widgets::card(ui, &theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, &theme, "Recent games");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, &theme, "View archive", ButtonKind::Ghost).clicked() {
                    app.navigate(Route::Accounts, ui.ctx());
                }
            });
        });
        ui.add_space(6.0);

        if games.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new("No games stored yet")
                    .font(fonts::heading(14.0))
                    .color(theme.text.c()),
            );
            ui.add_space(3.0);
            ui.label(
                RichText::new(
                    "Play a bot, or link a Chess.com or Lichess account to import your history.",
                )
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
            );
            ui.add_space(10.0);
            if widgets::button(ui, &theme, "Link an account", ButtonKind::Secondary).clicked() {
                app.navigate(Route::Accounts, ui.ctx());
            }
            return;
        }

        for g in &games {
            ui.add_space(4.0);
            let (rect, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), 46.0), egui::Sense::click());
            if resp.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(8), theme.text.with_alpha(8));
            }
            ui.painter().text(
                rect.min + vec2(4.0, 15.0),
                Align2::LEFT_CENTER,
                format!("{} vs {}", g.white, g.black),
                FontId::proportional(13.0),
                theme.text.c(),
            );
            ui.painter().text(
                rect.min + vec2(4.0, 32.0),
                Align2::LEFT_CENTER,
                format!(
                    "{} · {} · {} moves",
                    g.opening.as_deref().unwrap_or("Unknown opening"),
                    g.time_control.as_deref().unwrap_or(&g.platform),
                    g.ply_count()
                ),
                FontId::proportional(10.5),
                theme.text_dim.c(),
            );
            ui.painter().text(
                egui::pos2(rect.right() - 4.0, rect.center().y),
                Align2::RIGHT_CENTER,
                g.result.as_deref().unwrap_or("*"),
                fonts::mono(12.0),
                theme.accent.c(),
            );
            if resp.clicked() {
                app.navigate(Route::GameReview, ui.ctx());
            }
            widgets::divider(ui, &theme);
        }
        ui.add_space(4.0);
        rating_card(app, ui);
    });
}
