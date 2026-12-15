//! Application shell: persistent sidebar, top bar, footer strip and routing.

use egui::{Align2, CornerRadius, FontId, RichText, Stroke, vec2};

use crate::app::{App, Route};
use crate::assets::fonts;
use crate::session::{ColourChoice, Handicap, TimeControl};
use crate::ui::widgets::{self, ButtonKind};

const SIDEBAR_W: f32 = 236.0;
const FOOTER_H: f32 = 30.0;

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    // Paint the window background first: eframe built this frame's root Ui
    // before the theme visuals were applied, so it would otherwise fall back to
    // egui's default dark panel colour.
    ui.painter()
        .rect_filled(ui.max_rect(), egui::CornerRadius::ZERO, app.theme().bg.c());

    handle_function_keys(app, ui.ctx());
    draw_sidebar(app, ui);
    draw_topbar(app, ui);
    draw_footer(app, ui);

    // Whatever the panels leave behind is the content area. The rect is taken
    // explicitly so the inner layout cannot shrink-wrap its cards.
    let pad = 28.0;
    let content_rect = ui.available_rect_before_wrap().shrink2(egui::vec2(pad, pad));
    let mut content = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(content_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(&mut content, |ui| {
            route_content(app, ui);
        });

    draw_profile_menu(app, ui.ctx());
    draw_shortcuts(app, ui.ctx());
    draw_game_setup(app, ui.ctx());
    draw_toasts(app, ui.ctx());
}

/// Function keys jump to the screens they are labelled with in the build
/// spec, so the shortcut sheet describes keys that actually do something.
fn handle_function_keys(app: &mut App, ctx: &egui::Context) {
    let (home, live, ladder, calibration, escape) = ctx.input(|i| {
        (
            i.key_pressed(egui::Key::F1),
            i.key_pressed(egui::Key::F3),
            i.key_pressed(egui::Key::F6),
            i.key_pressed(egui::Key::F8),
            i.key_pressed(egui::Key::Escape),
        )
    });
    let target = if home {
        Some(Route::Home)
    } else if live {
        Some(Route::LiveGame)
    } else if ladder {
        Some(Route::BotLadder)
    } else if calibration {
        Some(Route::Calibration)
    } else {
        None
    };
    match target {
        Some(route) => {
            app.show_shortcuts = false;
            app.navigate(route, ctx);
        }
        None if escape => app.show_shortcuts = false,
        None => {}
    }
}

fn draw_shortcuts(app: &mut App, ctx: &egui::Context) {
    if !app.show_shortcuts {
        return;
    }
    let theme = app.theme().clone();
    egui::Window::new("shortcuts")
        .id(egui::Id::unique("shortcuts-sheet"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .frame(
            egui::Frame::NONE
                .fill(theme.surface.c())
                .stroke(Stroke::new(1.0, theme.glass_border.c()))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::same(18)),
        )
        .show(ctx, |ui| {
            ui.set_width(300.0);
            widgets::section_label(ui, &theme, "Keyboard");
            ui.add_space(8.0);
            for (key, action) in [
                ("F1", "Home"),
                ("F3", "Live Game"),
                ("F6", "Bot Ladder"),
                ("F8", "Calibration"),
                ("Esc", "Close this sheet"),
            ] {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(key)
                            .font(fonts::mono(11.0))
                            .color(theme.accent.c()),
                    );
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new(action)
                                    .font(FontId::proportional(11.5))
                                    .color(theme.text.c()),
                            );
                        },
                    );
                });
                ui.add_space(4.0);
            }
            ui.add_space(4.0);
            widgets::divider(ui, &theme);
            ui.add_space(8.0);
            if widgets::button(ui, &theme, "Close", ButtonKind::Ghost).clicked() {
                app.show_shortcuts = false;
            }
        });
}


