//! Shared monochrome components matching the dark minimal reference.
//!
//! Surfaces are near-black fills with a hairline border and a generous radius;
//! primary actions are white pills with dark text, secondary actions are dark
//! pills with a faint rim. Depth comes from the surface steps and the border —
//! no shadows or glass effects.

use egui::{
    Align2, Color32, CornerRadius, FontId, Response, RichText, Sense, Stroke, Ui, pos2, vec2,
};

use crate::assets::fonts;
use crate::theme::Theme;

pub const GAP: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Soft-white fill with dark text. One per screen region at most.
    Primary,
    /// Flat dark-grey fill with a hairline border.
    Secondary,
    /// Transparent until hovered.
    Ghost,
    /// Destructive action.
    Danger,
}

/// Flat card/panel surface colour: the first raised dark-grey step.
pub fn panel_fill(theme: &Theme) -> Color32 {
    theme.surface.c()
}

pub fn card<R>(ui: &mut Ui, theme: &Theme, padding: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_sized(ui, theme, padding, None, add)
}

pub fn card_sized<R>(
    ui: &mut Ui,
    theme: &Theme,
    padding: f32,
    min_height: Option<f32>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let _span = tracing::trace_span!("glass_card").entered();
    let radius = theme.radius.clamp(0.0, 20.0);
    let frame = egui::Frame::NONE
        .fill(panel_fill(theme))
        .stroke(Stroke::new(1.0, theme.border.c()))
        .corner_radius(CornerRadius::same(radius as u8))
        .inner_margin(egui::Margin::same(padding as i8))
        .outer_margin(egui::Margin::same(0));

    let inner = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        if let Some(h) = min_height {
            ui.set_min_height((h - padding * 2.0).max(0.0));
        }
        add(ui)
    });
    let _ = radius;
    inner.inner
}

/// Text colour for a button kind.
fn button_text_colour(theme: &Theme, kind: ButtonKind) -> Color32 {
    match kind {
        ButtonKind::Primary => theme.on_accent(),
        ButtonKind::Secondary => theme.text.c(),
        ButtonKind::Ghost => theme.text_dim.c(),
        ButtonKind::Danger => theme.bad.c(),
    }
}

/// Visual state of a button, used by the Theme Editor preview so normal,
/// hover and pressed styling can be shown side by side without interaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVisualState {
    Normal,
    Hover,
    Pressed,
}

/// Paint a button's fill, border and instant hover/pressed state.
fn button_frame(
    ui: &Ui,
    theme: &Theme,
    rect: egui::Rect,
    response: &Response,
    kind: ButtonKind,
) -> CornerRadius {
    button_frame_state(
        ui,
        theme,
        rect,
        kind,
        ButtonVisualState::from_response(response),
    )
}

impl ButtonVisualState {
    fn from_response(response: &Response) -> Self {
        if response.is_pointer_button_down_on() {
            Self::Pressed
        } else if response.hovered() {
            Self::Hover
        } else {
            Self::Normal
        }
    }
}

fn button_frame_state(
    ui: &Ui,
    theme: &Theme,
    rect: egui::Rect,
    kind: ButtonKind,
    state: ButtonVisualState,
) -> CornerRadius {
    let p = ui.painter();
    // Buttons are full capsules, as in the reference navigation and actions.
    let pill = (rect.height() * 0.5).round().clamp(0.0, 255.0) as u8;
    let cr = CornerRadius::same(pill);
    let hovered = state != ButtonVisualState::Normal;
    let pressed = state == ButtonVisualState::Pressed;
    match kind {
        ButtonKind::Primary => {
            let fill = if pressed {
                theme.accent_deep.c()
            } else if hovered {
                theme.accent_hover.c()
            } else {
                theme.accent.c()
            };
            p.rect_filled(rect, cr, fill);
        }
        ButtonKind::Secondary => {
            let fill = if hovered || pressed {
                theme.surface_3.c()
            } else {
                theme.surface_2.c()
            };
            p.rect_filled(rect, cr, fill);
            p.rect_stroke(
                rect,
                cr,
                Stroke::new(
                    1.0,
                    if hovered {
                        theme.text_dim.with_alpha(170)
                    } else {
                        theme.border.with_alpha(220)
                    },
                ),
                egui::StrokeKind::Inside,
            );
        }
        ButtonKind::Ghost => {
            if hovered || pressed {
                p.rect_filled(
                    rect,
                    cr,
                    theme.text.with_alpha(if pressed { 22 } else { 12 }),
                );
            }
        }
        ButtonKind::Danger => {
            p.rect_filled(rect, cr, theme.surface_2.c());
            p.rect_stroke(
                rect,
                cr,
                Stroke::new(
                    1.0,
                    if hovered {
                        theme.bad.c()
                    } else {
                        theme.bad.with_alpha(140)
                    },
                ),
                egui::StrokeKind::Inside,
            );
        }
    }
    cr
}

