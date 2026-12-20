//! Appearance & sounds drawer, opened from the cogwheel under the live
//! game's side panel.
//!
//! Boards and piece sets come from the bundled Lichess (lila) artwork. Rows
//! preview through the shared board component: board tiles use
//! [`board::thumbnail`] and piece tiles use [`board::piece_preview`], with each
//! row's own cached [`PieceArt`]. Picking a row updates the profile's single
//! source of truth immediately and persists it per profile.

use std::sync::{Arc, Mutex};

use egui::{Align2, CornerRadius, RichText, Stroke};

use crate::app::App;
use crate::assets::fonts;
use crate::assets::lichess;
use crate::assets::pieces::{PieceArt, PieceSources};
use crate::theme::{
    APPEARANCE_DEFAULT_BOARD, APPEARANCE_DEFAULT_PIECE, APPEARANCE_ROW_H, APPEARANCE_TILE, Theme,
};
use crate::ui::board;
use crate::ui::widgets::{self, ButtonKind};

const ROW_GAP: f32 = 6.0;
const TABS: [&str; 4] = ["Boards", "Pieces", "Sound", "Credits"];

fn id(s: &'static str) -> egui::Id {
    egui::Id::unique(s)
}

/// Whether the drawer is currently open.
pub fn is_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(id("live-appearance-open")).unwrap_or(false))
}

/// Flip the drawer open/closed. On opening, the click that opened it must not
/// be treated as a click outside on the same frame.
pub fn toggle(ctx: &egui::Context) {
    let open = !is_open(ctx);
    ctx.data_mut(|d| d.insert_temp(id("live-appearance-open"), open));
}

pub fn close(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(id("live-appearance-open"), false));
}

/// Two large preview tiles for the interface theme, shared by the Appearance
/// drawer and Settings. Picking one applies and persists it at once.
pub fn theme_tiles(app: &mut App, ui: &mut egui::Ui) {
    use crate::theme::{
        THEME_TILE_GAP, THEME_TILE_H, THEME_TILE_MIN_W, THEME_TILE_PAD, ThemeKind,
    };
    let active = app.theme().kind;
    let label_theme = app.theme().clone();
    widgets::section_label(ui, &label_theme, "Theme");
    ui.add_space(8.0);
    let tile_w = ((ui.available_width() - THEME_TILE_GAP) / 2.0).max(THEME_TILE_MIN_W);
    let mut pick = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = THEME_TILE_GAP;
        for kind in ThemeKind::ALL {
            let theme = kind.theme();
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(tile_w, THEME_TILE_H),
                egui::Sense::click(),
            );
            let selected = kind == active;
            let hovered = response.hovered();
            let painter = ui.painter().with_clip_rect(rect);
            // Static diagonal gradient preview of the theme's background.
            theme.paint_background(ui.ctx(), &painter, rect);

            let block_h = 11.0 + 8.0 + 22.0;
            let top = rect.top() + (rect.height() - block_h).max(0.0) / 2.0;
            let title_y = top + 7.0;
            let left = rect.left() + THEME_TILE_PAD;
            let right = rect.right() - THEME_TILE_PAD;
            painter.text(
                egui::pos2(left, title_y),
                Align2::LEFT_CENTER,
                kind.label(),
                fonts::heading(12.5),
                theme.text.c(),
            );
            if selected {
                painter.circle_filled(egui::pos2(right - 5.0, title_y), 4.0, theme.accent.c());
            }

            // Mini preview of raised surface, green primary button and text.
            let sw_y = top + 19.0;
            let gap = 6.0;
            let usable = (right - left - gap * 2.0).max(12.0);
            let card_w = usable * 0.34;
            let btn_w = usable * 0.30;
            let line_w = (usable - card_w - btn_w).max(8.0);
            let card = egui::Rect::from_min_size(
                egui::pos2(left, sw_y),
                egui::vec2(card_w, 22.0),
            );
            painter.rect_filled(card, CornerRadius::same(4), theme.surface_2.c());
            painter.rect_stroke(
                card,
                CornerRadius::same(4),
                Stroke::new(1.0, theme.border.c()),
                egui::StrokeKind::Inside,
            );
            let btn = egui::Rect::from_min_size(
                egui::pos2(card.right() + gap, sw_y + 2.0),
                egui::vec2(btn_w, 18.0),
            );
            painter.rect_filled(btn, CornerRadius::same(5), theme.accent.c());
            let text_x = btn.right() + gap;
            painter.line_segment(
                [egui::pos2(text_x, sw_y + 7.0), egui::pos2(text_x + line_w, sw_y + 7.0)],
                Stroke::new(3.0, theme.text.c()),
            );
            painter.line_segment(
                [
                    egui::pos2(text_x, sw_y + 15.0),
                    egui::pos2(text_x + line_w * 0.7, sw_y + 15.0),
                ],
                Stroke::new(3.0, theme.text_dim.c()),
            );

            let outline = if selected {
                Stroke::new(2.0, theme.accent.c())
            } else if hovered {
                Stroke::new(1.0, theme.secondary_border_hover.c())
            } else {
                Stroke::new(1.0, theme.border.c())
            };
            painter.rect_stroke(
                rect,
                CornerRadius::same(theme.radius.round() as u8),
                outline,
                egui::StrokeKind::Inside,
            );
            if response.clicked() {
                pick = Some(kind);
            }
        }
    });
    if let Some(kind) = pick {
        let ctx = ui.ctx().clone();
        app.set_theme_kind(kind, &ctx);
    }
}

