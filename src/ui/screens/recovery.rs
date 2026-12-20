//! Startup recovery overlay: shown when the local database cannot be opened
//! or fails its integrity check. It offers restoring the newest automatic
//! backup before anything else is drawn.

use std::path::PathBuf;

use egui::{Align, Align2, CornerRadius, FontId, Layout, RichText, Stroke, vec2};

use crate::app::App;
use crate::assets::fonts;
use crate::ui::widgets::{self, ButtonKind};

#[derive(Default)]
pub struct RecoveryUi {
    /// Human-readable description of what went wrong. `Some` while the
    /// overlay is showing.
    pub issue: Option<String>,
    /// Newest automatic backup, if one exists.
    pub latest: Option<PathBuf>,
    /// True when the database did open (only the integrity check failed), so
    /// the player may continue at their own risk.
    pub allow_continue: bool,
    pub restore_job: Option<crate::jobs::Job<Result<(), String>>>,
    pub error: Option<String>,
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let busy = app.recovery.restore_job.is_some();

    egui::Area::new(egui::Id::unique("recovery-area"))
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            ui.set_width(380.0);
            ui.with_layout(Layout::top_down(Align::Center), |ui| {
                ui.label(
                    RichText::new("Chesstle")
                        .font(fonts::heading(30.0))
                        .color(theme.text.c()),
                );
                ui.add_space(14.0);
                ui.label(
                    RichText::new("Your local data needs attention")
                        .font(fonts::heading(16.0))
                        .color(theme.text.c()),
                );
                ui.add_space(8.0);
                if let Some(issue) = app.recovery.issue.clone() {
                    ui.label(
                        RichText::new(issue)
                            .font(FontId::proportional(12.5))
                            .color(theme.text_dim.c()),
                    );
                }
                ui.add_space(10.0);

                if let Some(path) = app.recovery.latest.clone() {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("backup")
                        .to_string();
                    ui.label(
                        RichText::new(format!("Latest automatic backup: {name}"))
                            .font(fonts::mono(11.0))
                            .color(theme.text_dim.c()),
                    );
                } else {
                    ui.label(
                        RichText::new(
                            "No automatic backup is available yet. Your existing database file has not been changed.",
                        )
                        .font(FontId::proportional(11.5))
                        .color(theme.text_dim.c()),
                    );
                }
                ui.add_space(16.0);

                ui.add_enabled_ui(!busy, |ui| {
                    if app.recovery.latest.is_some() {
                        let label = if busy {
                            "Restoring…"
                        } else {
                            "Restore latest backup"
                        };
                        if widgets::button(ui, &theme, label, ButtonKind::Primary).clicked() {
                            app.begin_restore_backup(ui.ctx());
                        }
                        ui.add_space(8.0);
                    }
                    if app.recovery.allow_continue
                        && widgets::button(
                            ui,
                            &theme,
                            "Continue without restoring",
                            ButtonKind::Secondary,
                        )
                        .clicked()
                    {
                        app.dismiss_recovery();
                    }
                    if widgets::button(ui, &theme, "Quit", ButtonKind::Ghost).clicked() {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                if let Some(err) = app.recovery.error.clone() {
                    ui.add_space(10.0);
                    egui::Frame::NONE
                        .fill(egui::Color32::TRANSPARENT)
                        .stroke(Stroke::new(1.0, theme.border.c()))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.set_width(340.0);
                            ui.horizontal(|ui| {
                                warning_icon(ui, &theme);
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(err)
                                        .font(FontId::proportional(12.0))
                                        .color(theme.text.c()),
                                );
                            });
                        });
                }
            });
        });
}

fn warning_icon(ui: &mut egui::Ui, theme: &crate::theme::Theme) {
    let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
    let p = ui.painter();
    let col = theme.text.c();
    let tri = [
        egui::pos2(rect.center().x, rect.top() + 1.0),
        egui::pos2(rect.right() - 1.0, rect.bottom() - 1.0),
        egui::pos2(rect.left() + 1.0, rect.bottom() - 1.0),
    ];
    p.add(egui::Shape::convex_polygon(
        tri.to_vec(),
        egui::Color32::TRANSPARENT,
        Stroke::new(1.25, col),
    ));
    let cx = rect.center().x;
    p.line_segment(
        [
            egui::pos2(cx, rect.top() + 5.5),
            egui::pos2(cx, rect.bottom() - 5.0),
        ],
        Stroke::new(1.25, col),
    );
    p.circle_filled(egui::pos2(cx, rect.bottom() - 3.2), 0.9, col);
}