/// The new-game sheet: opponent, colour, time control and handicap. Drawn as
/// a window so it can open over any screen, and every value it collects is
/// persisted per profile by [`crate::app::GameSetup::save`].
fn draw_game_setup(app: &mut App, ctx: &egui::Context) {
    if app.setup.is_none() {
        return;
    }
    let theme = app.theme().clone();
    let mut start = false;
    let mut cancel = false;

    egui::Window::new("game-setup")
        .id(egui::Id::unique("game-setup-sheet"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .frame(
            egui::Frame::NONE
                .fill(theme.surface.c())
                .stroke(Stroke::new(1.0, theme.glass_border.c()))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::same(18)),
        )
        .show(ctx, |ui| {
            ui.set_width(360.0);
            let Some(setup) = app.setup.as_mut() else {
                return;
            };

            widgets::section_label(ui, &theme, "New game");
            ui.add_space(2.0);
            ui.label(
                RichText::new(match &setup.bot {
                    Some(bot) => format!("vs {} · {}", bot.name, bot.band().label()),
                    None => "vs the full-strength engine".to_string(),
                })
                .font(fonts::heading(14.0))
                .color(theme.text.c()),
            );
            ui.label(
                RichText::new(format!("You play {}", setup.colour.label()))
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
            ui.add_space(12.0);

            widgets::section_label(ui, &theme, "Colour");
            ui.add_space(4.0);
            let mut colour = match setup.colour {
                ColourChoice::White => 0,
                ColourChoice::Black => 1,
                ColourChoice::Random => 2,
            };
            if widgets::segmented(
                ui,
                &theme,
                egui::Id::unique("setup-colour"),
                &["White", "Black", "Random"],
                &mut colour,
            ) {
                setup.colour = match colour {
                    0 => ColourChoice::White,
                    1 => ColourChoice::Black,
                    _ => ColourChoice::Random,
                };
            }
            ui.add_space(12.0);

            widgets::section_label(ui, &theme, "Time control");
            ui.add_space(4.0);
            let labels: Vec<&str> = TimeControl::PRESETS.iter().map(|(l, _)| *l).collect();
            ui.horizontal_wrapped(|ui| {
                for (i, label) in labels.iter().enumerate() {
                    let kind = if setup.control == i {
                        ButtonKind::Primary
                    } else {
                        ButtonKind::Ghost
                    };
                    if widgets::button(ui, &theme, label, kind).clicked() {
                        setup.control = i;
                    }
                }
            });
            ui.label(
                RichText::new(format!(
                    "Clocks start when the game does · {}",
                    setup.control().label()
                ))
                .font(FontId::proportional(10.5))
                .color(theme.text_dim.c()),
            );
            ui.add_space(12.0);

            widgets::section_label(ui, &theme, "Handicap");
            ui.add_space(2.0);
            if widgets::toggle(ui, &theme, &mut setup.handicap_enabled, "Start from a handicap")
                .changed()
                && setup.handicap_enabled
                && setup.queen
                && setup.rooks == 0
                && setup.bishops == 0
                && setup.knights == 0
            {
                setup.queen = true;
            }
            if setup.handicap_enabled {
                ui.add_space(6.0);
                let mut side = usize::from(setup.handicap_side == shakmaty::Color::Black);
                if widgets::segmented(
                    ui,
                    &theme,
                    egui::Id::unique("setup-handicap-side"),
                    &["White is short", "Black is short"],
                    &mut side,
                ) {
                    setup.handicap_side = if side == 0 {
                        shakmaty::Color::White
                    } else {
                        shakmaty::Color::Black
                    };
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if widgets::button(ui, &theme, "No queen (preset)", ButtonKind::Ghost).clicked() {
                        let preset = Handicap::no_queen(setup.handicap_side);
                        setup.handicap_enabled = true;
                        setup.queen = preset.queen;
                        setup.rooks = preset.rooks;
                        setup.bishops = preset.bishops;
                        setup.knights = preset.knights;
                    }
                    let mut queen = usize::from(!setup.queen);
                    if widgets::segmented(
                        ui,
                        &theme,
                        egui::Id::unique("setup-handicap-queen"),
                        &["Queen in", "Queen out"],
                        &mut queen,
                    ) {
                        setup.queen = queen == 1;
                    }
                });
                for (label, value, max) in [
                    ("Rooks removed", &mut setup.rooks, 2usize),
                    ("Bishops removed", &mut setup.bishops, 2),
                    ("Knights removed", &mut setup.knights, 2),
                ] {
                    let mut index = (*value).min(max as u8) as usize;
                    let options: Vec<&str> = (0..=max).map(|n| if n == 0 { "0" } else if n == 1 { "1" } else { "2" }).collect();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(label)
                                .font(FontId::proportional(11.0))
                                .color(theme.text_dim.c()),
                        );
                        if widgets::segmented(
                            ui,
                            &theme,
                            egui::Id::unique(label),
                            &options,
                            &mut index,
                        ) {
                            *value = index as u8;
                        }
                    });
                }
                let handicap = setup.handicap();
                ui.label(
                    RichText::new(if handicap.is_none() {
                        "No pieces removed yet".to_string()
                    } else {
                        handicap.summary()
                    })
                    .font(FontId::proportional(10.5))
                    .color(theme.text_dim.c()),
                );
            }
            ui.add_space(14.0);

            ui.horizontal(|ui| {
                if widgets::button(ui, &theme, "Start game", ButtonKind::Primary).clicked() {
                    start = true;
                }
                if widgets::button(ui, &theme, "Cancel", ButtonKind::Ghost).clicked() {
                    cancel = true;
                }
            });
        });

    if start {
        app.start_setup_game(ctx);
    } else if cancel {
        app.setup = None;
    }
}