fn focus_outline(ui: &Ui, theme: &Theme, rect: egui::Rect, radius: u8) {
    ui.painter().rect_stroke(
        rect.expand(2.0),
        CornerRadius::same(radius.saturating_add(2).min(24)),
        Stroke::new(2.0, theme.accent_highlight.c()),
        egui::StrokeKind::Outside,
    );
}

/// Button with distinct hover, pressed and focused states.
pub fn button(ui: &mut Ui, theme: &Theme, label: &str, kind: ButtonKind) -> Response {
    let _span = tracing::trace_span!("glass_button").entered();
    let font = fonts::heading(13.0);
    let text_colour = button_text_colour(theme, kind);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), text_colour);
    let pad = vec2(19.0, 10.0);
    let size = galley.size() + pad * 2.0;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let cr = button_frame(ui, theme, rect, &response, kind);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, text_colour);
    if response.has_focus() {
        focus_outline(ui, theme, rect, cr.nw);
    }
    response
}

/// Static button rendering at a fixed visual state for the Theme Editor
/// preview. It uses the same frame painter as live buttons, so the preview
/// cannot drift from the real normal, hover and pressed styles.
pub fn button_preview(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    kind: ButtonKind,
    state: ButtonVisualState,
) -> Response {
    let font = fonts::heading(12.0);
    let text_colour = button_text_colour(theme, kind);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_colour);
    let size = galley.size() + vec2(26.0, 14.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    button_frame_state(ui, theme, rect, kind, state);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, text_colour);
    response
}

/// Button drawn in the disabled state. It is not focusable and not clickable,
/// so the caller shows the reason beside it.
pub fn disabled_button(ui: &mut Ui, theme: &Theme, label: &str) -> Response {
    let font = fonts::heading(13.0);
    let colour = theme.text_dim.c().gamma_multiply(0.7);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, colour);
    let size = galley.size() + vec2(38.0, 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let cr = CornerRadius::same((size.y * 0.5).round() as u8);
    ui.painter().rect_filled(rect, cr, theme.surface_2.c());
    ui.painter().rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, theme.border.c()),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, colour);
    response
}

/// Button whose label leads with a theme-tinted icon from the bespoke set.
pub fn button_with_icon(
    ui: &mut Ui,
    theme: &Theme,
    icon: &str,
    label: &str,
    kind: ButtonKind,
) -> Response {
    let _span = tracing::trace_span!("glass_button").entered();
    let font = fonts::heading(13.0);
    let text_colour = button_text_colour(theme, kind);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), text_colour);
    let icon_px = 16.0;
    let gap = 7.0;
    let content_w = icon_px + gap + galley.size().x;
    let pad = vec2(18.0, 10.0);
    let size = vec2(content_w + pad.x * 2.0, galley.size().y + pad.y * 2.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let cr = button_frame(ui, theme, rect, &response, kind);
    let left = rect.center().x - content_w / 2.0;
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(left + icon_px / 2.0, rect.center().y),
        vec2(icon_px, icon_px),
    );
    crate::assets::icons::paint(ui, icon, icon_rect, text_colour);
    ui.painter().galley(
        egui::pos2(
            left + icon_px + gap,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        text_colour,
    );
    if response.has_focus() {
        focus_outline(ui, theme, rect, cr.nw);
    }
    response
}

/// Square icon-only button. The accessible label is its hover tooltip.
pub fn icon_button(
    ui: &mut Ui,
    theme: &Theme,
    icon: &str,
    label: &str,
    kind: ButtonKind,
) -> Response {
    let _span = tracing::trace_span!("glass_icon_button").entered();
    let text_colour = button_text_colour(theme, kind);
    let (rect, response) = ui.allocate_exact_size(vec2(34.0, 30.0), Sense::click());
    let cr = button_frame(ui, theme, rect, &response, kind);
    let icon_rect = egui::Rect::from_center_size(rect.center(), vec2(20.0, 20.0));
    crate::assets::icons::paint(ui, icon, icon_rect, text_colour);
    if response.has_focus() {
        focus_outline(ui, theme, rect, cr.nw);
    }
    response.on_hover_text(label)
}

