//! Shared right-side drawer sheet.
//!
//! The Appearance panel and the Game Review analysis settings both open the
//! same floating sheet over the right side panel. It never pushes or resizes
//! the board: it overlays the window foreground with a short eased slide from
//! the right edge, closes on Escape, an outside click or its Close button, and
//! plays its close animation even though the caller owns the open flag.

use egui::{Context, CornerRadius, RichText, Stroke};

use crate::assets::fonts;
use crate::theme::{
    APPEARANCE_DRAWER_W, DRAWER_CLOSE_S, DRAWER_OPEN_S, DRAWER_SHEET_HEADER_GAP, DRAWER_SHEET_PAD,
    DRAWER_SLIDE, LIVE_GAP, LIVE_MARGIN_Y, Theme,
};
use crate::ui::widgets::{self, ButtonKind};

#[derive(Clone, Copy)]
struct DrawerAnim {
    t: f32,
    last_time: f64,
    was_open: bool,
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Draw one right-side drawer sheet over the live layout's side panel.
///
/// Returns `true` when the user asked to close it (Escape, clicking outside,
/// or the header Close button). The caller owns the open state and should
/// clear it on the next frame; the animation still finishes because this is
/// called every frame with `open = false`.
pub fn show(
    ctx: &Context,
    theme: &Theme,
    id_salt: &'static str,
    title: &str,
    open: bool,
    body: impl FnOnce(&mut egui::Ui, &Theme),
) -> bool {
    let state_id = egui::Id::unique((id_salt, "state"));
    let now = ctx.input(|i| i.time);
    let mut state = ctx
        .data(|d| d.get_temp::<DrawerAnim>(state_id))
        .unwrap_or(DrawerAnim {
            t: 0.0,
            last_time: now,
            was_open: false,
        });
    let just_opened = open && !state.was_open;
    state.was_open = open;
    let dt = (now - state.last_time).clamp(0.0, 0.1) as f32;
    state.last_time = now;
    let target = if open { 1.0 } else { 0.0 };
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
    ctx.data_mut(|d| d.insert_temp(state_id, state));

    if state.t <= 0.0001 && !open {
        return false;
    }

    let screen = ctx.content_rect();
    let (_, panel_w, _) = crate::theme::live_layout(screen.width(), screen.height());
    let width = APPEARANCE_DRAWER_W
        .max(panel_w)
        .min((screen.width() - 2.0 * LIVE_GAP).max(240.0));
    let top = screen.top() + LIVE_MARGIN_Y;
    let bottom = screen.bottom() - LIVE_MARGIN_Y;
    let right = screen.right() - LIVE_GAP;
    let rest = egui::Rect::from_min_max(egui::pos2(right - width, top), egui::pos2(right, bottom));
    let progress = ease_out_cubic(state.t);
    let offset = (1.0 - progress) * DRAWER_SLIDE;
    let rect = rest.translate(egui::vec2(offset, 0.0));

    let mut close_requested = false;
    if open {
        let esc = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let clicked_outside = ctx.input(|i| {
            i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rest.contains(p))
        });
        if esc || (!just_opened && clicked_outside) {
            close_requested = true;
        }
    }

    let area = egui::Area::new(egui::Id::unique((id_salt, "area")))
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
            let inner = outer.shrink(DRAWER_SHEET_PAD);
            let mut content = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt((id_salt, "content"))
                    .max_rect(inner)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            content.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

            content.horizontal(|ui| {
                ui.label(
                    RichText::new(title)
                        .font(fonts::heading(16.0))
                        .color(theme.text.c()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, theme, "Close", ButtonKind::Ghost).clicked() {
                        close_requested = true;
                    }
                });
            });
            content.add_space(DRAWER_SHEET_HEADER_GAP);

            let body_rect = egui::Rect::from_min_max(
                egui::pos2(inner.left(), content.cursor().top()),
                egui::pos2(inner.right(), inner.bottom()),
            );
            let mut body_ui = content.new_child(
                egui::UiBuilder::new()
                    .id_salt((id_salt, "body"))
                    .max_rect(body_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            body_ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            body(&mut body_ui, theme);
        });
    let _ = area;
    close_requested
}