fn draw_sidebar(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    egui::Panel::left("sidebar")
        .exact_size(SIDEBAR_W)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme.surface.with_alpha(235))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ui, |ui| {
            ui.add_space(6.0);

            // Brand block.
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), egui::Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(10), theme.accent.with_alpha(28));
                ui.painter().rect_stroke(
                    r,
                    CornerRadius::same(10),
                    Stroke::new(1.0, theme.accent.with_alpha(120)),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "♛",
                    fonts::heading(18.0),
                    theme.accent.c(),
                );
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Chess Trainer")
                            .font(fonts::heading(15.0))
                            .color(theme.text.c()),
                    );
                    ui.label(
                        RichText::new("Grandmaster Salon")
                            .font(FontId::proportional(10.5))
                            .color(theme.text_dim.c()),
                    );
                });
            });

            ui.add_space(18.0);
            widgets::section_label(ui, &theme, "Train");

            // Nav scrolls when the window is short; the profile card stays
            // pinned to the bottom of the sidebar.
            let reserved = 118.0;
            let nav_height = (ui.available_height() - reserved).max(120.0);
            egui::ScrollArea::vertical()
                .id_salt("sidebar-nav")
                .max_height(nav_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // Tight vertical rhythm so all 19 routes fit a 920 px
                    // window, with scrolling kept for shorter ones.
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for route in Route::SUPPLIED {
                        nav_item(app, ui, route, true);
                        // The catalog is the library side of Accounts & Import,
                        // so it sits next to it rather than under "Learn".
                        if route == Route::Accounts {
                            nav_item(app, ui, Route::GameCatalog, true);
                        }
                    }

                    ui.add_space(12.0);
                    widgets::section_label(ui, &theme, "Learn");
                    for route in Route::ADDITIONAL {
                        if route != Route::GameCatalog {
                            nav_item(app, ui, route, true);
                        }
                    }
                });

            ui.add_space(6.0);
            if widgets::button(ui, &theme, "▶  New game", ButtonKind::Primary).clicked() {
                app.open_game_setup(app.opponent.clone(), ui.ctx());
            }
            ui.add_space(6.0);
            widgets::divider(ui, &theme);
            ui.add_space(6.0);

            // Active profile card opens the switcher.
            if let Some(p) = app.active_profile().cloned() {
                let fill = theme.glass_tint.with_alpha(90);
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), egui::Sense::click());
                ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(10),
                    Stroke::new(1.0, theme.glass_border.c()),
                    egui::StrokeKind::Inside,
                );
                let avatar = egui::Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(36.0, 36.0));
                ui.painter().rect_filled(avatar, CornerRadius::same(8), theme.accent.with_alpha(30));
                ui.painter().text(
                    avatar.center(),
                    Align2::CENTER_CENTER,
                    &p.avatar.chars().next().unwrap_or('P').to_string(),
                    fonts::heading(15.0),
                    theme.accent.c(),
                );
                ui.painter().text(
                    rect.min + vec2(54.0, 14.0),
                    Align2::LEFT_CENTER,
                    &p.name,
                    FontId::proportional(13.5),
                    theme.text.c(),
                );
                ui.painter().text(
                    rect.min + vec2(54.0, 32.0),
                    Align2::LEFT_CENTER,
                    "Switch profile",
                    FontId::proportional(10.5),
                    theme.text_dim.c(),
                );
                ui.painter().text(
                    egui::pos2(rect.right() - 14.0, rect.center().y),
                    Align2::CENTER_CENTER,
                    "⇅",
                    fonts::heading(13.0),
                    theme.text_dim.c(),
                );
                if resp.clicked() {
                    app.profile_menu_open = !app.profile_menu_open;
                    app.rename_seeded = false;
                    app.delete_confirm = None;
                }
            }

            ui.add_space(8.0);
            if app.show_route_index {
                ui.label(
                    RichText::new(format!("{} routes", Route::SUPPLIED.len() + Route::ADDITIONAL.len()))
                        .font(fonts::mono(10.0))
                        .color(theme.text_dim.c()),
                );
            }
        });
}

