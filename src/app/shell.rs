//! Application shell: persistent sidebar, top bar, footer strip and routing.

use egui::{Align2, CornerRadius, FontId, RichText, Stroke, vec2};

use crate::app::{App, Route};
use crate::assets::fonts;
use crate::session::{ColourChoice, Handicap, TimeControl};
use crate::theme::{
    DRAWER_CLOSE_S, DRAWER_CONTENT_GAP, DRAWER_GAP, DRAWER_HEADER_H, DRAWER_MARKER_H,
    DRAWER_MARKER_INSET, DRAWER_MARKER_W, DRAWER_OPEN_S, DRAWER_PAD_X, DRAWER_PAD_Y,
    DRAWER_ROW_GAP, DRAWER_ROW_H, DRAWER_ROW_PAD_X, DRAWER_ROW_RADIUS, DRAWER_SCROLLBAR_MIN_H,
    DRAWER_SCROLLBAR_THIN_W, DRAWER_SCROLLBAR_W, DRAWER_SCROLL_BOTTOM, DRAWER_SECTION_GAP,
    DRAWER_SLIDE, DRAWER_W, RAIL_INSET, RAIL_SLOT_W, RAIL_TILE, RAIL_W,
};
use crate::ui::widgets::{self, ButtonKind};
use egui::containers::scroll_area::ScrollBarVisibility;
use egui::style::ScrollStyle;

const FOOTER_H: f32 = 30.0;

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let _span = tracing::trace_span!("shell_draw").entered();
    // Paint the window background first: eframe built this frame's root Ui
    // before the theme visuals were applied, so it would otherwise fall back to
    // egui's default dark panel colour.
    app.theme()
        .paint_background(ui.ctx(), ui.painter(), ui.max_rect());

    if app.recovery.issue.is_some() {
        crate::ui::screens::recovery::draw(app, ui);
        return;
    }

    if app.active_profile().is_none() {
        crate::ui::screens::welcome::draw(app, ui);
        return;
    }

    crate::shortcuts::handle(app, ui.ctx());
    draw_sidebar(app, ui);
    let drawer_progress = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(egui::Id::unique("sidebar-drawer-progress")).unwrap_or(0.0));
    let live_route = matches!(
        app.route,
        Route::LiveGame
            | Route::LiveGameWood
            | Route::GameReview
            | Route::LearnHome
            | Route::Puzzles
    );
    if !live_route {
        draw_topbar(app, ui, drawer_progress);
        draw_footer(app, ui, drawer_progress);
    }

    // Whatever the panels leave behind is the content area. The rect is taken
    // explicitly so the inner layout cannot shrink-wrap its cards. The live
    // game owns the full height beside the rail and lays itself out from the
    // window rect, so it gets no page padding or scroll wrapper.
    let pad = if live_route { 0.0 } else { 28.0 };
    let mut content_rect = ui
        .available_rect_before_wrap()
        .shrink2(egui::vec2(pad, pad));
    if drawer_progress > 0.0 {
        // Keep the page header and screen content clear of the open drawer so
        // the overlay never covers them; the offset follows the same eased
        // animation as the drawer itself.
        let avoid_left = drawer_avoid_left(ui.ctx());
        let extra = ((avoid_left - content_rect.left()).max(0.0) * drawer_progress)
            .min((content_rect.width() - 180.0).max(0.0));
        content_rect.min.x += extra;
    }
    let mut content = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(content_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    if live_route {
        route_content(app, &mut content);
        draw_profile_menu(app, ui.ctx());
        crate::shortcuts::draw_sheet(app, ui.ctx());
        draw_game_setup(app, ui.ctx());
        draw_busy(app, ui.ctx());
        draw_toasts(app, ui.ctx());
        crate::legal::ui::draw_overlays(app, ui.ctx());
        return;
    }
    let scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
    #[cfg(feature = "capture-tool")]
    let scroll = match crate::capture::scroll_offset() {
        Some(offset) => scroll.vertical_scroll_offset(offset),
        None => scroll,
    };
    #[cfg(feature = "capture-tool")]
    let pin_scroll_height = crate::capture::scroll_offset().is_some();
    scroll.show(&mut content, |ui| {
        route_content(app, ui);
        // Capture frames use a fixed offset, so pin the scroll extent above the
        // natural content height. This keeps the scrollbar thumb geometry the
        // same across runs even when off-screen content height shifts by a
        // pixel; the visible layout is unchanged.
        #[cfg(feature = "capture-tool")]
        if pin_scroll_height {
            ui.set_min_height(4000.0);
        }
    });

    draw_profile_menu(app, ui.ctx());
    crate::shortcuts::draw_sheet(app, ui.ctx());
    draw_game_setup(app, ui.ctx());
    draw_busy(app, ui.ctx());
    draw_toasts(app, ui.ctx());
    crate::legal::ui::draw_overlays(app, ui.ctx());
}

