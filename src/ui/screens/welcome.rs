//! First-run welcome: choose a local profile, continue as guest, or sign in.
//!
//! The screen is drawn only when no local profile is active. It stays
//! minimal: app name, the local-first line, the two primary choices, existing
//! profile rows and a small footer to the legal pages.

use egui::{Align, Align2, CornerRadius, FontId, Layout, RichText, Stroke, vec2};

use crate::app::App;
use crate::assets::fonts;
use crate::ui::widgets::{self, ButtonKind};

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum WelcomeStage {
    #[default]
    Choice,
    GuestName,
    /// Typed profile name awaiting removal confirmation.
    ConfirmRemove(i64, String),
    Doc(DocPage),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocPage {
    Privacy,
    Terms,
    Credits,
}

impl DocPage {
    fn file(self) -> &'static str {
        match self {
            Self::Privacy => "PRIVACY.md",
            Self::Terms => "TERMS.md",
            Self::Credits => "CREDITS.md",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Privacy => "Privacy",
            Self::Terms => "Terms",
            Self::Credits => "Credits",
        }
    }
}

#[derive(Debug, Default)]
pub struct WelcomeUi {
    pub stage: WelcomeStage,
    pub guest_name: String,
    pub error: Option<String>,
}

/// Locate an optional document in the app's docs folder. Missing documents
/// are hidden from the footer instead of failing.
pub fn read_doc(name: &str) -> Option<String> {
    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("docs").join(name));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("docs").join(name));
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("docs").join(name));
        }
    }
    if let Some(manifest) = option_env!("CARGO_MANIFEST_DIR") {
        candidates.push(std::path::Path::new(manifest).join("docs").join(name));
    }
    candidates
        .into_iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
        .or_else(|| crate::legal::doc_for_file(name).map(|doc| doc.text()))
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let _ = theme;

    egui::Area::new(egui::Id::unique("welcome-area"))
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            ui.set_width(380.0);
            ui.with_layout(Layout::top_down(Align::Center), |ui| {
                if app.auth.pending.is_some() {
                    draw_pending_clerk(app, ui);
                    return;
                }
                match app.welcome.stage.clone() {
                    WelcomeStage::Doc(page) => draw_doc(app, ui, page),
                    WelcomeStage::GuestName => draw_guest_name(app, ui),
                    WelcomeStage::ConfirmRemove(id, name) => {
                        draw_choice(app, ui, Some((id, name)));
                    }
                    WelcomeStage::Choice => draw_choice(app, ui, None),
                }
            });
        });

    shell_overlays(app, ui.ctx());
}

fn shell_overlays(app: &mut App, ctx: &egui::Context) {
    // Toasts remain visible for profile-removal failures.
    if !app.toasts.is_empty() {
        let theme = app.theme().clone();
        let toasts = app.toasts.clone();
        egui::Area::new(egui::Id::unique("welcome-toasts"))
            .anchor(Align2::RIGHT_TOP, vec2(-20.0, 20.0))
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                for (msg, _, error) in toasts.iter().rev().take(4) {
                    let colour = if *error {
                        theme.bad.c()
                    } else {
                        theme.text.c()
                    };
                    egui::Frame::NONE
                        .fill(theme.surface.c())
                        .stroke(Stroke::new(1.0, colour.gamma_multiply(0.6)))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(14, 9))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(msg)
                                    .font(FontId::proportional(12.5))
                                    .color(colour),
                            );
                        });
                }
            });
    }
    // Crash reports from a previous run can be offered before any profile
    // exists. The consent dialog stays hidden until a profile is active.
    crate::legal::ui::draw_overlays(app, ctx);
}