/// Draw the drawer sheet. Called once per frame from the live screen, even
/// while closed, so the shared drawer can play its close slide.
pub fn draw(app: &mut App, ctx: &egui::Context, theme: &Theme) {
    let open = is_open(ctx);
    let close_requested = crate::ui::drawer::show(
        ctx,
        theme,
        "live-appearance",
        "Appearance",
        open,
        |content, theme| {
            theme_tiles(app, content);
            content.add_space(16.0);

            let mut tab = ctx
                .data(|d| d.get_temp::<usize>(id("live-appearance-tab")))
                .unwrap_or(0);
            widgets::segmented(
                content,
                theme,
                id("live-appearance-tabs"),
                &TABS,
                &mut tab,
            );
            content.add_space(12.0);

            let arena = content.max_rect();
            let list = egui::Rect::from_min_max(
                egui::pos2(arena.left(), content.cursor().top()),
                egui::pos2(arena.right(), arena.bottom()),
            );
            let mut body = content.new_child(
                egui::UiBuilder::new()
                    .id_salt("live-appearance-body")
                    .max_rect(list)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            body.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            match tab {
                0 => boards(app, ctx, &mut body, theme),
                1 => pieces(app, ctx, &mut body, theme),
                2 => sound(app, &mut body, theme),
                _ => credits(&mut body, theme),
            }
            ctx.data_mut(|d| d.insert_temp(id("live-appearance-tab"), tab));
        },
    );
    if close_requested {
        close(ctx);
    }
}

fn scroll_style(ui: &mut egui::Ui) {
    let style = ui.style_mut();
    style.spacing.item_spacing = egui::vec2(0.0, ROW_GAP);
    style.spacing.scroll = egui::style::ScrollStyle {
        floating: true,
        bar_width: 6.0,
        floating_width: 4.0,
        floating_allocated_width: 0.0,
        handle_min_length: 28.0,
        foreground_color: false,
        dormant_background_opacity: 0.0,
        active_background_opacity: 0.0,
        interact_background_opacity: 0.18,
        dormant_handle_opacity: 0.0,
        active_handle_opacity: 0.45,
        interact_handle_opacity: 0.85,
        ..Default::default()
    };
}

fn boards(app: &mut App, ctx: &egui::Context, ui: &mut egui::Ui, theme: &Theme) {
    scroll_style(ui);
    let total = 1 + lichess::BOARDS.len();
    let stride = APPEARANCE_ROW_H + ROW_GAP;
    let mut pick: Option<String> = None;
    egui::ScrollArea::vertical()
        .id_salt("appearance-boards-scroll")
        .auto_shrink([false, false])
        .show_rows(ui, stride, total, |ui, range| {
            for index in range {
                let selected_id = app.board_id.as_str();
                let clicked = if index == 0 {
                    let preview = app.board_theme_for(APPEARANCE_DEFAULT_BOARD);
                    row(
                        app,
                        ui,
                        theme,
                        Tile::Board(preview),
                        "Monochrome",
                        "Theme squares",
                        "",
                        &format!(
                            "Monochrome · light {} · dark {}",
                            theme.board_light.to_hex(),
                            theme.board_dark.to_hex()
                        ),
                        selected_id == APPEARANCE_DEFAULT_BOARD,
                    )
                } else {
                    let board = &lichess::BOARDS[index - 1];
                    let preview = app.board_theme_for(board.id);
                    let flags = flags_for(board.nc, board.sa);
                    row(
                        app,
                        ui,
                        theme,
                        Tile::Board(preview),
                        &pretty(board.name),
                        board.author,
                        &flags,
                        &format!(
                            "{} · {} · {}",
                            pretty(board.name),
                            board.author,
                            board.license
                        ),
                        selected_id == board.id,
                    )
                };
                if clicked {
                    pick = Some(if index == 0 {
                        APPEARANCE_DEFAULT_BOARD.to_string()
                    } else {
                        lichess::BOARDS[index - 1].id.to_string()
                    });
                }
                ui.add_space(ROW_GAP);
            }
        });
    if let Some(chosen) = pick {
        app.set_appearance_board(&chosen);
        ctx.request_repaint();
    }
}

fn pieces(app: &mut App, ctx: &egui::Context, ui: &mut egui::Ui, theme: &Theme) {
    scroll_style(ui);
    let total = 1 + lichess::PIECES.len();
    let stride = APPEARANCE_ROW_H + ROW_GAP;
    let mut pick: Option<String> = None;
    egui::ScrollArea::vertical()
        .id_salt("appearance-pieces-scroll")
        .auto_shrink([false, false])
        .show_rows(ui, stride, total, |ui, range| {
            for index in range {
                let selected_id = app.piece_id.as_str();
                let (set_id, source_rev, title, subtitle, flags, tooltip) = if index == 0 {
                    (
                        APPEARANCE_DEFAULT_PIECE,
                        app.pieces_revision,
                        "Cburnett".to_string(),
                        if app.pieces_use_imported && app.pieces_custom.is_some() {
                            "Imported set in this profile".to_string()
                        } else {
                            "Bundled artwork".to_string()
                        },
                        String::new(),
                        "Cburnett · bundled with Chesstle · GPL-3+".to_string(),
                    )
                } else {
                    let set = &lichess::PIECES[index - 1];
                    (
                        set.id,
                        0,
                        pretty(set.name),
                        set.author.to_string(),
                        flags_for(set.nc, set.sa),
                        format!("{} · {} · {}", pretty(set.name), set.author, set.license),
                    )
                };
                let tile = Tile::Piece { set_id, source_rev };
                let clicked = row(
                    app,
                    ui,
                    theme,
                    tile,
                    &title,
                    &subtitle,
                    &flags,
                    &tooltip,
                    selected_id == set_id,
                );
                if clicked {
                    pick = Some(set_id.to_string());
                }
                ui.add_space(ROW_GAP);
            }
        });
    if let Some(chosen) = pick {
        app.set_appearance_piece(&chosen);
        ctx.request_repaint();
    }
}

fn sound(app: &mut App, ui: &mut egui::Ui, theme: &Theme) {
    scroll_style(ui);
    egui::ScrollArea::vertical()
        .id_salt("appearance-sound-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            widgets::section_label(ui, theme, "Sounds");
            ui.add_space(6.0);
            crate::ui::sound_controls::draw(app, ui, theme);
            ui.add_space(10.0);
            ui.label(
                RichText::new(
                    "Sounds are short, soft low-pitched clicks generated by the app. Volume and category choices are saved for this profile.",
                )
                .font(egui::FontId::proportional(11.0))
                .color(theme.text_dim.c()),
            );
            ui.add_space(14.0);
            ui.scope(|ui| {
                ui.set_width(ui.available_width());
                widgets::divider(ui, theme);
            });
            ui.add_space(10.0);
            widgets::section_label(ui, theme, "Live board");
            ui.add_space(4.0);
            if let Some(state) = app.live.as_mut() {
                widgets::toggle(ui, theme, &mut state.blindfold, "Blindfold pieces");
            }
            ui.add_space(4.0);
            let mut flip = false;
            let mut reset = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if widgets::button(ui, theme, "Flip board", ButtonKind::Secondary).clicked() {
                    flip = true;
                }
                if widgets::button(ui, theme, "Reset game", ButtonKind::Ghost).clicked() {
                    reset = true;
                }
            });
            if flip && let Some(state) = app.live.as_mut() {
                state.flip = !state.flip;
            }
            if reset {
                crate::ui::screens::live_game::reset_game(app);
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new("Flip is also on the F key. Hints and evaluation never appear in bot games.")
                    .font(egui::FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
        });
}

