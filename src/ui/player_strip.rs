//! Shared player strip above and below the live and review boards.
//!
//! One avatar, a two-line name/subtitle block and an optional clock box. The
//! live game supplies a clock; the review passes `None`, which hides the clock
//! box and lets the name block use the full width.

use crate::assets::fonts;
use crate::theme::Theme;

#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut egui::Ui,
    theme: &Theme,
    rect: egui::Rect,
    name: &str,
    short: &str,
    tooltip: &str,
    clock: Option<&str>,
    active: bool,
    thinking: bool,
    flagged: bool,
    id_salt: &'static str,
) {
    let painter = ui.painter_at(rect);
    let avatar_r = crate::theme::LIVE_AVATAR_PX;
    let avatar_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 2.0, rect.center().y - avatar_r * 0.5),
        egui::vec2(avatar_r, avatar_r),
    );
    painter.circle_filled(avatar_rect.center(), avatar_r * 0.5, theme.surface_3.c());
    painter.circle_stroke(
        avatar_rect.center(),
        avatar_r * 0.5,
        egui::Stroke::new(1.0, theme.border.c()),
    );
    let initial: String = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into());
    painter.text(
        avatar_rect.center(),
        egui::Align2::CENTER_CENTER,
        initial,
        fonts::heading(14.0),
        theme.text.c(),
    );

    let clock_w = crate::theme::LIVE_CLOCK_W;
    let right_area = match clock {
        Some(_) => rect.right() - clock_w - 8.0,
        None => rect.right() - 8.0,
    };
    let text_left = avatar_rect.right() + crate::theme::LIVE_STRIP_AVATAR_GAP;
    let name_font = fonts::heading(crate::theme::LIVE_STRIP_NAME_SIZE);
    let short_font = egui::FontId::proportional(crate::theme::LIVE_STRIP_SUB_SIZE);
    let name_line_h = crate::theme::LIVE_STRIP_NAME_LINE_H;
    let sub_line_h = crate::theme::LIVE_STRIP_SUB_LINE_H;
    let line_gap = crate::theme::LIVE_STRIP_LINE_GAP;
    // Leave room for the thinking dot slot so long names never run into it or
    // the clock box.
    let max_text_w = (right_area - 16.0 - text_left).max(0.0);
    let (name_galley, name_elided) =
        elided_galley(&painter, name, name_font, theme.text.c(), max_text_w);
    let has_sub = !short.trim().is_empty();
    let (short_galley, short_elided) = if has_sub {
        elided_galley(&painter, short, short_font, theme.text_dim.c(), max_text_w)
    } else {
        (
            painter.layout_no_wrap(String::new(), short_font, theme.text_dim.c()),
            false,
        )
    };
    // One vertically centered text block built from fixed line-height boxes:
    // name box + 2px gap + sublabel box = 38px inside the 48px strip.
    let total_h = if has_sub {
        name_line_h + line_gap + sub_line_h
    } else {
        name_line_h
    };
    let block_top = rect.center().y - total_h * 0.5;
    let name_top = block_top;
    let name_y = name_top + (name_line_h - name_galley.size().y) * 0.5;
    let block_clip = egui::Rect::from_min_size(
        egui::pos2(text_left, block_top),
        egui::vec2(max_text_w, total_h),
    );
    let text_painter = painter.with_clip_rect(block_clip);
    text_painter.galley(egui::pos2(text_left, name_y), name_galley, theme.text.c());
    if has_sub {
        let sub_top = name_top + name_line_h + line_gap;
        let sub_y = sub_top + (sub_line_h - short_galley.size().y) * 0.5;
        text_painter.galley(
            egui::pos2(text_left, sub_y),
            short_galley,
            theme.text_dim.c(),
        );
    }
    let name_rect = egui::Rect::from_min_size(
        egui::pos2(text_left, block_top),
        egui::vec2(max_text_w, total_h),
    );

    // Fixed-size thinking slot: a small pulsing dot when the engine searches.
    let dot_rect = egui::Rect::from_center_size(
        egui::pos2(right_area - 8.0, rect.center().y),
        egui::vec2(12.0, 12.0),
    );
    if thinking {
        let t = ui.input(|i| i.time);
        let pulse = 0.5 + 0.5 * (t * 4.0).sin() as f32;
        painter.circle_filled(
            dot_rect.center(),
            3.5,
            theme.accent.with_alpha((90.0 + 130.0 * pulse) as u8),
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(60));
    }

    if let Some(clock) = clock {
        let clock_rect = egui::Rect::from_min_size(
            egui::pos2(rect.right() - clock_w, rect.center().y - 17.0),
            egui::vec2(clock_w, 34.0),
        );
        let radius = egui::CornerRadius::same(8);
        if active {
            painter.rect_filled(clock_rect, radius, theme.accent.c());
        } else {
            painter.rect_filled(clock_rect, radius, theme.surface_2.c());
            painter.rect_stroke(
                clock_rect,
                radius,
                egui::Stroke::new(1.0, theme.border.c()),
                egui::StrokeKind::Inside,
            );
        }
        let clock_colour = if flagged {
            theme.bad.c()
        } else if active {
            theme.on_accent()
        } else {
            theme.text.c()
        };
        painter.text(
            clock_rect.center(),
            egui::Align2::CENTER_CENTER,
            clock,
            fonts::mono(crate::theme::LIVE_CLOCK_FONT),
            clock_colour,
        );
    }

    let resp = ui.interact(
        egui::Rect::from_min_max(name_rect.min, egui::pos2(right_area, name_rect.max.y)),
        ui.scope_id().with(("player-strip-name", id_salt, name)),
        egui::Sense::hover(),
    );
    let mut hover = name.to_owned();
    if !tooltip.is_empty() && tooltip != name {
        hover.push('\n');
        hover.push_str(tooltip);
    }
    if name_elided || short_elided || !hover.is_empty() {
        resp.on_hover_text(hover);
    }
}

/// Lay out one line of text, trimming it with a trailing ellipsis if it is
/// wider than `max_w`. Returns the galley and whether it was truncated.
fn elided_galley(
    painter: &egui::Painter,
    text: &str,
    font: egui::FontId,
    colour: egui::Color32,
    max_w: f32,
) -> (std::sync::Arc<egui::Galley>, bool) {
    let full = painter.layout_no_wrap(text.to_owned(), font.clone(), colour);
    if full.size().x <= max_w {
        return (full, false);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    let mut best = painter.layout_no_wrap("…".to_owned(), font.clone(), colour);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        let galley = painter.layout_no_wrap(candidate, font.clone(), colour);
        if galley.size().x <= max_w {
            best = galley;
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    (best, true)
}