fn nav_item(app: &mut App, ui: &mut egui::Ui, route: Route, compact: bool) {    let theme = app.theme().clone();
    let selected = app.route == route;
    let h = if compact { 30.0 } else { 34.0 };
    let (rect, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::click());

    if selected {
        ui.painter().rect_filled(rect, CornerRadius::same(9), theme.accent.with_alpha(26));
        // Left accent bar.
        let bar = egui::Rect::from_min_size(rect.min + vec2(0.0, 7.0), vec2(3.0, h - 14.0));
        ui.painter().rect_filled(bar, CornerRadius::same(2), theme.accent.c());
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(9), theme.text.with_alpha(10));
    }

    let fg = if selected { theme.accent.c() } else { theme.text_dim.c() };
    let icon_rect = egui::Rect::from_center_size(
        rect.min + vec2(22.0, h / 2.0),
        vec2(13.0, 13.0),
    );
    paint_mark(ui, icon_rect, mark_for(route), fg);
    ui.painter().text(
        rect.min + vec2(38.0, h / 2.0),
        Align2::LEFT_CENTER,
        route.title(),
        FontId::proportional(12.5),
        if selected { theme.text.c() } else { theme.text_dim.c() },
    );

    // Reference keeps the additional Learn surfaces out of the main list; the
    // eyebrow marks them as secondary.
    if Route::ADDITIONAL.contains(&route) {
        ui.painter().text(
            egui::pos2(rect.right() - 12.0, rect.center().y),
            Align2::RIGHT_CENTER,
            "new",
            FontId::proportional(9.5),
            theme.accent.with_alpha(140),
        );
    }

    if resp.clicked() {
        app.navigate(route, ui.ctx());
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(9),
            Stroke::new(2.0, theme.accent_highlight.c()),
            egui::StrokeKind::Inside,
        );
    }
}

fn draw_topbar(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    egui::Panel::top("topbar")
        .exact_size(58.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme.bg.c().gamma_multiply(1.4))
                .inner_margin(egui::Margin::symmetric(24, 10)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(app.route.eyebrow())
                        .font(fonts::heading(10.5))
                        .color(theme.text_dim.c()),
                );
                ui.label(
                    RichText::new("·")
                        .font(fonts::heading(10.5))
                        .color(theme.text_dim.c()),
                );
                ui.label(
                    RichText::new(app.route.title())
                        .font(FontId::proportional(12.0))
                        .color(theme.text.c()),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, &theme, "Shortcuts  ?", ButtonKind::Ghost).clicked() {
                        app.show_shortcuts = !app.show_shortcuts;
                    }
                    if widgets::button(ui, &theme, "Theme", ButtonKind::Ghost).clicked() {
                        app.navigate(Route::ThemeEditor, ui.ctx());
                    }
                    // Theme quick toggle between the two presets.
                    let current = app.themes.active;
                    let label = app.theme().name.clone();
                    if widgets::button(ui, &theme, &format!("◐ {label}"), ButtonKind::Secondary).clicked() {
                        let next = (current + 1) % app.themes.themes.len();
                        app.themes.set_active(next);
                        app.themes.apply(ui.ctx());
                        crate::app::persist_theme(&app.db, app.active_profile, &app.themes);
                    }
                });
            });
        });
}