fn draw_busy(app: &mut App, ctx: &egui::Context) {
    if !app.profile_busy {
        return;
    }
    let theme = app.theme().clone();
    egui::Area::new(egui::Id::unique("profile-busy"))
        .anchor(Align2::RIGHT_TOP, vec2(-20.0, 70.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(theme.surface.c())
                .stroke(Stroke::new(1.0, theme.border.c()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(14, 9))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Loading profile…")
                            .font(FontId::proportional(12.5))
                            .color(theme.text_dim.c()),
                    );
                });
        });
}

/// The new-game sheet: opponent, colour, time control and handicap. Drawn as
/// a window so it can open over any screen, and every value it collects is
/// persisted per profile by [`crate::app::GameSetup::save`].
fn draw_game_setup(app: &mut App, ctx: &egui::Context) {
    if app.setup.is_none() {
        if app.setup_loading {
            let theme = app.theme().clone();
            egui::Window::new("game-setup-loading")
                .id(egui::Id::unique("game-setup-loading"))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .frame(
                    egui::Frame::NONE
                        .fill(theme.surface.c())
                        .stroke(Stroke::new(1.0, theme.border.c()))
                        .corner_radius(CornerRadius::same(theme.radius.min(20.0) as u8))
                        .inner_margin(egui::Margin::same(18)),
                )
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("Loading game setup…")
                            .font(FontId::proportional(12.5))
                            .color(theme.text_dim.c()),
                    );
                });
        }
        return;
    }
    let theme = app.theme().clone();
    let locale = app.locale;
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
                .stroke(Stroke::new(1.0, theme.border.c()))
                .corner_radius(CornerRadius::same(theme.radius.min(20.0) as u8))
                .inner_margin(egui::Margin::same(20)),
        )
        .show(ctx, |ui| {
            ui.set_width(360.0);
            let Some(setup) = app.setup.as_mut() else {
                return;
            };

            widgets::section_label(
                ui,
                &theme,
                match setup.mode {
                    crate::ui::screens::live_game::GameMode::Coach => "New coach game",
                    crate::ui::screens::live_game::GameMode::Bot => "New game",
                },
            );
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

            widgets::section_label(ui, &theme, locale.pick("Colour", "Color"));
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
                        ButtonKind::Secondary
                    } else {
                        ButtonKind::Ghost
                    };
                    if widgets::button(ui, &theme, label, kind).clicked() {
                        setup.control = i;
                        setup.custom_control = None;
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
            if widgets::toggle(
                ui,
                &theme,
                &mut setup.handicap_enabled,
                "Start from a handicap",
            )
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
                    if widgets::button(ui, &theme, "No queen (preset)", ButtonKind::Ghost).clicked()
                    {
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
                    let options: Vec<&str> = (0..=max)
                        .map(|n| {
                            if n == 0 {
                                "0"
                            } else if n == 1 {
                                "1"
                            } else {
                                "2"
                            }
                        })
                        .collect();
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
            ui.add_space(12.0);

            // Hints belong to coach games only; bot games never show them.
            if matches!(
                setup.mode,
                crate::ui::screens::live_game::GameMode::Coach
            ) {
                widgets::section_label(ui, &theme, "Hints");
                ui.add_space(2.0);
                widgets::toggle(ui, &theme, &mut setup.allow_hints, "Allow hints");
                ui.label(
                    RichText::new(
                        "Off by default. When on, a Hint button appears in this game only.",
                    )
                    .font(FontId::proportional(10.5))
                    .color(theme.text_dim.c()),
                );
                ui.add_space(14.0);
            } else {
                setup.allow_hints = false;
            }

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

/// Primary destinations on the icon-only rail. The group lists every route
/// that lights the entry up.
struct RailEntry {
    label: &'static str,
    icon: &'static str,
    route: Route,
    group: &'static [Route],
}

const PLAY_GROUP: &[Route] = &[
    Route::LiveGame,
    Route::LiveGameWood,
    Route::BotBuilder,
    Route::Puzzles,
    Route::Calibration,
];
const BOTS_GROUP: &[Route] = &[Route::BotLadder];
const REVIEW_GROUP: &[Route] = &[
    Route::GameReview,
    Route::ReviewQueue,
    Route::GameCatalog,
    Route::Accounts,
];
const LEARN_GROUP: &[Route] = &[
    Route::LearnHome,
    Route::Training,
    Route::PathwayMap,
    Route::CourseCreator,
    Route::LessonPlayer,
];
const SETTINGS_GROUP: &[Route] = &[Route::Settings, Route::ThemeEditor];

const RAIL: &[RailEntry] = &[
    RailEntry {
        label: "Play",
        icon: "play",
        route: Route::LiveGame,
        group: PLAY_GROUP,
    },
    RailEntry {
        label: "Bots",
        icon: "route-bot-ladder",
        route: Route::BotLadder,
        group: BOTS_GROUP,
    },
    RailEntry {
        label: "Review",
        icon: "route-game-review",
        route: Route::GameReview,
        group: REVIEW_GROUP,
    },
    RailEntry {
        label: "Learn",
        icon: "route-learn",
        route: Route::LearnHome,
        group: LEARN_GROUP,
    },
    RailEntry {
        label: "Settings",
        icon: "route-settings",
        route: Route::Settings,
        group: SETTINGS_GROUP,
    },
];

/// Secondary destinations, grouped for the collapsible overflow panel. The
/// primary rail entries and the legacy settings/theme routes are not repeated.
const MORE_GROUPS: &[(&str, &[Route])] = &[
    (
        "Play",
        &[Route::BotBuilder, Route::Puzzles, Route::Calibration],
    ),
    ("Coach", &[Route::Insights]),
    (
        "Review",
        &[Route::ReviewQueue, Route::GameCatalog, Route::Accounts],
    ),
    (
        "Learn",
        &[Route::PathwayMap, Route::CourseCreator, Route::LessonPlayer],
    ),
];

/// Persistent state for the rail's side drawer: linear animation progress,
/// keyboard focus and a one-frame request to scroll the focused row into view.
#[derive(Clone, Copy)]
struct DrawerState {
    t: f32,
    last_time: f64,
    focus: Option<usize>,
    scroll_to_focus: bool,
    was_open: bool,
}

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

fn drawer_left() -> f32 {
    RAIL_INSET + RAIL_W + DRAWER_GAP
}

fn drawer_width(screen: egui::Rect) -> f32 {
    (screen.right() - RAIL_INSET - drawer_left())
        .max(0.0)
        .min(DRAWER_W)
}

fn drawer_avoid_left(ctx: &egui::Context) -> f32 {
    drawer_left() + drawer_width(ctx.content_rect()) + DRAWER_CONTENT_GAP
}

fn total_more_entries() -> usize {
    MORE_GROUPS.iter().map(|(_, routes)| routes.len()).sum()
}

fn route_at(index: usize) -> Option<Route> {
    let mut offset = 0usize;
    for (_, routes) in MORE_GROUPS {
        if index < offset + routes.len() {
            return Some(routes[index - offset]);
        }
        offset += routes.len();
    }
    None
}

fn draw_sidebar(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let more_id = egui::Id::unique("sidebar-more-open");
    let mut more_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(more_id))
        .unwrap_or(false);

    egui::Panel::left("sidebar")
        .exact_size(RAIL_SLOT_W)
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(egui::Color32::TRANSPARENT))
        .show(ui, |ui| {
            let slot = ui.max_rect();
            // Floating rail container: inset from the window edge, raised dark
            // surface, hairline border and a barely visible top highlight.
            let rail_rect = egui::Rect::from_min_max(
                egui::pos2(slot.left() + RAIL_INSET, slot.top() + RAIL_INSET),
                egui::pos2(slot.right() - RAIL_INSET, slot.bottom() - RAIL_INSET),
            );
            let radius = CornerRadius::same(theme.rail_radius.round().clamp(0.0, 255.0) as u8);
            let painter = ui.painter();
            painter.rect_filled(rail_rect, radius, theme.rail_surface.c());
            painter.rect_stroke(
                rail_rect,
                radius,
                Stroke::new(1.0, theme.border.c()),
                egui::StrokeKind::Inside,
            );
            let inset = theme.rail_radius + 2.0;
            painter.line_segment(
                [
                    egui::pos2(rail_rect.left() + inset, rail_rect.top() + 1.0),
                    egui::pos2(rail_rect.right() - inset, rail_rect.top() + 1.0),
                ],
                Stroke::new(1.0, theme.top_highlight.c()),
            );
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::unique("sidebar-rail-rect"), rail_rect);
            });

            let mut rail = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("rail-inner")
                    .max_rect(rail_rect.shrink2(egui::vec2(0.0, 10.0)))
                    .layout(egui::Layout::top_down(egui::Align::Center)),
            );
            rail.spacing_mut().item_spacing.y = 4.0;
            rail.add_space(4.0);
            // Brand mark doubles as Home.
            rail_button(
                &mut rail,
                app,
                &theme,
                "Home",
                "brand",
                app.route == Route::Home,
                Some(Route::Home),
            );
            rail.add_space(10.0);
            for entry in RAIL {
                if entry.route == Route::Settings {
                    continue;
                }
                let active = app.route == entry.route || entry.group.contains(&app.route);
                rail_button(
                    &mut rail,
                    app,
                    &theme,
                    entry.label,
                    entry.icon,
                    active,
                    Some(entry.route),
                );
            }

            // Bottom cluster: overflow, hairline divider, Settings, profile.
            let bottom_reserve = 180.0;
            if rail.available_height() > bottom_reserve + 4.0 {
                rail.add_space(rail.available_height() - bottom_reserve);
            }
            if rail_button(&mut rail, app, &theme, "More", "more", more_open, None).clicked() {
                more_open = !more_open;
            }
            let (divider_rect, _) =
                rail.allocate_exact_size(egui::vec2(34.0, 11.0), egui::Sense::hover());
            rail.painter().line_segment(
                [
                    egui::pos2(divider_rect.center().x - 17.0, divider_rect.center().y),
                    egui::pos2(divider_rect.center().x + 17.0, divider_rect.center().y),
                ],
                Stroke::new(1.0, theme.border.c()),
            );
            if let Some(settings) = RAIL.iter().find(|e| e.route == Route::Settings) {
                let active = app.route == settings.route || settings.group.contains(&app.route);
                rail_button(
                    &mut rail,
                    app,
                    &theme,
                    settings.label,
                    settings.icon,
                    active,
                    Some(settings.route),
                );
            }
            rail.add_space(4.0);

            // Active profile avatar opens the switcher.
            let (initial, profile_name) = app
                .active_profile()
                .map(|p| {
                    (
                        p.avatar.chars().next().unwrap_or('P').to_string(),
                        p.name.clone(),
                    )
                })
                .unwrap_or_else(|| ("P".into(), "Profile".into()));
            let (rect, resp) =
                rail.allocate_exact_size(egui::vec2(38.0, 38.0), egui::Sense::click());
            let avatar_radius = CornerRadius::same(19);
            rail.painter().rect_filled(
                rect,
                avatar_radius,
                if resp.hovered() {
                    theme.surface_3.c()
                } else {
                    theme.surface_2.c()
                },
            );
            rail.painter().rect_stroke(
                rect,
                avatar_radius,
                Stroke::new(
                    1.0,
                    if app.profile_menu_open {
                        theme.accent.c()
                    } else {
                        theme.border.c()
                    },
                ),
                egui::StrokeKind::Inside,
            );
            rail.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                initial,
                fonts::heading(14.0),
                theme.text.c(),
            );
            let resp = resp.on_hover_ui(|ui| {
                ui.label(
                    RichText::new(format!("{profile_name} · Switch profile"))
                        .font(FontId::proportional(12.0))
                        .color(theme.text.c()),
                );
            });
            if resp.clicked() {
                app.profile_menu_open = !app.profile_menu_open;
                app.rename_seeded = false;
                app.delete_confirm = None;
            }
        });

    ui.ctx()
        .data_mut(|d| d.insert_temp(more_id, more_open));

    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let state_id = egui::Id::unique("sidebar-drawer-state");
    let mut state = ctx
        .data(|d| d.get_temp::<DrawerState>(state_id))
        .unwrap_or(DrawerState {
            t: 0.0,
            last_time: now,
            focus: Some(0),
            scroll_to_focus: false,
            was_open: false,
        });
    if more_open && !state.was_open {
        state.focus = Some(0);
        state.scroll_to_focus = true;
    }
    state.was_open = more_open;
    let dt = (now - state.last_time).clamp(0.0, 0.1) as f32;
    state.last_time = now;
    let target = if more_open { 1.0 } else { 0.0 };
    let duration = if target > state.t {
        DRAWER_OPEN_S
    } else {
        DRAWER_CLOSE_S
    };
    let step = if duration > 0.0 { dt / duration } else { 1.0 };
    if state.t < target {
        state.t = (state.t + step).min(target);
    } else if state.t > target {
        state.t = (state.t - step).max(target);
    }
    if (state.t - target).abs() > f32::EPSILON {
        ctx.request_repaint();
    }
    let eased = ease_out_cubic(state.t);
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::unique("sidebar-drawer-progress"), eased);
    });

    if state.t <= 0.0001 {
        if !more_open {
            state.focus = None;
        }
        ctx.data_mut(|d| d.insert_temp(state_id, state));
        return;
    }

    let feedback_index = total_more_entries();
    let total = feedback_index + 1;
    if more_open {
        if state.focus.is_none_or(|f| f >= total) {
            state.focus = if total > 0 { Some(0) } else { None };
        }
        let down = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
        });
        let up = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
        if (down || up) && total > 0 {
            let current = state.focus.unwrap_or(0);
            let next = if down {
                (current + 1) % total
            } else {
                (current + total - 1) % total
            };
            state.focus = Some(next);
            state.scroll_to_focus = true;
        }
    }
    let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let mut chosen: Option<Route> = None;
    let mut feedback_requested = false;
    if more_open {
        let enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        if enter {
            if state.focus == Some(feedback_index) {
                feedback_requested = true;
            } else if let Some(route) = state.focus.and_then(route_at) {
                chosen = Some(route);
            }
        }
    }

    let rail_rect: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::unique("sidebar-rail-rect")))
        .unwrap_or(egui::Rect::NOTHING);
    let screen = ctx.content_rect();
    let width = drawer_width(screen);
    let height = (rail_rect.bottom() - rail_rect.top()).max(0.0);
    let target_rect = egui::Rect::from_min_size(
        egui::pos2(drawer_left(), rail_rect.top()),
        vec2(width, height),
    );
    let slide = (1.0 - eased) * DRAWER_SLIDE;
    let anim_rect = target_rect.translate(vec2(-slide, 0.0));
    let mut panel_rect = target_rect;
    let focused_index = state.focus;
    let scroll_focus = state.scroll_to_focus;

    if width > 1.0 && height > 1.0 {
        let panel = egui::Area::new(egui::Id::unique("sidebar-more-panel"))
            .order(egui::Order::Foreground)
            .fixed_pos(anim_rect.min)
            .constrain(false)
            .interactable(more_open)
            .show(&ctx, |ui| {
                ui.set_opacity(eased);
                let (rect, _) = ui.allocate_exact_size(anim_rect.size(), egui::Sense::hover());
                let corner = CornerRadius::same(
                    theme.rail_radius.round().clamp(0.0, 255.0) as u8,
                );
                ui.painter().rect_filled(rect, corner, theme.surface.c());
                ui.painter().rect_stroke(
                    rect,
                    corner,
                    Stroke::new(1.0, theme.border.c()),
                    egui::StrokeKind::Inside,
                );
                let highlight_inset = theme.rail_radius + 2.0;
                if rect.width() > highlight_inset * 2.0 {
                    ui.painter().line_segment(
                        [
                            egui::pos2(rect.left() + highlight_inset, rect.top() + 1.0),
                            egui::pos2(rect.right() - highlight_inset, rect.top() + 1.0),
                        ],
                        Stroke::new(1.0, theme.top_highlight.c()),
                    );
                }

                let inner = rect.shrink2(vec2(DRAWER_PAD_X, DRAWER_PAD_Y));
                let mut content = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("sidebar-more-content")
                        .max_rect(inner)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                content.set_opacity(eased);
                {
                    let style = content.style_mut();
                    style.spacing.item_spacing = vec2(0.0, DRAWER_ROW_GAP);
                    style.spacing.scroll = ScrollStyle {
                        floating: true,
                        bar_width: DRAWER_SCROLLBAR_W,
                        floating_width: DRAWER_SCROLLBAR_THIN_W,
                        floating_allocated_width: 0.0,
                        handle_min_length: DRAWER_SCROLLBAR_MIN_H,
                        foreground_color: false,
                        dormant_background_opacity: 0.0,
                        active_background_opacity: 0.0,
                        interact_background_opacity: 0.18,
                        dormant_handle_opacity: 0.0,
                        active_handle_opacity: 0.45,
                        interact_handle_opacity: 0.85,
                        ..Default::default()
                    };
                    style.visuals.widgets.inactive.bg_fill = theme.border.c();
                    style.visuals.widgets.hovered.bg_fill = theme.text_dim.c();
                    style.visuals.widgets.active.bg_fill = theme.accent_deep.c();
                }

                let mut index = 0usize;
                egui::ScrollArea::vertical()
                    .id_salt("sidebar-more-scroll")
                    .max_height(inner.height())
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                    .show(&mut content, |ui| {
                        ui.set_width(ui.available_width());
                        for (group_index, (group, routes)) in MORE_GROUPS.iter().enumerate() {
                            let (header_rect, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), DRAWER_HEADER_H),
                                egui::Sense::hover(),
                            );
                            ui.painter().text(
                                egui::pos2(
                                    header_rect.left() + DRAWER_ROW_PAD_X,
                                    header_rect.center().y,
                                ),
                                Align2::LEFT_CENTER,
                                group.to_uppercase(),
                                fonts::heading(10.0),
                                theme.text_dim.c(),
                            );
                            for route in *routes {
                                let focused = focused_index == Some(index);
                                if more_item(
                                    ui,
                                    &theme,
                                    *route,
                                    app.route == *route,
                                    focused,
                                    scroll_focus && focused,
                                ) {
                                    chosen = Some(*route);
                                }
                                index += 1;
                            }
                            if group_index + 1 < MORE_GROUPS.len() {
                                ui.add_space((DRAWER_SECTION_GAP - DRAWER_ROW_GAP).max(0.0));
                            }
                        }
                        ui.add_space((DRAWER_SECTION_GAP - DRAWER_ROW_GAP).max(0.0));
                        let (header_rect, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), DRAWER_HEADER_H),
                            egui::Sense::hover(),
                        );
                        ui.painter().text(
                            egui::pos2(
                                header_rect.left() + DRAWER_ROW_PAD_X,
                                header_rect.center().y,
                            ),
                            Align2::LEFT_CENTER,
                            "SUPPORT",
                            fonts::heading(10.0),
                            theme.text_dim.c(),
                        );
                        let focused = focused_index == Some(feedback_index);
                        if more_row(
                            ui,
                            &theme,
                            "Send feedback",
                            false,
                            focused,
                            scroll_focus && focused,
                        ) {
                            feedback_requested = true;
                        }
                        ui.add_space(DRAWER_SCROLL_BOTTOM);
                    });
            });
        panel_rect = panel.response.rect;
    }

    if more_open {
        let pointer = ctx.input(|i| i.pointer.interact_pos());
        if ctx.input(|i| i.pointer.any_click())
            && pointer.is_some_and(|p| !panel_rect.contains(p) && !rail_rect.contains(p))
        {
            close = true;
        }
    }
    if let Some(route) = chosen {
        crate::perf::latency::start_from_frame_input(crate::perf::latency::Kind::SidebarClick);
        app.navigate(route, &ctx);
        crate::perf::latency::reflect(crate::perf::latency::Kind::SidebarClick);
        close = true;
    }
    if feedback_requested {
        app.open_feedback_dialog();
        close = true;
    }
    if close {
        more_open = false;
        ctx.request_repaint();
    }
    state.scroll_to_focus = false;
    ctx.data_mut(|d| {
        d.insert_temp(state_id, state);
        d.insert_temp(more_id, more_open);
    });
}