fn credits(ui: &mut egui::Ui, theme: &Theme) {
    scroll_style(ui);
    egui::ScrollArea::vertical()
        .id_salt("appearance-credits-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(
                RichText::new("Credits & licenses")
                    .font(fonts::heading(13.5))
                    .color(theme.text.c()),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Board and piece artwork comes from the public Lichess (lila) repositories and is bundled offline with its original license texts. Board and piece names are trademarks of their authors. Cburnett piece artwork is bundled under GPL-3+.",
                )
                .font(egui::FontId::proportional(11.5))
                .color(theme.text_dim.c()),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Every bundled component, dependency licence and full GPLv3 text is listed in Settings > Credits.",
                )
                .font(egui::FontId::proportional(11.0))
                .color(theme.text_dim.c()),
            );
            ui.add_space(10.0);
            widgets::section_label(ui, theme, "Piece sets");
            for set in lichess::PIECES {
                credit_line(
                    ui,
                    theme,
                    &pretty(set.name),
                    set.author,
                    set.license,
                    set.nc,
                    set.sa,
                );
            }
            ui.add_space(10.0);
            widgets::section_label(ui, theme, "Boards");
            for board in lichess::BOARDS {
                credit_line(
                    ui,
                    theme,
                    &pretty(board.name),
                    board.author,
                    board.license,
                    board.nc,
                    board.sa,
                );
            }
            ui.add_space(10.0);
            egui::CollapsingHeader::new(
                RichText::new("Full license texts (COPYING)")
                    .font(fonts::heading(11.0))
                    .color(theme.text.c()),
            )
            .id_salt("appearance-copying")
            .default_open(false)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(lichess::COPYING)
                        .font(fonts::mono(10.0))
                        .color(theme.text_dim.c()),
                );
            });
        });
}