/// Small rounded label, used for statuses and counts.
pub fn chip(ui: &mut Ui, theme: &Theme, text: &str, colour: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(11.0), colour);
    let size = galley.size() + vec2(14.0, 6.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let pill = CornerRadius::same((size.y * 0.5).round() as u8);
    ui.painter().rect_filled(rect, pill, theme.surface_2.c());
    ui.painter().rect_stroke(
        rect,
        pill,
        Stroke::new(1.0, theme.border.with_alpha(220)),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, colour);
    response
}

pub fn section_label(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(text.to_uppercase())
            .font(fonts::heading(10.0))
            .color(theme.text_dim.c()),
    );
    ui.add_space(2.0);
}

pub fn mono(ui: &mut Ui, theme: &Theme, text: &str, size: f32, colour: Option<Color32>) {
    ui.label(
        RichText::new(text)
            .font(fonts::mono(size))
            .color(colour.unwrap_or_else(|| theme.text.c())),
    );
}

/// Segmented control. Returns true when the selection changed.
pub fn segmented(
    ui: &mut Ui,
    theme: &Theme,
    id: egui::Id,
    options: &[&str],
    selected: &mut usize,
) -> bool {
    segmented_width(ui, theme, id, options, selected, None)
}

/// [`segmented`] at an explicit preferred width. The control still widens when
/// a label would not fit, so tabs never overlap.
pub fn segmented_width(
    ui: &mut Ui,
    theme: &Theme,
    id: egui::Id,
    options: &[&str],
    selected: &mut usize,
    preferred_width: Option<f32>,
) -> bool {
    let mut changed = false;
    let count = options.len().max(1) as f32;
    let available = ui.available_width().max(120.0);
    let preferred = preferred_width
        .unwrap_or_else(|| available.clamp(200.0, 560.0))
        .min(available);
    let font = fonts::heading(12.0);
    let widest = options
        .iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap((*label).to_owned(), font.clone(), theme.text.c())
                .size()
                .x
        })
        .fold(0.0f32, f32::max);
    let seg_w = (preferred / count).max(widest + 18.0);
    let total_w = (seg_w * count).min(available);
    let h = 32.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total_w, h), Sense::hover());
    let cr = CornerRadius::same((h * 0.5).round() as u8);
    ui.painter().rect_filled(rect, cr, theme.surface.c());
    ui.painter().rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, theme.border.c()),
        egui::StrokeKind::Inside,
    );

    let seg_w = rect.width() / count;
    for (i, label) in options.iter().enumerate() {
        let seg = egui::Rect::from_min_size(
            pos2(rect.left() + seg_w * i as f32 + 2.0, rect.top() + 2.0),
            vec2(seg_w - 4.0, h - 4.0),
        );
        let seg_cr = CornerRadius::same(((h - 4.0) * 0.5).round() as u8);
        let resp = ui.interact(seg, id.with(i), Sense::click());
        if resp.clicked() && *selected != i {
            *selected = i;
            changed = true;
        }
        if *selected == i {
            ui.painter().rect_filled(seg, seg_cr, theme.accent.c());
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(seg, seg_cr, theme.text.with_alpha(10));
        }
        let colour = if *selected == i {
            theme.on_accent()
        } else {
            theme.text_dim.c()
        };
        ui.painter().text(
            seg.center(),
            Align2::CENTER_CENTER,
            *label,
            fonts::heading(12.0),
            colour,
        );
    }
    changed
}

/// One option row inside a combo-box popup, painted with the active theme
/// rather than egui's default `selectable_label` look.
pub fn selectable_row(ui: &mut Ui, theme: &Theme, selected: bool, label: &str) -> Response {
    let text_colour = if selected {
        theme.accent.c()
    } else {
        theme.text_dim.c()
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::heading(12.0), text_colour);
    let pad = vec2(10.0, 6.0);
    // Rows never grow past the column they are in: a long opening name is
    // clipped instead of pushing the neighbouring columns off screen.
    let width = ui.available_width().max(120.0);
    let size = vec2(width, galley.size().y + pad.y * 2.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let cr = CornerRadius::same(theme.radius.min(8.0) as u8);
    if selected {
        ui.painter().rect_filled(rect, cr, theme.surface_3.c());
        ui.painter().rect_stroke(
            rect,
            cr,
            Stroke::new(1.0, theme.accent.with_alpha(130)),
            egui::StrokeKind::Inside,
        );
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, cr, theme.text.with_alpha(12));
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            cr,
            Stroke::new(2.0, theme.accent_highlight.c()),
            egui::StrokeKind::Inside,
        );
    }
    let text_painter = ui.painter().with_clip_rect(rect.shrink2(vec2(pad.x * 0.5, 0.0)));
    text_painter.galley(
        pos2(rect.left() + pad.x, rect.center().y - galley.size().y / 2.0),
        galley,
        text_colour,
    );
    response
}