fn draw_footer(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let snap = app.monitor.snapshot();
    egui::Panel::bottom("footer")
        .exact_size(FOOTER_H)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme.bg.c().gamma_multiply(1.5))
                .inner_margin(egui::Margin::symmetric(20, 4)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let dim = theme.text_dim.c();
                let small = fonts::mono(10.5);

                if app.monitor.available() && !snap.stale() {
                    ui.label(RichText::new("RAM").font(small.clone()).color(dim));
                    ui.label(
                        RichText::new(format!(
                            "{:.0} MB / {:.1} GB",
                            snap.ram_used as f64 / 1024.0 / 1024.0,
                            snap.ram_total_gb()
                        ))
                        .font(small.clone())
                        .color(theme.text.c()),
                    );
                    ui.label(RichText::new("·").font(small.clone()).color(dim));
                    ui.label(RichText::new("CPU").font(small.clone()).color(dim));
                    ui.label(
                        RichText::new(format!("{:.0}%", snap.cpu))
                            .font(small.clone())
                            .color(theme.text.c()),
                    );
                } else {
                    ui.label(
                        RichText::new("system metrics unavailable")
                            .font(small.clone())
                            .color(dim),
                    );
                }

                ui.label(RichText::new("·").font(small.clone()).color(dim));

                let (engine_text, engine_colour) = match &app.engine_status {
                    crate::app::EngineStatus::Found { label, .. } => {
                        (label.clone(), theme.good.c())
                    }
                    crate::app::EngineStatus::NotFound(_) => {
                        ("engine missing".to_string(), theme.bad.c())
                    }
                };
                ui.label(RichText::new(engine_text).font(small.clone()).color(engine_colour));

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mode = if app.perf.low_end_mode { "Low-end ON" } else { "Normal mode" };
                    let colour = if app.perf.low_end_mode { theme.warn.c() } else { dim };
                    ui.label(RichText::new(mode).font(small.clone()).color(colour));
                    ui.label(RichText::new("·").font(small.clone()).color(dim));
                    ui.label(
                        RichText::new(format!("{} MB hash · {} thread(s)", app.perf.hash_mb, app.perf.threads))
                            .font(small.clone())
                            .color(dim),
                    );
                    ui.label(RichText::new("·").font(small.clone()).color(dim));
                    if let Some(p) = app.active_profile() {
                        ui.label(
                            RichText::new(format!("profile: {}", p.name))
                                .font(small.clone())
                                .color(theme.accent.c()),
                        );
                    }
                });
            });
        });
}