fn error_box(ui: &mut egui::Ui, theme: &crate::theme::Theme, message: &str) {
    ui.add_space(10.0);
    egui::Frame::NONE
        .fill(egui::Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0, theme.border.c()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(340.0);
            ui.horizontal(|ui| {
                warning_icon(ui, theme);
                ui.add_space(8.0);
                ui.label(
                    RichText::new(message)
                        .font(FontId::proportional(12.0))
                        .color(theme.text.c()),
                );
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

fn title_block(ui: &mut egui::Ui, theme: &crate::theme::Theme) {
    ui.label(
        RichText::new("Chesstle")
            .font(fonts::heading(30.0))
            .color(theme.text.c()),
    );
    ui.add_space(10.0);
    ui.label(
        RichText::new("Your games and settings stay on this computer. No account needed.")
            .font(FontId::proportional(13.0))
            .color(theme.text_dim.c()),
    );
}

fn draw_choice(app: &mut App, ui: &mut egui::Ui, removing: Option<(i64, String)>) {
    let theme = app.theme().clone();
    title_block(ui, &theme);
    ui.add_space(24.0);

    if app.welcome.stage != WelcomeStage::GuestName
        && widgets::button(ui, &theme, "Continue as guest", ButtonKind::Primary).clicked()
    {
        app.welcome.stage = WelcomeStage::GuestName;
        app.welcome.guest_name = "Player".to_string();
        app.welcome.error = None;
    }

    if crate::auth::clerk_configured() {
        ui.add_space(10.0);
        if widgets::button(
            ui,
            &theme,
            "Sign in or create account",
            ButtonKind::Secondary,
        )
        .clicked()
        {
            app.begin_clerk_sign_in(ui.ctx());
        }
    } else {
        ui.add_space(10.0);
        ui.label(
            RichText::new("Account sign-in is not configured in this build.")
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
    }

    if let Some(err) = app.welcome.error.clone() {
        error_box(ui, &theme, &err);
    }

    let profiles = app.profiles.clone();
    if !profiles.is_empty() {
        ui.add_space(22.0);
        widgets::divider(ui, &theme);
        ui.add_space(14.0);
        for p in profiles {
            if let Some((id, name)) = &removing
                && *id == p.id
            {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "Remove “{name}” and all of its games, reviews and settings?"
                    ))
                    .font(FontId::proportional(12.0))
                    .color(theme.text.c()),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if widgets::button(ui, &theme, "Remove profile", ButtonKind::Danger).clicked() {
                        app.remove_welcome_profile(p.id, ui.ctx());
                    }
                    if widgets::button(ui, &theme, "Cancel", ButtonKind::Ghost).clicked() {
                        app.welcome.stage = WelcomeStage::Choice;
                    }
                });
                ui.add_space(8.0);
                continue;
            }
            ui.horizontal(|ui| {
                if widgets::button(
                    ui,
                    &theme,
                    &format!("Continue as {}", p.name),
                    ButtonKind::Secondary,
                )
                .clicked()
                {
                    app.welcome.error = None;
                    app.switch_profile(p.id, ui.ctx());
                }
                ui.add_space(6.0);
                if widgets::text_button(
                    ui,
                    &theme,
                    "Remove profile",
                    FontId::proportional(11.5),
                    theme.text_dim.c(),
                    false,
                )
                .clicked()
                {
                    app.welcome.stage = WelcomeStage::ConfirmRemove(p.id, p.name.clone());
                }
            });
            ui.add_space(6.0);
        }
    }

    draw_footer(app, ui, &theme);
}

fn draw_pending_clerk(app: &mut App, ui: &mut egui::Ui) {
    use crate::app::auth::LinkTarget;

    let theme = app.theme().clone();
    title_block(ui, &theme);
    ui.add_space(18.0);
    ui.label(
        RichText::new("Choose how to continue on this computer. Your games stay local and nothing is uploaded.")
            .font(FontId::proportional(12.0))
            .color(theme.text_dim.c()),
    );
    ui.add_space(14.0);

    let profiles = app.profiles.clone();
    for p in &profiles {
        if widgets::button(
            ui,
            &theme,
            &format!("Keep games in {}", p.name),
            ButtonKind::Secondary,
        )
        .clicked()
        {
            app.auth.error = None;
            app.welcome.error = None;
            app.finish_pending_clerk(LinkTarget::Existing(p.id), ui.ctx());
        }
        ui.add_space(8.0);
    }
    if widgets::button(ui, &theme, "Create new profile", ButtonKind::Primary).clicked() {
        app.auth.error = None;
        app.welcome.error = None;
        app.finish_pending_clerk(LinkTarget::New, ui.ctx());
    }
    if let Some(err) = app.welcome.error.clone().or_else(|| app.auth.error.clone()) {
        error_box(ui, &theme, &err);
    }
    ui.add_space(12.0);
    if widgets::button(ui, &theme, "Back", ButtonKind::Ghost).clicked() {
        app.auth.pending = None;
        app.auth.pending_from_welcome = false;
        app.auth.error = None;
        app.welcome.error = None;
    }
}

fn draw_guest_name(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    title_block(ui, &theme);
    ui.add_space(22.0);
    widgets::section_label(ui, &theme, "Display name");
    ui.add_space(8.0);
    let field = widgets::text_field_sized_limited(
        ui,
        &theme,
        &mut app.welcome.guest_name,
        "Player",
        300.0,
        24,
    );
    if !field.has_focus() && !field.lost_focus() {
        // Keep the screen calm: no automatic focus jump on first paint.
    }
    ui.add_space(10.0);
    if let Some(err) = app.welcome.error.clone() {
        error_box(ui, &theme, &err);
    }
    ui.add_space(12.0);
    if widgets::button(ui, &theme, "Continue", ButtonKind::Primary).clicked() {
        let name = app.welcome.guest_name.trim().to_string();
        let count = name.chars().count();
        if count == 0 {
            app.welcome.error = Some("Enter a display name between 1 and 24 characters.".into());
        } else if count > 24 {
            app.welcome.error = Some("Display names can be at most 24 characters.".into());
        } else {
            app.create_welcome_profile(&name, ui.ctx());
        }
    }
    ui.add_space(8.0);
    if widgets::button(ui, &theme, "Back", ButtonKind::Ghost).clicked() {
        app.welcome.stage = WelcomeStage::Choice;
        app.welcome.error = None;
    }
}

fn draw_doc(app: &mut App, ui: &mut egui::Ui, page: DocPage) {
    let theme = app.theme().clone();
    ui.label(
        RichText::new(page.title())
            .font(fonts::heading(22.0))
            .color(theme.text.c()),
    );
    ui.add_space(12.0);
    if let Some(text) = read_doc(page.file()) {
        let mut open = true;
        egui::ScrollArea::vertical()
            .max_height(420.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(380.0);
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        ui.add_space(6.0);
                        continue;
                    }
                    let (text, size, colour) = if let Some(h) = trimmed.strip_prefix("# ") {
                        (h.to_string(), 15.0, theme.text.c())
                    } else if let Some(h) = trimmed.strip_prefix("## ") {
                        (h.to_string(), 13.5, theme.text.c())
                    } else {
                        (trimmed.to_string(), 11.5, theme.text_dim.c())
                    };
                    let mut label = RichText::new(text)
                        .font(FontId::proportional(size))
                        .color(colour);
                    if line.starts_with("# ") || line.starts_with("## ") {
                        label = label.font(fonts::heading(size));
                    }
                    ui.label(label);
                    ui.add_space(3.0);
                }
                open = true;
            });
        let _ = open;
    }
    ui.add_space(14.0);
    if widgets::button(ui, &theme, "Back", ButtonKind::Secondary).clicked() {
        app.welcome.stage = WelcomeStage::Choice;
    }
}

fn draw_footer(app: &mut App, ui: &mut egui::Ui, theme: &crate::theme::Theme) {
    let available: Vec<DocPage> = [DocPage::Privacy, DocPage::Terms, DocPage::Credits]
        .into_iter()
        .filter(|p| read_doc(p.file()).is_some())
        .collect();
    if available.is_empty() {
        return;
    }
    ui.add_space(26.0);
    ui.horizontal(|ui| {
        for (i, page) in available.iter().enumerate() {
            if i > 0 {
                ui.label(
                    RichText::new("·")
                        .font(FontId::proportional(11.0))
                        .color(theme.text_dim.c()),
                );
            }
            if widgets::text_button(
                ui,
                theme,
                page.title(),
                FontId::proportional(11.5),
                theme.text_dim.c(),
                false,
            )
            .clicked()
            {
                app.welcome.stage = WelcomeStage::Doc(*page);
            }
        }
    });
}