/// Toggle switch that matches the reference rather than egui's default checkbox.
pub fn toggle(ui: &mut Ui, theme: &Theme, on: &mut bool, label: &str) -> Response {
    let h = 36.0;
    let w = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    if response.clicked() {
        *on = !*on;
    }
    let track =
        egui::Rect::from_center_size(pos2(rect.right() - 24.0, rect.center().y), vec2(40.0, 22.0));
    ui.painter().text(
        pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        theme.text.c(),
    );
    let fill = if *on {
        theme.accent.c()
    } else {
        theme.surface_3.c()
    };
    // Toggle capsules are the one rounded-pill exception.
    ui.painter()
        .rect_filled(track, CornerRadius::same(11), fill); // lint-allow: toggle capsule
    let knob_x = if *on {
        track.right() - 11.0
    } else {
        track.left() + 11.0
    };
    ui.painter().circle_filled(
        pos2(knob_x, track.center().y),
        8.5,
        theme.bg.c(),
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(2.0, theme.accent_highlight.c()),
            egui::StrokeKind::Inside,
        );
    }
    response
}

pub fn divider(ui: &mut Ui, theme: &Theme) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0, theme.border.c()),
    );
}

/// A single-line input painted to match the glass surfaces.
///
/// The stock text edit sits on egui's own background, which reads as a hole in
/// the royal-black panels; this paints our own fill, hairline and focus ring.
/// `secret` masks the text, for an API token.
pub fn text_field(
    ui: &mut Ui,
    theme: &Theme,
    value: &mut String,
    hint: &str,
    secret: bool,
) -> Response {
    let width = ui.available_width();
    text_field_sized(ui, theme, value, hint, secret, width)
}

/// The same field at an explicit width.
///
/// A full-width field inside a horizontal row would take the whole row and
/// squeeze its siblings to nothing, so rows that hold two fields pass half the
/// row width here instead.
pub fn text_field_sized(
    ui: &mut Ui,
    theme: &Theme,
    value: &mut String,
    hint: &str,
    secret: bool,
    width: f32,
) -> Response {
    text_field_sized_inner(ui, theme, value, hint, secret, width, None)
}

/// Same as [`text_field_sized`], with a character limit.
pub fn text_field_sized_limited(
    ui: &mut Ui,
    theme: &Theme,
    value: &mut String,
    hint: &str,
    width: f32,
    max_chars: usize,
) -> Response {
    text_field_sized_inner(ui, theme, value, hint, false, width, Some(max_chars))
}

fn text_field_sized_inner(
    ui: &mut Ui,
    theme: &Theme,
    value: &mut String,
    hint: &str,
    secret: bool,
    width: f32,
    max_chars: Option<usize>,
) -> Response {
    let width = width.max(40.0);
    let font = fonts::prose(13.0);
    let margin = egui::Margin::symmetric(10, 8);
    let text_height = ui.fonts_mut(|f| f.row_height(&font));
    let height = text_height + margin.sum().y;
    // The box is allocated and painted first, then the text edit is placed on
    // top of it. Painting the fill after adding the widget would cover the
    // typed text and the hint, leaving an apparently empty field.
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let corner = CornerRadius::same(theme.radius.min(10.0) as u8);
    ui.painter().rect_filled(rect, corner, theme.surface.c());
    ui.painter().rect_stroke(
        rect,
        corner,
        Stroke::new(1.0, theme.border.c()),
        egui::StrokeKind::Inside,
    );
    let inner = egui::Rect::from_min_size(
        pos2(rect.left() + margin.leftf(), rect.top() + margin.topf()),
        vec2((rect.width() - margin.sum().x).max(16.0), text_height),
    );
    let mut edit = egui::TextEdit::singleline(value)
        .hint_text(hint)
        .desired_width(inner.width())
        .font(font)
        .text_color(theme.text.c())
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO);
    if secret {
        edit = edit.password(true);
    }
    if let Some(limit) = max_chars {
        edit = edit.char_limit(limit);
    }
    let mut response = ui.put(inner, edit);
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            corner,
            Stroke::new(2.0, theme.accent_highlight.c()),
            egui::StrokeKind::Inside,
        );
    }
    // Report the whole box as the widget's rect, so hover and layout code see
    // the field the player actually clicks.
    response.rect = rect;
    response
}