fn more_item(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    route: Route,
    selected: bool,
    focused: bool,
    scroll_into_view: bool,
) -> bool {
    more_row(
        ui,
        theme,
        route.title(),
        selected,
        focused,
        scroll_into_view,
    )
}

fn more_row(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    label: &str,
    selected: bool,
    focused: bool,
    scroll_into_view: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        vec2(ui.available_width(), DRAWER_ROW_H),
        egui::Sense::click(),
    );
    if scroll_into_view {
        ui.scroll_to_rect(rect, Some(egui::Align::Center));
    }
    let corner = CornerRadius::same(DRAWER_ROW_RADIUS.round().clamp(0.0, 255.0) as u8);
    if selected {
        ui.painter()
            .rect_filled(rect, corner, theme.accent.with_alpha(22));
        let marker = egui::Rect::from_min_size(
            egui::pos2(
                rect.left() + DRAWER_MARKER_INSET,
                rect.center().y - DRAWER_MARKER_H * 0.5,
            ),
            vec2(DRAWER_MARKER_W, DRAWER_MARKER_H),
        );
        ui.painter().rect_filled(
            marker,
            CornerRadius::same((DRAWER_MARKER_W * 0.5).round().clamp(0.0, 255.0) as u8),
            theme.accent.c(),
        );
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, corner, theme.surface_2.c());
    }
    ui.painter().text(
        egui::pos2(rect.left() + DRAWER_ROW_PAD_X, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        if selected {
            theme.accent.c()
        } else if resp.hovered() {
            theme.text.c()
        } else {
            theme.text_dim.c()
        },
    );
    if focused || resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            corner,
            Stroke::new(1.0, theme.accent_highlight.with_alpha(140)),
            egui::StrokeKind::Inside,
        );
    }
    resp.clicked()
}

