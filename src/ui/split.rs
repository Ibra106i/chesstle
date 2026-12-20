//! Shared full-bleed split layout for Learn and Puzzles.
//!
//! Both screens use the same structure as the live game:
//! `[rail] | [large board] | [one side panel]`. The board takes the exact
//! side returned by [`crate::theme::live_layout`], so it is the same size and
//! uses the same [`crate::ui::board::show`] component as the live game at any
//! window size. The side panel is right-aligned with the same width and
//! margins as the live side panel.
//!
//! The board is centred vertically in the content area, which is the same
//! centre the live board occupies between its player strips, so switching
//! between the live game and either split screen never resizes or shifts the
//! board.

use egui::{Align2, CornerRadius, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::assets::{fonts, icons};
use crate::theme::{
    LIVE_GAP, LIVE_MARGIN_Y, LIVE_PANEL_PAD, SPLIT_AVATAR, SPLIT_AVATAR_GAP, SPLIT_BUBBLE_PAD_X,
    SPLIT_BUBBLE_PAD_Y, SPLIT_BUBBLE_RADIUS, SPLIT_HEADER_GAP, SPLIT_HEADER_ICON,
    SPLIT_TITLE_SIZE, Theme, live_layout,
};

/// Resolved geometry for one split screen frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitGeometry {
    /// Board side in pixels, identical to the live game board at this window.
    pub board_side: f32,
    /// Side panel width, from the shared live layout.
    pub panel_w: f32,
    /// Whether the shared layout collapsed the panel to icons.
    pub collapsed: bool,
    /// Where the board square sits on screen.
    pub board_rect: Rect,
    /// Where the side panel sits on screen.
    pub panel_rect: Rect,
    /// The full content area reserved for the split route.
    pub area: Rect,
}

/// Compute the split geometry for the current window and content area.
pub fn geometry(window: Rect, area: Rect) -> SplitGeometry {
    let (board_side, panel_w, collapsed) = live_layout(window.width(), window.height());
    let panel_right = window.right() - LIVE_GAP;
    let panel_left = panel_right - panel_w;
    let panel_rect = Rect::from_min_max(
        pos2(panel_left, area.top() + LIVE_MARGIN_Y),
        pos2(panel_right, area.bottom() - LIVE_MARGIN_Y),
    );
    let region_left = area.left() + LIVE_GAP;
    let region_right = (panel_left - LIVE_GAP).max(region_left);
    let board_left = region_left + ((region_right - region_left - board_side) * 0.5).max(0.0);
    let board_top = area.top() + ((area.height() - board_side) * 0.5).max(0.0);
    let board_rect = Rect::from_min_size(pos2(board_left, board_top), vec2(board_side, board_side));
    SplitGeometry {
        board_side,
        panel_w,
        collapsed,
        board_rect,
        panel_rect,
        area,
    }
}

/// Draw the common side-panel header: a rounded icon tile beside the title.
pub fn panel_header(ui: &mut Ui, theme: &Theme, icon: &str, title: &str) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, SPLIT_HEADER_ICON), Sense::hover());
    let tile = Rect::from_min_size(rect.min, vec2(SPLIT_HEADER_ICON, SPLIT_HEADER_ICON));
    ui.painter().rect_filled(
        tile,
        CornerRadius::same(theme.radius.clamp(0.0, 10.0) as u8),
        theme.surface_2.c(),
    );
    ui.painter().rect_stroke(
        tile,
        CornerRadius::same(theme.radius.clamp(0.0, 10.0) as u8),
        Stroke::new(1.0, theme.border.c()),
        egui::StrokeKind::Inside,
    );
    let icon_rect = tile.shrink(7.0);
    icons::paint(ui, icon, icon_rect, theme.accent.c());
    ui.painter().text(
        pos2(tile.right() + SPLIT_HEADER_GAP, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        fonts::heading(SPLIT_TITLE_SIZE),
        theme.text.c(),
    );
}