/// Styled multi-line field matching [`text_field_sized`].
pub fn text_area(
    ui: &mut Ui,
    theme: &Theme,
    value: &mut String,
    rows: usize,
    font: FontId,
    width: f32,
) -> Response {
    let width = width.max(40.0);
    let margin = egui::Margin::symmetric(10, 8);
    let row_height = ui.fonts_mut(|f| f.row_height(&font));
    let height = row_height * rows as f32 + margin.sum().y;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let corner = CornerRadius::same(theme.radius.min(10.0) as u8);
    ui.painter().rect_filled(rect, corner, theme.surface.c());
    ui.painter().rect_stroke(
        rect,
        corner,
        Stroke::new(1.0, theme.border.c()),
        egui::StrokeKind::Inside,
    );
    let inner = egui::Rect::from_min_size(
        pos2(rect.left() + margin.leftf(), rect.top() + margin.topf()),
        vec2(
            (rect.width() - margin.sum().x).max(16.0),
            (height - margin.sum().y).max(row_height),
        ),
    );
    let edit = egui::TextEdit::multiline(value)
        .desired_rows(rows)
        .desired_width(inner.width())
        .font(font)
        .text_color(theme.text.c())
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO);
    let mut response = ui.put(inner, edit);
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            corner,
            Stroke::new(2.0, theme.accent_highlight.c()),
            egui::StrokeKind::Inside,
        );
    }
    response.rect = rect;
    response
}

/// Inline text-only button with themed hover and active states, for compact
/// controls such as move-list entries and path tokens.
pub fn text_button(
    ui: &mut Ui,
    theme: &Theme,
    text: &str,
    font: FontId,
    colour: Color32,
    active: bool,
) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, colour);
    let size = galley.size() + vec2(12.0, 6.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let cr = CornerRadius::same(theme.radius.min(8.0) as u8);
    if active {
        ui.painter().rect_filled(rect, cr, theme.surface_3.c());
        ui.painter().rect_stroke(
            rect,
            cr,
            Stroke::new(1.0, theme.accent.with_alpha(140)),
            egui::StrokeKind::Inside,
        );
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, cr, theme.text.with_alpha(12));
    }
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, colour);
    response
}

/// Stat card: large mono figure with a dim caption and optional delta.
/// Thin progress meter used by course and curriculum widgets.
pub fn progress(ui: &mut Ui, theme: &Theme, fraction: f32, height: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let f = fraction.clamp(0.0, 1.0);
    ui.painter()
        .rect_filled(rect, CornerRadius::same(2), theme.text.with_alpha(18));
    if f > 0.0 {
        let filled = egui::Rect::from_min_size(rect.min, vec2(rect.width() * f, height));
        ui.painter()
            .rect_filled(filled, CornerRadius::same(2), theme.text_dim.c());
    }
}