fn draw_profile_menu(app: &mut App, ctx: &egui::Context) {
    if !app.profile_menu_open {
        return;
    }
    let theme = app.theme().clone();
    let mut close = false;
    egui::Window::new("Profiles")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::LEFT_BOTTOM, vec2(24.0, -(FOOTER_H + 16.0)))
        .default_width(300.0)
        .frame(
            egui::Frame::NONE
                .fill(theme.surface.c())
                .stroke(Stroke::new(1.0, theme.glass_border.c()))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            widgets::section_label(ui, &theme, "Switch profile");
            let profiles = app.profiles.clone();
            for p in &profiles {
                let selected = p.id == app.active_profile;
                let (rect, resp) = ui.allocate_exact_size(
                    vec2(ui.available_width(), 38.0),
                    egui::Sense::click(),
                );
                if selected {
                    ui.painter().rect_filled(rect, CornerRadius::same(8), theme.accent.with_alpha(22));
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(8), theme.text.with_alpha(10));
                }
                ui.painter().text(
                    rect.min + vec2(10.0, 19.0),
                    Align2::LEFT_CENTER,
                    &p.name,
                    FontId::proportional(13.0),
                    theme.text.c(),
                );
                ui.painter().text(
                    egui::pos2(rect.right() - 10.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    if selected { "active" } else { "" },
                    FontId::proportional(10.0),
                    theme.accent.c(),
                );
                if resp.clicked() && !selected {
                    app.switch_profile(p.id, ui.ctx());
                    close = true;
                }
            }

            ui.add_space(8.0);
            widgets::divider(ui, &theme);
            ui.add_space(8.0);
            widgets::section_label(ui, &theme, "New profile");
            ui.horizontal(|ui| {
                let edit = egui::TextEdit::singleline(&mut app.new_profile_name)
                    .hint_text("Name")
                    .desired_width(180.0);
                ui.add(edit);
                if widgets::button(ui, &theme, "Create", ButtonKind::Primary).clicked() {
                    match app.create_profile(ui.ctx()) {
                        Ok(()) => close = true,
                        Err(e) => app.toast(format!("Could not create profile: {e}"), true),
                    }
                }
            });

            ui.add_space(10.0);
            widgets::divider(ui, &theme);
            ui.add_space(8.0);
            widgets::section_label(ui, &theme, "Manage active profile");

            let Some(active) = app.active_profile().cloned() else {
                return;
            };
            if !app.rename_seeded {
                app.rename_buffer = active.name.clone();
                app.rename_seeded = true;
            }

            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.rename_buffer)
                        .desired_width(180.0),
                );
                let unchanged = app.rename_buffer.trim() == active.name;
                if widgets::button(ui, &theme, "Rename", ButtonKind::Secondary).clicked()
                    && !unchanged
                {
                    let new_name = app.rename_buffer.trim().to_string();
                    match app.db.rename_profile(active.id, &new_name) {
                        Ok(()) => match app.db.profiles() {
                            Ok(list) => {
                                app.profiles = list;
                                app.toast(format!("Renamed to {new_name}"), false);
                            }
                            Err(e) => app.toast(format!("Reload failed: {e}"), true),
                        },
                        Err(e) => app.toast(format!("Rename failed: {e}"), true),
                    }
                }
            });

            ui.add_space(10.0);
            if app.profiles.len() <= 1 {
                ui.label(
                    RichText::new("The last profile cannot be deleted.")
                        .font(FontId::proportional(11.0))
                        .color(theme.text_dim.c()),
                );
            } else if app.delete_confirm == Some(active.id) {
                ui.label(
                    RichText::new(format!(
                        "Delete “{}” and every game, review and setting it owns?",
                        active.name
                    ))
                    .font(FontId::proportional(11.5))
                    .color(theme.bad.c()),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if widgets::button(ui, &theme, "Delete permanently", ButtonKind::Danger)
                        .clicked()
                    {
                        match app.db.delete_profile(active.id) {
                            Ok(()) => match app.db.profiles() {
                                Ok(list) => {
                                    app.profiles = list.clone();
                                    app.delete_confirm = None;
                                    if let Some(first) = list.first() {
                                        let id = first.id;
                                        app.switch_profile(id, ui.ctx());
                                    }
                                    app.toast("Profile deleted", false);
                                }
                                Err(e) => app.toast(format!("Reload failed: {e}"), true),
                            },
                            Err(e) => app.toast(format!("Delete failed: {e}"), true),
                        }
                    }
                    if widgets::button(ui, &theme, "Cancel", ButtonKind::Ghost).clicked() {
                        app.delete_confirm = None;
                    }
                });
            } else if widgets::button(ui, &theme, "Delete profile", ButtonKind::Danger).clicked() {
                app.delete_confirm = Some(active.id);
            }
        });
    if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.profile_menu_open = false;
    }
}

fn draw_toasts(app: &mut App, ctx: &egui::Context) {
    if app.toasts.is_empty() {
        return;
    }
    let theme = app.theme().clone();
    let toasts = app.toasts.clone();
    egui::Area::new(egui::Id::unique("toasts"))
        .anchor(Align2::RIGHT_TOP, vec2(-20.0, 70.0))
        .show(ctx, |ui| {
            for (msg, _, error) in toasts.iter().rev().take(4) {
                let colour = if *error { theme.bad.c() } else { theme.good.c() };
                egui::Frame::NONE
                    .fill(theme.surface.c())
                    .stroke(Stroke::new(1.0, colour.gamma_multiply(0.6)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(14, 9))
                    .show(ui, |ui| {
                        ui.label(RichText::new(msg).font(FontId::proportional(12.5)).color(colour));
                    });
            }
        });
}

fn route_content(app: &mut App, ui: &mut egui::Ui) {
    match app.route {
        Route::Home => crate::ui::screens::home::draw(app, ui),
        Route::Settings => crate::ui::screens::settings::draw(app, ui),
        Route::ThemeEditor => crate::ui::screens::theme_editor::draw(app, ui),
        Route::LearnHome => crate::ui::screens::learn::draw(app, ui),
        Route::BotLadder => crate::ui::screens::ladder::draw(app, ui),
        Route::BotBuilder => crate::ui::screens::bot_builder::draw(app, ui),
        Route::Calibration => crate::ui::screens::calibration::draw(app, ui),
        Route::LiveGame => crate::ui::screens::live_game::draw(app, ui, false),
        Route::LiveGameWood => crate::ui::screens::live_game::draw(app, ui, true),
        Route::GameReview => crate::ui::screens::game_review::draw(app, ui, false),
        Route::ReviewQueue => crate::ui::screens::queue::draw(app, ui),
        Route::Accounts => crate::ui::screens::accounts::draw(app, ui),
        Route::GameCatalog => crate::ui::screens::catalog::draw(app, ui),
        other => crate::ui::screens::stub::draw(app, ui, other),
    }
}

/// Shared page header used by every screen so layouts stay consistent.
pub fn page_header(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    title: &str,
    subtitle: &str,
    right: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new(title)
                    .font(fonts::heading(26.0))
                    .color(theme.text.c()),
            );
            if !subtitle.is_empty() {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(subtitle)
                        .font(FontId::proportional(13.0))
                        .color(theme.text_dim.c()),
                );
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            right(ui);
        });
    });
    ui.add_space(18.0);
}

