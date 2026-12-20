//! Appearance & sounds drawer, opened from the cogwheel under the live
//! game's side panel.
//!
//! Boards and piece sets come from the bundled Lichess (lila) artwork. The
//! lists are lazy: a preview is decoded/rasterised only when its row is about
//! to be drawn, then cached as a texture for the rest of the session. Picking
//! a row applies it to the live board immediately and persists it per profile.

use egui::{Align2, Color32, ColorImage, CornerRadius, RichText, Stroke, TextureHandle};

use crate::app::App;
use crate::assets::fonts;
use crate::assets::lichess;
use crate::theme::{
    APPEARANCE_DEFAULT_BOARD, APPEARANCE_DEFAULT_PIECE, APPEARANCE_DRAWER_W, APPEARANCE_ROW_H,
    APPEARANCE_TILE, LIVE_GAP, LIVE_MARGIN_Y, Theme,
};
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
    ctx.data_mut(|d| {
        d.insert_temp(id("live-appearance-open"), open);
        if open {
            d.insert_temp(id("live-appearance-just-opened"), true);
        }
    });
}

pub fn close(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(id("live-appearance-open"), false));
}

/// Draw the drawer when open. Must be called once per frame from the live
/// screen (only that screen owns the cogwheel).
pub fn draw(app: &mut App, ctx: &egui::Context, theme: &Theme) {
    if !is_open(ctx) {
        return;
    }
    let just_opened = ctx
        .data(|d| d.get_temp::<bool>(id("live-appearance-just-opened")))
        .unwrap_or(false);
    ctx.data_mut(|d| d.insert_temp(id("live-appearance-just-opened"), false));

    let screen = ctx.content_rect();
    // Cover the live side panel completely rather than letting its edge peek
    // out beside the drawer; never grow past the room the window offers.
    let (_, panel_w, _) = crate::theme::live_layout(screen.width(), screen.height());
    let width = APPEARANCE_DRAWER_W
        .max(panel_w)
        .min((screen.width() - 2.0 * LIVE_GAP).max(240.0));
    let top = screen.top() + LIVE_MARGIN_Y;
    let bottom = screen.bottom() - LIVE_MARGIN_Y;
    let right = screen.right() - LIVE_GAP;
    let rect = egui::Rect::from_min_max(
        egui::pos2(right - width, top),
        egui::pos2(right, bottom),
    );

    let esc = ctx.input_mut(|i| {
        i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
    });
    let clicked_outside = ctx.input(|i| {
        i.pointer.any_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| !rect.contains(p))
    });
    if esc || (!just_opened && clicked_outside) {
        close(ctx);
        return;
    }

    let mut tab = ctx
        .data(|d| d.get_temp::<usize>(id("live-appearance-tab")))
        .unwrap_or(0);

    let area = egui::Area::new(id("live-appearance-drawer"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            let (outer, _) = ui.allocate_exact_size(rect.size(), egui::Sense::hover());
            let radius = CornerRadius::same(theme.radius.min(20.0) as u8);
            ui.painter().rect_filled(outer, radius, theme.surface.c());
            ui.painter().rect_stroke(
                outer,
                radius,
                Stroke::new(1.0, theme.border.c()),
                egui::StrokeKind::Inside,
            );
            let pad = 18.0;
            let inner = outer.shrink(pad);
            let mut content = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("live-appearance-content")
                    .max_rect(inner)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            content.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

            content.horizontal(|ui| {
                ui.label(
                    RichText::new("Appearance")
                        .font(fonts::heading(16.0))
                        .color(theme.text.c()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, theme, "Close", ButtonKind::Ghost).clicked() {
                        close(ctx);
                    }
                });
            });
            content.add_space(10.0);
            widgets::segmented(
                &mut content,
                theme,
                id("live-appearance-tabs"),
                &TABS,
                &mut tab,
            );
            content.add_space(12.0);

            let list = egui::Rect::from_min_max(
                egui::pos2(inner.left(), content.cursor().top()),
                egui::pos2(inner.right(), inner.bottom()),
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
        });
    let _ = area;
    ctx.data_mut(|d| d.insert_temp(id("live-appearance-tab"), tab));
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
                    let light = theme.board_light.c();
                    let dark = theme.board_dark.c();
                    row(
                        ui,
                        theme,
                        Tile::Swatch(light, dark),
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
                    let (swatch_l, swatch_d) = lichess::board_colors(board.id)
                        .map(|(l, d)| (l.c(), d.c()))
                        .unwrap_or((theme.board_light.c(), theme.board_dark.c()));
                    let tile = match board.thumbnail {
                        Some(bytes) => match cached_texture(ctx, "board", board.id, || {
                            decode_image(bytes)
                        }) {
                            Some(tex) => Tile::Image(tex),
                            None => Tile::Swatch(swatch_l, swatch_d),
                        },
                        None => Tile::Swatch(swatch_l, swatch_d),
                    };
                    let flags = flags_for(board.nc, board.sa);
                    row(
                        ui,
                        theme,
                        tile,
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
                let (set_id, title, subtitle, flags, tooltip) = if index == 0 {
                    (
                        APPEARANCE_DEFAULT_PIECE,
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
                        pretty(set.name),
                        set.author.to_string(),
                        flags_for(set.nc, set.sa),
                        format!("{} · {} · {}", pretty(set.name), set.author, set.license),
                    )
                };
                let tile = match cached_texture(ctx, "piece", set_id, || {
                    piece_preview_image(set_id)
                }) {
                    Some(tex) => Tile::Image(tex),
                    None => Tile::Initial(title.chars().next().unwrap_or('?')),
                };
                let clicked = row(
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
    Swatch(Color32, Color32),
    Image(TextureHandle),
    Initial(char),
}

/// One 60 px row: 44 px preview tile, name, secondary line and optional
/// license flags. Selected rows get a polished silver ring around the tile.
#[allow(clippy::too_many_arguments)]
fn row(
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

    // A plain swatch or alpha-backed image sits on its own quiet tile.
    painter.rect_filled(tile_rect, tile_radius, theme.surface_3.c());
    let inset = tile_rect.shrink(2.0);
    match &tile {
        Tile::Swatch(light, dark) => {
            let half = inset.width() * 0.5;
            for (i, colour) in [*light, *dark, *dark, *light].iter().enumerate() {
                let x = inset.left() + half * (i % 2) as f32;
                let y = inset.top() + half * (i / 2) as f32;
                painter.rect_filled(
                    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(half, half)),
                    CornerRadius::ZERO,
                    *colour,
                );
            }
        }
        Tile::Image(tex) => {
            painter.image(
                tex.id(),
                inset,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        Tile::Initial(ch) => {
            painter.text(
                inset.center(),
                Align2::CENTER_CENTER,
                ch.to_string(),
                fonts::heading(17.0),
                theme.text_dim.c(),
            );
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

fn cached_texture(
    ctx: &egui::Context,
    kind: &str,
    key: &str,
    make: impl FnOnce() -> Option<ColorImage>,
) -> Option<TextureHandle> {
    let tex_id = egui::Id::unique(format!("appearance-preview-v1-{kind}-{key}"));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(tex_id)) {
        return Some(tex);
    }
    let image = make()?;
    let tex = ctx.load_texture(
        format!("appearance-{kind}-{key}"),
        image,
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(tex_id, tex.clone()));
    Some(tex)
}

fn decode_image(bytes: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        img.as_raw(),
    ))
}

/// A small two-piece swatch (white knight beside black knight) for one set.
fn piece_preview_image(set_id: &str) -> Option<ColorImage> {
    let side = APPEARANCE_TILE as usize;
    let mut canvas = vec![Color32::TRANSPARENT; side * side];
    let piece_size = 28u32;
    let sources = [
        lichess::piece_preview_src(set_id, 'w', 'n'),
        lichess::piece_preview_src(set_id, 'b', 'n'),
    ];
    let offsets = [2usize, side - piece_size as usize + 2];
    let tops = [side - piece_size as usize - 2; 2];
    let mut any = false;
    for (svg, x0, y0) in sources
        .iter()
        .zip(offsets)
        .zip(tops)
        .map(|((s, x), y)| (*s, x, y))
    {
        let Some(svg) = svg else {
            continue;
        };
        let Some(img) = crate::assets::pieces::render_piece(svg, piece_size) else {
            continue;
        };
        any = true;
        let [w, h] = img.resolution();
        for y in 0..h.min(side.saturating_sub(y0)) {
            for x in 0..w.min(side.saturating_sub(x0)) {
                let src = img.pixels()[y * w + x];
                if src.a() == 0 {
                    continue;
                }
                let dst = &mut canvas[(y0 + y) * side + x0 + x];
                *dst = blend_over(*dst, src);
            }
        }
    }
    any.then(|| ColorImage::from_rgba_premultiplied([side, side], &rgba_premultiplied(&canvas)))
}

fn blend_over(dst: Color32, src: Color32) -> Color32 {
    // Both are premultiplied RGBA; standard source-over.
    let sa = src.a() as u32;
    let inv = 255 - sa;
    let ch = |s: u8, d: u8| ((s as u32 * 255 + d as u32 * inv) / 255).min(255) as u8;
    Color32::from_rgba_premultiplied(
        ch(src.r(), dst.r()),
        ch(src.g(), dst.g()),
        ch(src.b(), dst.b()),
        (sa + dst.a() as u32 * inv / 255).min(255) as u8,
    )
}

fn rgba_premultiplied(pixels: &[Color32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() * 4);
    for p in pixels {
        out.extend_from_slice(&[p.r(), p.g(), p.b(), p.a()]);
    }
    out
}

fn pretty(name: &str) -> String {
    name.split('-')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