/// Theme-native slider.
///
/// egui's stock slider paints its handle with the same fill as its rail, so on
/// a near-black surface the control reads as a dot with no track. This paints
/// the rail, the accent run-up, a gold handle and a mono readout from the same
/// tokens as the rest of the shell.
///
/// `step` is the increment the value snaps to; pass `0.0` for continuous.
pub fn slider(
    ui: &mut Ui,
    theme: &Theme,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    readout: &str,
) -> Response {
    let (lo, hi) = (*range.start(), *range.end());
    let span = (hi - lo).max(f32::EPSILON);

    let readout_galley =
        ui.painter()
            .layout_no_wrap(readout.to_owned(), fonts::mono(11.0), theme.text.c());
    let readout_w = readout_galley.size().x;

    let height = 26.0;
    let width = ui.available_width().min(420.0);
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());

    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let track_left = rect.left() + 4.0;
        let track_right = rect.right() - readout_w - 12.0;
        let t = ((pos.x - track_left) / (track_right - track_left).max(1.0)).clamp(0.0, 1.0);
        let mut next = lo + t * span;
        if step > 0.0 {
            next = ((next - lo) / step).round() * step + lo;
        }
        next = next.clamp(lo, hi);
        if (next - *value).abs() > f32::EPSILON {
            *value = next;
            response.mark_changed();
        }
    }

    let t = ((*value - lo) / span).clamp(0.0, 1.0);
    let track_left = rect.left() + 4.0;
    let track_right = rect.right() - readout_w - 12.0;
    let center_y = rect.center().y;
    let track = egui::Rect::from_min_max(
        egui::pos2(track_left, center_y - 2.0),
        egui::pos2(track_right, center_y + 2.0),
    );

    let p = ui.painter();
    p.rect_filled(track, CornerRadius::same(2), theme.text.with_alpha(26));

    let handle_x = track_left + (track_right - track_left) * t;
    if handle_x > track_left {
        p.rect_filled(
            egui::Rect::from_min_max(track.min, egui::pos2(handle_x, track.max.y)),
            CornerRadius::same(2),
            theme.accent.c(),
        );
    }

    let radius = 6.0;
    p.circle_filled(egui::pos2(handle_x, center_y), radius, theme.accent.c());
    p.circle_stroke(
        egui::pos2(handle_x, center_y),
        radius,
        Stroke::new(2.0, theme.bg.c()),
    );

    p.galley(
        egui::pos2(
            rect.right() - readout_w,
            center_y - readout_galley.size().y / 2.0,
        ),
        readout_galley,
        theme.text.c(),
    );

    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape_contains_mesh(shape: &egui::Shape) -> bool {
        match shape {
            egui::Shape::Mesh(_) => true,
            egui::Shape::Vec(shapes) => shapes.iter().any(shape_contains_mesh),
            _ => false,
        }
    }

    #[test]
    fn cards_and_buttons_paint_flat_fills_without_meshes() {
        let ctx = egui::Context::default();
        let theme = Theme::mono();
        let out = ctx.run_ui(Default::default(), |ui| {
            card(ui, &theme, 8.0, |ui| {
                ui.label("flat card");
            });
            button(ui, &theme, "Primary", ButtonKind::Primary);
            button(ui, &theme, "Secondary", ButtonKind::Secondary);
        });
        let has_mesh = out
            .shapes
            .iter()
            .any(|clipped| shape_contains_mesh(&clipped.shape));
        out.drop_without_applying_deltas();
        assert!(
            !has_mesh,
            "widgets must paint flat fills, never gradient meshes"
        );
        let a = panel_fill(&theme);
        let b = panel_fill(&theme);
        assert_eq!(a, b, "the panel surface is one flat colour");
        assert_eq!(a.a(), 255, "surfaces are opaque dark greys");
    }

    #[test]
    fn themed_text_controls_allocate_their_full_box() {
        let ctx = egui::Context::default();
        let theme = Theme::mono();
        let mut value = "1. e4 e5".to_string();
        let mut area_rect = egui::Rect::NOTHING;
        let mut button_rect = egui::Rect::NOTHING;
        let out = ctx.run_ui(Default::default(), |ui| {
            let resp = text_area(ui, &theme, &mut value, 4, fonts::mono(11.0), 200.0);
            area_rect = resp.rect;
            let resp = text_button(ui, &theme, "e4", fonts::mono(11.0), theme.text.c(), true);
            button_rect = resp.rect;
        });
        out.drop_without_applying_deltas();
        assert_eq!(area_rect.width(), 200.0);
        assert!(area_rect.height() > 40.0, "multi-line field is tall enough");
        assert!(button_rect.width() > 20.0 && button_rect.height() >= 16.0);
    }

    #[test]
    fn limited_text_field_enforces_its_character_limit() {
        let ctx = egui::Context::default();
        let theme = Theme::mono();
        let mut value = String::new();
        let mut rect = egui::Rect::NOTHING;
        let out = ctx.run_ui(Default::default(), |ui| {
            let resp = text_field_sized_limited(ui, &theme, &mut value, "hint", 180.0, 4);
            resp.request_focus();
            rect = resp.rect;
        });
        out.drop_without_applying_deltas();
        assert_eq!(rect.width(), 180.0);
        let input = egui::RawInput {
            events: vec![egui::Event::Text("abcdefgh".into())],
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            text_field_sized_limited(ui, &theme, &mut value, "hint", 180.0, 4);
        });
        out.drop_without_applying_deltas();
        assert_eq!(value.chars().count(), 4);
    }
}