/// Painted navigation marks. Chosen over unicode glyphs so every route renders
/// identically on every platform and font set.
#[derive(Clone, Copy)]
enum Mark {
    Diamond,
    Triangle,
    CircleDot,
    Square,
    Chevrons,
    Bars,
    FilledDiamond,
    Plus,
    Grid,
    Ring,
    HalfRing,
    Lines,
    Graph,
    Pencil,
    Play,
    Target,
    Stack,
    Shelf,
}

fn mark_for(route: Route) -> Mark {
    match route {
        Route::Home => Mark::FilledDiamond,
        Route::BotLadder => Mark::Triangle,
        Route::LiveGame => Mark::CircleDot,
        Route::GameReview => Mark::Square,
        Route::Accounts => Mark::Chevrons,
        Route::Insights => Mark::Bars,
        Route::Puzzles => Mark::Diamond,
        Route::BotBuilder => Mark::Plus,
        Route::Training => Mark::Grid,
        Route::Settings => Mark::Ring,
        Route::LiveGameWood => Mark::CircleDot,
        Route::ThemeEditor => Mark::HalfRing,
        Route::LearnHome => Mark::Lines,
        Route::PathwayMap => Mark::Graph,
        Route::CourseCreator => Mark::Pencil,
        Route::LessonPlayer => Mark::Play,
        Route::Calibration => Mark::Target,
        Route::ReviewQueue => Mark::Stack,
        Route::GameCatalog => Mark::Shelf,
    }
}