/// Draw the instructor line shared by Learn and Puzzles: a small circular
/// icon beside a wrapping speech bubble holding one short sentence.
pub fn bubble(ui: &mut Ui, theme: &Theme, icon: &str, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = SPLIT_AVATAR_GAP;
        let (avatar_rect, _) =
            ui.allocate_exact_size(vec2(SPLIT_AVATAR, SPLIT_AVATAR), Sense::hover());
        let painter = ui.painter_at(avatar_rect);
        painter.circle_filled(avatar_rect.center(), SPLIT_AVATAR * 0.5, theme.surface_2.c());
        painter.circle_stroke(
            avatar_rect.center(),
            SPLIT_AVATAR * 0.5,
            Stroke::new(1.0, theme.border.c()),
        );
        let icon_rect = Rect::from_center_size(avatar_rect.center(), vec2(18.0, 18.0));
        icons::paint(ui, icon, icon_rect, theme.accent.c());

        let avail = (ui.available_width()).max(80.0);
        let frame = egui::Frame::NONE
            .fill(theme.surface_2.c())
            .stroke(Stroke::new(1.0, theme.border.c()))
            .corner_radius(CornerRadius::same(SPLIT_BUBBLE_RADIUS as u8))
            .inner_margin(egui::Margin::symmetric(
                SPLIT_BUBBLE_PAD_X as i8,
                SPLIT_BUBBLE_PAD_Y as i8,
            ));
        frame.show(ui, |ui| {
            let text_w = (avail - SPLIT_BUBBLE_PAD_X * 2.0 - 4.0).max(40.0);
            ui.set_max_width(text_w);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(shorten(text, 150))
                        .font(fonts::prose(12.0))
                        .color(theme.text.c()),
                )
                .wrap(),
            );
        });
    });
}

pub fn shorten(text: &str, max_chars: usize) -> String {
    let clean: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max_chars {
        return clean;
    }
    let mut out: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Draw content inside a live-style side panel container: raised surface,
/// hairline border, shared radius and 16 px padding.
pub fn panel<R>(
    ui: &mut Ui,
    theme: &Theme,
    rect: Rect,
    id_salt: &str,
    add: impl FnOnce(&mut Ui, Rect) -> R,
) -> R {
    let painter = ui.painter_at(rect);
    let radius = egui::CornerRadius::same(theme.radius.min(20.0) as u8);
    painter.rect_filled(rect, radius, theme.surface.c());
    painter.rect_stroke(
        rect,
        radius,
        egui::Stroke::new(1.0, theme.border.c()),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(LIVE_PANEL_PAD);
    let mut panel_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(format!("{id_salt}-inner"))
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    panel_ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    add(&mut panel_ui, inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{RAIL_SLOT_W, board_side, live_layout};

    const WINDOWS: [(f32, f32); 4] = [
        (1366.0, 768.0),
        (1440.0, 900.0),
        (1818.0, 1075.0),
        (1859.0, 1128.0),
    ];

    #[test]
    fn split_board_matches_live_board_at_reference_windows() {
        for (w, h) in WINDOWS {
            let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
            let area = Rect::from_min_max(pos2(RAIL_SLOT_W, 0.0), pos2(w, h));
            let geo = geometry(window, area);
            let (live_board, live_panel, live_collapsed) = live_layout(w, h);
            assert_eq!(geo.board_side, live_board, "board side at {w}x{h}");
            assert_eq!(geo.board_side, board_side(w, h), "shared board at {w}x{h}");
            assert_eq!(geo.panel_w, live_panel, "panel width at {w}x{h}");
            assert_eq!(geo.collapsed, live_collapsed, "collapse at {w}x{h}");
            assert_eq!(geo.board_rect.width(), geo.board_side);
            assert_eq!(geo.board_rect.height(), geo.board_side);
            assert!((geo.panel_rect.width() - geo.panel_w).abs() < 0.01);
        }
    }

    #[test]
    fn split_board_stays_centred_and_clear_of_panel() {
        for (w, h) in WINDOWS {
            let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
            let area = Rect::from_min_max(pos2(RAIL_SLOT_W, 0.0), pos2(w, h));
            let geo = geometry(window, area);
            let board_centre_y = geo.board_rect.center().y;
            assert!((board_centre_y - area.center().y).abs() < 0.01);
            assert!(geo.board_rect.right() <= geo.panel_rect.left() + 0.01);
            assert!(geo.board_rect.left() >= area.left() + LIVE_GAP - 0.01);
        }
    }
}