fn credit_line(
    ui: &mut egui::Ui,
    theme: &Theme,
    name: &str,
    author: &str,
    license: &str,
    nc: bool,
    sa: bool,
) {
    let flags = flags_for(nc, sa);
    let suffix = if flags.is_empty() {
        String::new()
    } else {
        format!(" [{flags}]")
    };
    ui.label(
        RichText::new(format!("{name} — {author} · {license}{suffix}"))
            .font(egui::FontId::proportional(11.0))
            .color(theme.text.c()),
    );
    ui.add_space(3.0);
}

fn flags_for(nc: bool, sa: bool) -> String {
    match (nc, sa) {
        (true, true) => "NC · SA".into(),
        (true, false) => "NC".into(),
        (false, true) => "SA".into(),
        (false, false) => String::new(),
    }
}

enum Tile {
    Board(Theme),
    Piece {
        set_id: &'static str,
        source_rev: u64,
    },
}

type PreviewArt = Arc<Mutex<PieceArt>>;

/// Cache one preview [`PieceArt`] per candidate set. The closure only runs
/// on the first frame a row is visible, so the preview uses the same
/// resolution path as the live board without rebuilding sources every frame.
fn preview_art(
    ctx: &egui::Context,
    key: &str,
    make_sources: impl FnOnce() -> Option<PieceSources>,
) -> PreviewArt {
    let tex_id = egui::Id::unique(format!("appearance-preview-art-v2-{key}"));
    if let Some(art) = ctx.data(|d| d.get_temp::<PreviewArt>(tex_id)) {
        return art;
    }
    let mut pieces = PieceArt::new();
    pieces.set_sources(make_sources());
    let art = Arc::new(Mutex::new(pieces));
    ctx.data_mut(|d| d.insert_temp(tex_id, art.clone()));
    art
}

