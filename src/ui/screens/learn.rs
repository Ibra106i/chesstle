//! Learn Home and Today (additional required interface).
//!
//! The layout is the real learning hub: today's plan, pathway, course library,
//! openings and endgames. Each card reports actual stored state and routes into
//! the module that owns it.

use egui::{FontId, RichText, vec2};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::ui::widgets::{self, ButtonKind};

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();

    page_header(
        ui,
        &theme,
        "Learn",
        "Openings, tactics, endgames and a pathway built from your own games.",
        |ui| {
            if widgets::button(ui, &theme, "Pathway map", ButtonKind::Secondary).clicked() {
                app.navigate(Route::PathwayMap, ui.ctx());
            }
            if widgets::button(ui, &theme, "Courses", ButtonKind::Ghost).clicked() {
                app.navigate(Route::LessonPlayer, ui.ctx());
            }
        },
    );

    let total = ui.available_width();
    let rail_w = (total * 0.34).clamp(300.0, 400.0);
    let main_w = total - rail_w - widgets::GAP;

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(main_w);
            today(app, ui);
            ui.add_space(widgets::GAP);
            modules(app, ui);
        });
        ui.add_space(widgets::GAP);
        ui.vertical(|ui| {
            ui.set_width(rail_w);
            pathway_summary(app, ui);
            ui.add_space(widgets::GAP);
            progress_summary(app, ui);
        });
    });
}

fn today(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let games = app.db.profile_game_count(app.active_profile).unwrap_or(0);

    widgets::card(ui, &theme, 22.0, |ui| {
        widgets::section_label(ui, &theme, "Today");
        ui.add_space(8.0);
        ui.label(
            RichText::new("Daily learning plan")
                .font(fonts::heading(22.0))
                .color(theme.text.c()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(if games == 0 {
                "A plan is generated from reviewed games. Review a game (or import your history) and today's session fills itself."
            } else {
                "Choose a session length and the plan mixes due reviews, weakest themes and personal mistakes."
            })
            .font(FontId::proportional(12.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            for (label, desc) in [
                ("10 min", "quick review"),
                ("20 min", "balanced"),
                ("40 min", "deep"),
            ] {
                let _ = desc;
                if widgets::button(ui, &theme, label, ButtonKind::Secondary).clicked() {
                    app.toast(
                        "Session builder arrives with F48 (daily plan generation)",
                        true,
                    );
                }
            }
        });
        ui.add_space(10.0);
        widgets::chip(
            ui,
            &theme,
            if games == 0 {
                "plan blocked: no reviewed games"
            } else {
                "plan ready"
            },
            theme.text_dim.c(),
        );
    });
}

fn modules(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let puzzles = app.db.puzzle_count().unwrap_or(0);
    let courses = app.db.course_count(app.active_profile).unwrap_or(0);

    ui.columns(2, |cols| {
        let entries: [(usize, &str, &str, Route, String); 4] = [
            (
                0,
                "Openings",
                "Library, explorer and repertoire",
                Route::Training,
                String::new(),
            ),
            (
                1,
                "Tactics",
                "Themes, bands and mastery",
                Route::Puzzles,
                format!("{puzzles} puzzles"),
            ),
            (
                2,
                "Endgames",
                "Tablebase-backed drills",
                Route::Training,
                String::new(),
            ),
            (
                3,
                "Courses",
                "Imported and created lessons",
                Route::LessonPlayer,
                format!("{courses} courses"),
            ),
        ];
        for (i, title, desc, route, meta) in entries {
            let col = if i < 2 { &mut cols[0] } else { &mut cols[1] };
            widgets::card(col, &theme, 16.0, |ui| {
                ui.label(
                    RichText::new(title)
                        .font(fonts::heading(15.0))
                        .color(theme.text.c()),
                );
                ui.add_space(3.0);
                ui.label(
                    RichText::new(desc)
                        .font(FontId::proportional(11.5))
                        .color(theme.text_dim.c()),
                );
                ui.add_space(10.0);
                let label = if meta.is_empty() {
                    "Open".to_string()
                } else {
                    meta
                };
                if widgets::button(ui, &theme, &label, ButtonKind::Ghost).clicked() {
                    app.navigate(route, ui.ctx());
                }
            });
            col.add_space(widgets::GAP);
        }
    });
}

fn pathway_summary(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let (nodes, completed) = app.db.pathway_counts(app.active_profile).unwrap_or((0, 0));

    widgets::card_sized(ui, &theme, 18.0, Some(190.0), |ui| {
        widgets::section_label(ui, &theme, "Your pathway");
        ui.add_space(10.0);
        if nodes == 0 {
            ui.label(
                RichText::new("Not generated yet")
                    .font(fonts::heading(16.0))
                    .color(theme.text.c()),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("The pathway is built from weaknesses found in your reviewed games.")
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
        } else {
            ui.label(
                RichText::new(format!("{completed} / {nodes} nodes"))
                    .font(fonts::mono(20.0))
                    .color(theme.text.c()),
            );
            ui.add_space(8.0);
            widgets::progress(ui, &theme, completed as f32 / nodes as f32, 6.0);
        }
        ui.add_space(12.0);
        if widgets::button(ui, &theme, "Open map", ButtonKind::Secondary).clicked() {
            app.navigate(Route::PathwayMap, ui.ctx());
        }
    });
}

fn progress_summary(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let games = app.db.profile_game_count(app.active_profile).unwrap_or(0);
    let unreviewed = app.db.unreviewed_count(app.active_profile).unwrap_or(0);

    widgets::card(ui, &theme, 18.0, |ui| {
        widgets::section_label(ui, &theme, "Evidence");
        ui.add_space(8.0);
        for (label, value) in [
            ("Reviewed games", (games - unreviewed).max(0).to_string()),
            ("Awaiting review", unreviewed.to_string()),
            ("Total stored", games.to_string()),
        ] {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(label)
                        .font(FontId::proportional(12.0))
                        .color(theme.text_dim.c()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(value)
                            .font(fonts::mono(12.0))
                            .color(theme.text.c()),
                    );
                });
            });
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new("Profiling reads only this profile's reviewed games.")
                .font(FontId::proportional(10.5))
                .color(theme.text_dim.c()),
        );
    });
}

/// Shared empty-state block used by the Learn sub-screens.
pub fn not_yet(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    feature: &str,
    step: &str,
    detail: &str,
) {
    widgets::card(ui, theme, 22.0, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(6.0, 34.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(r, egui::CornerRadius::same(2), theme.accent.with_alpha(150));
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(feature)
                        .font(fonts::heading(15.0))
                        .color(theme.text.c()),
                );
                ui.label(
                    RichText::new(step)
                        .font(FontId::proportional(11.0))
                        .color(theme.text_dim.c()),
                );
            });
        });
        ui.add_space(8.0);
        ui.label(
            RichText::new(detail)
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
        );
    });
}