fn rail_button(
    ui: &mut egui::Ui,
    app: &mut App,
    theme: &crate::theme::Theme,
    label: &str,
    icon: &str,
    active: bool,
    route: Option<Route>,
) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(vec2(RAIL_TILE, RAIL_TILE), egui::Sense::click());
    let radius = theme.tile_radius;
    let cr = CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8);
    // 120 ms hover/active transitions. `animate_bool_with_time` takes an
    // explicit duration, so it works while egui's global animation stays off.
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(egui::Id::unique(("rail-hover", label)), resp.hovered(), 0.12);
    let active_t = ui
        .ctx()
        .animate_bool_with_time(egui::Id::unique(("rail-active", label)), active, 0.12);

    if active_t > 0.004 {
        // Dark raised tile face; the chrome ring is the only ornament.
        ui.painter().rect_filled(
            rect,
            cr,
            theme.surface_2.with_alpha((active_t * 255.0).round() as u8),
        );
        crate::assets::icons::paint_chrome_ring(
            ui.ctx(),
            ui.painter(),
            theme,
            rect,
            radius,
            active_t,
        );
    }
    if hover_t > 0.004 {
        let alpha = (hover_t * 9.0 * (1.0 - active_t)).round() as u8;
        if alpha > 0 {
            ui.painter().rect_filled(rect, cr, theme.text.with_alpha(alpha));
        }
    }

    let lift = active_t.max(hover_t);
    let fg = theme.text_dim.mix(theme.text, lift).c();
    let icon_rect = egui::Rect::from_center_size(rect.center(), vec2(22.0, 22.0));
    crate::assets::icons::paint(ui, icon, icon_rect, fg);

    if let Some(route) = route {
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::unique(("nav-item-rect", route)), rect);
        });
    }

    let resp = resp.on_hover_ui(|ui| {
        ui.label(
            RichText::new(label)
                .font(FontId::proportional(12.0))
                .color(theme.text.c()),
        );
    });
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            cr,
            Stroke::new(1.5, theme.accent_highlight.with_alpha(170)),
            egui::StrokeKind::Inside,
        );
    }
    if resp.clicked()
        && let Some(route) = route
    {
        crate::perf::latency::start_from_frame_input(crate::perf::latency::Kind::SidebarClick);
        app.navigate(route, ui.ctx());
        crate::perf::latency::reflect(crate::perf::latency::Kind::SidebarClick);
    }
    resp
}