fn paint_mark(ui: &egui::Ui, r: egui::Rect, mark: Mark, colour: egui::Color32) {
    let p = ui.painter();
    let stroke = Stroke::new(1.3, colour);
    let c = r.center();
    let h = r.width() / 2.0;
    match mark {
        Mark::Diamond => {
            p.add(egui::Shape::closed_line(
                vec![
                    egui::pos2(c.x, c.y - h),
                    egui::pos2(c.x + h, c.y),
                    egui::pos2(c.x, c.y + h),
                    egui::pos2(c.x - h, c.y),
                ],
                stroke,
            ));
        }
        Mark::FilledDiamond => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x, c.y - h),
                    egui::pos2(c.x + h, c.y),
                    egui::pos2(c.x, c.y + h),
                    egui::pos2(c.x - h, c.y),
                ],
                colour,
                Stroke::NONE,
            ));
        }
        Mark::Triangle => {
            p.add(egui::Shape::closed_line(
                vec![
                    egui::pos2(c.x, c.y - h),
                    egui::pos2(c.x + h, c.y + h * 0.8),
                    egui::pos2(c.x - h, c.y + h * 0.8),
                ],
                stroke,
            ));
        }
        Mark::CircleDot => {
            p.circle_stroke(c, h, stroke);
            p.circle_filled(c, h * 0.34, colour);
        }
        Mark::Square => {
            p.rect_stroke(
                egui::Rect::from_center_size(c, egui::vec2(h * 1.7, h * 1.7)),
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        Mark::Chevrons => {
            for dx in [0.0, 4.0] {
                p.add(egui::Shape::line(
                    vec![
                        egui::pos2(c.x - h + dx, c.y - h * 0.7),
                        egui::pos2(c.x + dx, c.y),
                        egui::pos2(c.x - h + dx, c.y + h * 0.7),
                    ],
                    stroke,
                ));
            }
        }
        Mark::Bars => {
            for (i, frac) in [0.45f32, 0.8, 0.62].iter().enumerate() {
                let x = c.x - h + i as f32 * (h * 0.8);
                p.line_segment(
                    [
                        egui::pos2(x, c.y + h * 0.8),
                        egui::pos2(x, c.y + h * 0.8 - h * 1.6 * frac),
                    ],
                    stroke,
                );
            }
        }
        Mark::Plus => {
            p.line_segment([egui::pos2(c.x - h, c.y), egui::pos2(c.x + h, c.y)], stroke);
            p.line_segment([egui::pos2(c.x, c.y - h), egui::pos2(c.x, c.y + h)], stroke);
        }
        Mark::Grid => {
            let s = h * 0.8;
            for dx in [-s, s] {
                for dy in [-s, s] {
                    p.rect_stroke(
                        egui::Rect::from_center_size(egui::pos2(c.x + dx * 0.9, c.y + dy * 0.9), egui::vec2(s * 1.4, s * 1.4)),
                        CornerRadius::same(1),
                        Stroke::new(1.1, colour),
                        egui::StrokeKind::Middle,
                    );
                }
            }
        }
        Mark::Ring => {
            p.circle_stroke(c, h * 0.85, stroke);
            p.circle_stroke(c, h * 0.28, stroke);
        }
        Mark::HalfRing => {
            p.circle_stroke(c, h * 0.85, stroke);
            p.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x, c.y - h * 0.85),
                    egui::pos2(c.x, c.y + h * 0.85),
                    egui::pos2(c.x - h * 0.85, c.y),
                ],
                colour.gamma_multiply(0.55),
                Stroke::NONE,
            ));
        }
        Mark::Lines => {
            for (i, w) in [1.6f32, 1.2, 0.9].iter().enumerate() {
                let y = c.y - h * 0.6 + i as f32 * h * 0.62;
                p.line_segment(
                    [egui::pos2(c.x - h, y), egui::pos2(c.x - h + h * 2.0 * w, y)],
                    stroke,
                );
            }
        }
        Mark::Graph => {
            let a = egui::pos2(c.x - h, c.y + h * 0.6);
            let b = egui::pos2(c.x, c.y - h * 0.2);
            let d = egui::pos2(c.x + h, c.y + h * 0.7);
            p.line_segment([a, b], stroke);
            p.line_segment([b, d], stroke);
            for pt in [a, b, d] {
                p.circle_filled(pt, 1.8, colour);
            }
        }
        Mark::Pencil => {
            p.line_segment(
                [egui::pos2(c.x - h * 0.7, c.y + h * 0.7), egui::pos2(c.x + h * 0.8, c.y - h * 0.8)],
                Stroke::new(1.8, colour),
            );
            p.line_segment(
                [egui::pos2(c.x - h * 0.9, c.y + h * 0.9), egui::pos2(c.x - h * 0.35, c.y + h * 0.75)],
                Stroke::new(1.4, colour),
            );
        }
        Mark::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - h * 0.55, c.y - h * 0.8),
                    egui::pos2(c.x + h * 0.85, c.y),
                    egui::pos2(c.x - h * 0.55, c.y + h * 0.8),
                ],
                colour,
                Stroke::NONE,
            ));
        }
        Mark::Target => {
            p.circle_stroke(c, h * 0.9, stroke);
            p.circle_stroke(c, h * 0.42, Stroke::new(1.1, colour));
        }
        Mark::Stack => {
            for i in 0..3 {
                let y = c.y - h * 0.6 + i as f32 * h * 0.62;
                p.line_segment([egui::pos2(c.x - h * 0.9, y), egui::pos2(c.x + h * 0.9, y)], stroke);
            }
        }
        Mark::Shelf => {
            // Two list rows, each a thumbnail square followed by a title line.
            for i in 0..2 {
                let y = c.y - h * 0.45 + i as f32 * h * 0.9;
                p.rect_stroke(
                    egui::Rect::from_center_size(
                        egui::pos2(c.x - h * 0.55, y),
                        egui::vec2(h * 0.7, h * 0.7),
                    ),
                    CornerRadius::same(1),
                    Stroke::new(1.1, colour),
                    egui::StrokeKind::Middle,
                );
                p.line_segment(
                    [egui::pos2(c.x - h * 0.05, y), egui::pos2(c.x + h * 0.9, y)],
                    stroke,
                );
            }
        }
    }
}