/// One 60 px row: 44 px preview tile, name, secondary line and optional
/// license flags. Selected rows get a polished silver ring around the tile.
#[allow(clippy::too_many_arguments)]
fn row(
    app: &App,
    ui: &mut egui::Ui,
    theme: &Theme,
    tile: Tile,
    title: &str,
    subtitle: &str,
    flags: &str,
    tooltip: &str,
    selected: bool,
) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, APPEARANCE_ROW_H),
        egui::Sense::click(),
    );
    let hovered = response.hovered();
    if hovered || selected {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(10),
            if hovered {
                theme.surface_3.c()
            } else {
                theme.surface_2.c()
            },
        );
    }
    let side = APPEARANCE_TILE;
    let tile_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 8.0, rect.center().y - side * 0.5),
        egui::vec2(side, side),
    );
    let tile_radius = CornerRadius::same(8);
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));

    // Every preview sits on its own quiet tile and is painted through the
    // shared board renderer, so it matches the live board exactly.
    painter.rect_filled(tile_rect, tile_radius, theme.surface_3.c());
    let inset = tile_rect.shrink(2.0);
    match tile {
        Tile::Board(preview_theme) => {
            let art = preview_art(ui.ctx(), "board", || None);
            if let Ok(mut pieces) = art.lock() {
                board::thumbnail(
                    &painter,
                    &preview_theme,
                    &mut pieces,
                    ui.ctx(),
                    &shakmaty::Board::new(),
                    inset,
                    false,
                );
            }
        }
        Tile::Piece { set_id, source_rev } => {
            let key = format!("piece-{set_id}-{source_rev}");
            let art = preview_art(ui.ctx(), &key, || app.piece_sources_for(set_id));
            if let Ok(mut pieces) = art.lock() {
                board::piece_preview(&painter, &mut pieces, ui.ctx(), inset);
            }
        }
    }
    if selected {
        painter.rect_stroke(
            tile_rect.expand(2.0),
            CornerRadius::same(10),
            Stroke::new(2.0, theme.ring_bright.c()),
            egui::StrokeKind::Outside,
        );
        painter.rect_stroke(
            tile_rect,
            tile_radius,
            Stroke::new(1.0, theme.ring_dim.c()),
            egui::StrokeKind::Inside,
        );
    }

    let text_left = tile_rect.right() + 12.0;
    let text_right = rect.right() - 10.0;
    let text_clip = egui::Rect::from_min_max(
        egui::pos2(text_left, rect.top()),
        egui::pos2(text_right.max(text_left), rect.bottom()),
    );
    let name_colour = theme.text.c();
    let sub_colour = theme.text_dim.c();
    painter.text(
        egui::pos2(text_left, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        title,
        fonts::heading(13.0),
        name_colour,
    );
    let sub_galley = painter.layout_no_wrap(
        subtitle.to_string(),
        egui::FontId::proportional(10.5),
        sub_colour,
    );
    let sub_pos = egui::pos2(text_left, rect.center().y + 9.0);
    painter.with_clip_rect(text_clip.intersect(ui.clip_rect())).galley(
        sub_pos,
        sub_galley,
        sub_colour,
    );
    if !flags.is_empty() {
        painter.text(
            egui::pos2(rect.right() - 10.0, rect.center().y - 9.0),
            Align2::RIGHT_CENTER,
            flags,
            fonts::mono(9.5),
            theme.text_dim.c(),
        );
    }

    let response = response.on_hover_text(tooltip);
    response.clicked()
}

fn pretty(name: &str) -> String {
    lichess::pretty_name(name)
}