fn draw_topbar(app: &mut App, ui: &mut egui::Ui, drawer_progress: f32) {
    let theme = app.theme().clone();
    egui::Panel::top("topbar")
        .exact_size(58.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(egui::Color32::TRANSPARENT)
                .inner_margin(egui::Margin::symmetric(24, 10)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if drawer_progress > 0.0 {
                    let base_left = RAIL_SLOT_W + 24.0;
                    let extra = ((drawer_avoid_left(ui.ctx()) - base_left).max(0.0)
                        * drawer_progress)
                        .min((ui.available_width() - 140.0).max(0.0));
                    ui.add_space(extra);
                }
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
                });
            });
        });
}

fn draw_footer(app: &mut App, ui: &mut egui::Ui, drawer_progress: f32) {
    let theme = app.theme().clone();
    let snap = app.monitor.snapshot();
    egui::Panel::bottom("footer")
        .exact_size(FOOTER_H)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme.bg.c())
                .inner_margin(egui::Margin::symmetric(20, 4)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if drawer_progress > 0.0 {
                    let base_left = RAIL_SLOT_W + 20.0;
                    let extra = ((drawer_avoid_left(ui.ctx()) - base_left).max(0.0)
                        * drawer_progress)
                        .min((ui.available_width() - 120.0).max(0.0));
                    ui.add_space(extra);
                }
                let dim = theme.text_dim.c();
                let small = fonts::mono(10.5);

                // Live host metrics change every frame and reveal the capture
                // machine; screenshots leave them out.
                #[cfg(feature = "capture-tool")]
                let capture_active = crate::capture::is_active();
                #[cfg(not(feature = "capture-tool"))]
                let capture_active = false;
                if !capture_active {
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
                }

                let (engine_text, engine_colour) = match &app.engine_status {
                    crate::app::EngineStatus::Found { label, .. } => {
                        (label.clone(), theme.text_dim.c())
                    }
                    crate::app::EngineStatus::NotFound(_) => {
                        ("engine missing".to_string(), theme.bad.c())
                    }
                };
                ui.label(
                    RichText::new(engine_text)
                        .font(small.clone())
                        .color(engine_colour),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mode = if app.perf.low_end_mode {
                        "Low-end ON"
                    } else {
                        "Normal mode"
                    };
                    let colour = dim;
                    ui.label(RichText::new(mode).font(small.clone()).color(colour));
                    ui.label(RichText::new("·").font(small.clone()).color(dim));
                    ui.label(
                        RichText::new(format!(
                            "{} MB hash · {} thread(s)",
                            app.perf.hash_mb, app.perf.threads
                        ))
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
                .stroke(Stroke::new(1.0, theme.border.c()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            widgets::section_label(ui, &theme, "Switch profile");
            let profiles = app.profiles.clone();
            for p in &profiles {
                let selected = p.id == app.active_profile;
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 38.0), egui::Sense::click());
                if selected {
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::same(8),
                        theme.accent.with_alpha(22),
                    );
                } else if resp.hovered() {
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::same(8),
                        theme.text.with_alpha(10),
                    );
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
                if widgets::button(ui, &theme, "Create", ButtonKind::Secondary).clicked() {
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
                ui.add(egui::TextEdit::singleline(&mut app.rename_buffer).desired_width(180.0));
                let unchanged = app.rename_buffer.trim() == active.name;
                if widgets::button(ui, &theme, "Rename", ButtonKind::Secondary).clicked()
                    && !unchanged
                {
                    let new_name = app.rename_buffer.trim().to_string();
                    if let Err(e) = app.rename_profile(active.id, new_name, ui.ctx()) {
                        app.toast(format!("Rename failed: {e}"), true);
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
                        && let Err(e) = app.delete_profile(active.id, ui.ctx())
                    {
                        app.toast(format!("Delete failed: {e}"), true);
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

fn route_content(app: &mut App, ui: &mut egui::Ui) {
    match app.route {
        Route::Home => crate::ui::screens::home::draw(app, ui),
        Route::Settings => crate::ui::screens::settings::draw(app, ui),
        Route::ThemeEditor => crate::ui::screens::settings::draw(app, ui),
        Route::LearnHome => crate::ui::screens::learn::draw(app, ui),
        Route::LessonPlayer => crate::ui::screens::lesson::draw(app, ui),
        Route::CourseCreator => crate::ui::screens::creator::draw(app, ui),
        Route::BotLadder => crate::ui::screens::ladder::draw(app, ui),
        Route::BotBuilder => crate::ui::screens::bot_builder::draw(app, ui),
        Route::Calibration => crate::ui::screens::calibration::draw(app, ui),
        Route::LiveGame => crate::ui::screens::live_game::draw(app, ui, false),
        Route::LiveGameWood => crate::ui::screens::live_game::draw(app, ui, true),
        Route::GameReview => crate::ui::screens::game_review::draw(app, ui, false),
        Route::ReviewQueue => crate::ui::screens::queue::draw(app, ui),
        Route::Accounts => crate::ui::screens::accounts::draw(app, ui),
        Route::GameCatalog => crate::ui::screens::catalog::draw(app, ui),
        Route::Insights => crate::ui::screens::insights::draw(app, ui),
        Route::Training => crate::ui::screens::training::draw(app, ui),
        Route::Puzzles => crate::ui::screens::puzzles::draw(app, ui),
        Route::PathwayMap => crate::ui::screens::pathway::draw(app, ui),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learn_rail_tab_owns_openings_and_bots_tab_targets_ladder() {
        let learn = RAIL
            .iter()
            .find(|entry| entry.route == Route::LearnHome)
            .expect("Learn rail entry");
        assert!(learn.group.contains(&Route::LearnHome));
        assert!(learn.group.contains(&Route::Training));

        let bots = RAIL
            .iter()
            .find(|entry| entry.route == Route::BotLadder)
            .expect("Bots rail entry");
        assert_eq!(bots.label, "Bots");
        assert!(bots.group.contains(&Route::BotLadder));

        assert!(RAIL.iter().all(|entry| entry.route != Route::Training));
        assert!(!PLAY_GROUP.contains(&Route::BotLadder));
        assert!(
            MORE_GROUPS
                .iter()
                .flat_map(|(_, routes)| routes.iter())
                .all(|route| *route != Route::BotLadder)
        );
    }
}
