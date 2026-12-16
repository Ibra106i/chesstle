//! Shared liquid-glass components.
//!
//! The reference screens use translucent fills, a top-edge highlight, a hairline
//! inner border and a soft outer glow. That is painted here with egui's painter
//! and `Frame` — layered rounded rects and gradient-free fills — rather than a
//! real backdrop blur, which keeps the frame budget on old hardware.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Response, RichText, Sense, Stroke, Ui,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use crate::assets::fonts;
use crate::theme::Theme;

pub const GAP: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Gold gradient fill. One per screen region at most.
    Primary,
    /// Glass fill with gold hairline.
    Secondary,
    /// Transparent until hovered.
    Ghost,
    /// Destructive action.
    Danger,
}

/// The glass surface colour for a theme: the tint lifted slightly toward the
/// text colour so the panel reads above the background without a blur.
pub fn glass_fill(theme: &Theme) -> Color32 {
    let s = theme.glass_strength.clamp(0.0, 1.0);
    let base = theme.glass_tint.c();
    let alpha = (150.0 + 80.0 * s) as u8;
    let_rgba(base, alpha)
}

fn let_rgba(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// Outer glow pass. Painted after content but expand outside the card rect, so
/// it never covers text.
fn glow(ui: &Ui, rect: egui::Rect, theme: &Theme, radius: f32) {
    let s = theme.glass_strength.clamp(0.0, 1.0);
    if s <= 0.02 {
        return;
    }
    for (i, alpha) in [(2.0, 14u8), (4.5, 7u8)] {
        ui.painter().rect_stroke(
            rect.expand(i * s),
            CornerRadius::same((radius + i) as u8),
            Stroke::new(i * s, theme.accent.with_alpha(alpha)),
            egui::StrokeKind::Outside,
        );
    }
}

/// Cached vertical-gradient rounded mesh.
///
/// Glass fills with a subtle top-to-bottom sheen are built once per distinct
/// rect/colour/radius and reused as an `Arc<Mesh>` on later frames, so painting
/// a screen does not rebuild vertex buffers every repaint. The cache is a small
/// render-thread-local map; when layout changes constantly it clears rather
/// than growing without bound.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GlassMeshKey {
    rect: [u32; 4],
    radius: u8,
    top: [u8; 4],
    bottom: [u8; 4],
}

thread_local! {
    static GLASS_MESHES: RefCell<HashMap<GlassMeshKey, Arc<egui::Mesh>>> =
        RefCell::new(HashMap::new());
}

fn gradient_mesh(
    rect: egui::Rect,
    radius: f32,
    top: Color32,
    bottom: Color32,
) -> Arc<egui::Mesh> {
    let key = GlassMeshKey {
        rect: [
            rect.left().to_bits(),
            rect.top().to_bits(),
            rect.right().to_bits(),
            rect.bottom().to_bits(),
        ],
        radius: radius.round().clamp(0.0, 255.0) as u8,
        top: top.to_array(),
        bottom: bottom.to_array(),
    };
    if let Some(mesh) = GLASS_MESHES.with(|cache| cache.borrow().get(&key).cloned()) {
        return mesh;
    }
    let mesh = Arc::new(build_gradient_mesh(rect, radius, top, bottom));
    GLASS_MESHES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= 256 {
            cache.clear();
        }
        cache.insert(key, mesh.clone());
    });
    mesh
}

fn build_gradient_mesh(
    rect: egui::Rect,
    radius: f32,
    top: Color32,
    bottom: Color32,
) -> egui::Mesh {
    use egui::epaint::Vertex;
    let mut mesh = egui::Mesh::default();
    let r = radius.clamp(0.0, rect.width().min(rect.height()) * 0.5);
    if r <= 0.5 {
        let mut add = |p: egui::Pos2| {
            let t = ((p.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
            let c = top.lerp_to_gamma(bottom, t);
            mesh.colored_vertex(p, c);
        };
        add(rect.left_top());
        add(rect.right_top());
        add(rect.left_bottom());
        add(rect.right_bottom());
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 1, 3);
        return mesh;
    }
    let colour_at = |y: f32| {
        let t = ((y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
        top.lerp_to_gamma(bottom, t)
    };
    let mut points: Vec<egui::Pos2> = Vec::with_capacity(16);
    let segs = 4;
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -std::f32::consts::FRAC_PI_2),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), std::f32::consts::FRAC_PI_2),
        (pos2(rect.left() + r, rect.top() + r), std::f32::consts::PI),
    ];
    for (center, start) in corners {
        for i in 0..=segs {
            if i == segs {
                // Endpoint is the next corner's start; skip to avoid a
                // duplicate vertex.
                continue;
            }
            let a = start + std::f32::consts::FRAC_PI_2 * (i as f32 / segs as f32);
            points.push(center + vec2(a.cos(), a.sin()) * r);
        }
    }
    for p in &points {
        mesh.vertices.push(Vertex::untextured(*p, colour_at(p.y)));
    }
    let center = rect.center();
    mesh.vertices
        .push(Vertex::untextured(center, colour_at(center.y)));
    let mid = points.len() as u32;
    for i in 0..points.len() as u32 {
        let next = (i + 1) % points.len() as u32;
        mesh.add_triangle(mid, i, next);
    }
    mesh
}

fn paint_glass_gradient(painter: &egui::Painter, rect: egui::Rect, radius: f32, theme: &Theme) {
    let s = theme.glass_strength.clamp(0.0, 1.0);
    if s <= 0.02 {
        return;
    }
    let base = glass_fill(theme);
    let top = Color32::from_rgba_unmultiplied(
        base.r(),
        base.g(),
        base.b(),
        (base.a() as f32 * 0.92) as u8,
    );
    let bottom = Color32::from_rgba_unmultiplied(
        (base.r() as f32 * 0.92) as u8,
        (base.g() as f32 * 0.92) as u8,
        (base.b() as f32 * 0.92) as u8,
        base.a(),
    );
    let mesh = gradient_mesh(rect, radius, top, bottom);
    painter.add(egui::Shape::Mesh(mesh));
}

fn paint_button_gradient(
    painter: &egui::Painter,
    rect: egui::Rect,
    cr: CornerRadius,
    theme: &Theme,
) {
    let top = theme.accent_highlight.with_alpha(48);
    let bottom = theme.accent_deep.with_alpha(40);
    let mesh = gradient_mesh(rect, cr.nw as f32, top, bottom);
    painter.add(egui::Shape::Mesh(mesh));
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
    let radius = theme.radius.max(8.0);
    let frame = egui::Frame::NONE
        .fill(glass_fill(theme))
        .stroke(Stroke::new(1.0, theme.glass_border.c()))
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
    let rect = inner.response.rect;

    // Top-edge highlight: a bright hairline fading across the card width.
    let y = rect.top() + 0.5;
    ui.painter().line_segment(
        [pos2(rect.left() + radius, y), rect.center_top()],
        Stroke::new(1.0, theme.text.with_alpha(30)),
    );
    ui.painter().line_segment(
        [rect.center_top(), pos2(rect.right() - radius, y)],
        Stroke::new(1.0, theme.text.with_alpha(8)),
    );
    glow(ui, rect, theme, radius);

    inner.inner
}

/// Glass button with distinct hover, pressed and focused states.
pub fn button(ui: &mut Ui, theme: &Theme, label: &str, kind: ButtonKind) -> Response {
    let _span = tracing::trace_span!("glass_button").entered();
    let font = fonts::heading(13.0);
    let text_colour = match kind {
        ButtonKind::Primary => theme.on_accent(),
        ButtonKind::Secondary => theme.accent.c(),
        ButtonKind::Ghost => theme.text_dim.c(),
        ButtonKind::Danger => theme.bad.c(),
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), text_colour);
    let pad = vec2(15.0, 9.0);
    let size = galley.size() + pad * 2.0;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    paint_button(ui, theme, rect, &response, kind, &galley, text_colour);
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(theme.radius as u8 + 2),
            Stroke::new(2.0, theme.accent_highlight.c()),
            egui::StrokeKind::Outside,
        );
    }
    response
}

fn paint_button(
    ui: &Ui,
    theme: &Theme,
    rect: egui::Rect,
    response: &Response,
    kind: ButtonKind,
    galley: &std::sync::Arc<egui::Galley>,
    text_colour: Color32,
) {
    let p = ui.painter();
    let cr = CornerRadius::same(theme.radius.max(8.0) as u8);
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();

    match kind {
        ButtonKind::Primary => {
            let fill = if pressed { theme.accent_deep.c() } else { theme.accent.c() };
            p.rect_filled(rect, cr, fill);
            paint_button_gradient(p, rect, cr, theme);
            if hovered {
                p.rect_filled(rect, cr, theme.text.with_alpha(18));
            }
            p.rect_stroke(
                rect,
                cr,
                Stroke::new(1.0, theme.accent_highlight.with_alpha(150)),
                egui::StrokeKind::Inside,
            );
            // Crisp top sheen instead of a banded gradient.
            p.line_segment(
                [
                    egui::pos2(rect.left() + cr.nw as f32, rect.top() + 1.0),
                    egui::pos2(rect.right() - cr.ne as f32, rect.top() + 1.0),
                ],
                Stroke::new(1.0, theme.accent_highlight.with_alpha(200)),
            );
            p.galley(rect.center() - galley.size() / 2.0, galley.clone(), text_colour);
        }
        ButtonKind::Secondary => {
            p.rect_filled(rect, cr, glass_fill(theme));
            paint_glass_gradient(p, rect, cr.nw as f32, theme);
            if hovered {
                p.rect_filled(rect, cr, theme.accent.with_alpha(24));
            }
            if pressed {
                p.rect_filled(rect, cr, theme.accent.with_alpha(44));
            }
            p.rect_stroke(rect, cr, Stroke::new(1.0, theme.glass_border.c()), egui::StrokeKind::Inside);
            p.galley(rect.center() - galley.size() / 2.0, galley.clone(), text_colour);
        }
        ButtonKind::Ghost => {
            if hovered || pressed {
                p.rect_filled(rect, cr, theme.text.with_alpha(if pressed { 20 } else { 12 }));
            }
            p.galley(rect.center() - galley.size() / 2.0, galley.clone(), text_colour);
        }
        ButtonKind::Danger => {
            p.rect_filled(rect, cr, theme.bad.with_alpha(if pressed { 60 } else { 34 }));
            p.rect_stroke(rect, cr, Stroke::new(1.0, theme.bad.with_alpha(160)), egui::StrokeKind::Inside);
            p.galley(rect.center() - galley.size() / 2.0, galley.clone(), text_colour);
        }
    }
}

/// Small rounded label, used for statuses and counts.
pub fn chip(ui: &mut Ui, theme: &Theme, text: &str, colour: Color32) -> Response {
    let _ = theme;
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(11.0), colour);
    let size = galley.size() + vec2(12.0, 5.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(6), colour.gamma_multiply(0.16));
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, colour.gamma_multiply(0.45)),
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
    let mut changed = false;
    let total_w = ui.available_width().clamp(200.0, 560.0);
    let h = 30.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total_w, h), Sense::hover());
    let cr = CornerRadius::same(8);
    ui.painter()
        .rect_filled(rect, cr, theme.bg.c().gamma_multiply(1.7));
    ui.painter().rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, theme.glass_border.c()),
        egui::StrokeKind::Inside,
    );

    let seg_w = rect.width() / options.len().max(1) as f32;
    for (i, label) in options.iter().enumerate() {
        let seg = egui::Rect::from_min_size(
            pos2(rect.left() + seg_w * i as f32 + 2.0, rect.top() + 2.0),
            vec2(seg_w - 4.0, h - 4.0),
        );
        let resp = ui.interact(seg, id.with(i), Sense::click());
        if resp.clicked() && *selected != i {
            *selected = i;
            changed = true;
        }
        if *selected == i {
            ui.painter()
                .rect_filled(seg, CornerRadius::same(6), theme.accent.with_alpha(40));
            ui.painter().rect_stroke(
                seg,
                CornerRadius::same(6),
                Stroke::new(1.0, theme.accent.with_alpha(140)),
                egui::StrokeKind::Inside,
            );
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(seg, CornerRadius::same(6), theme.text.with_alpha(10));
        }
        let colour = if *selected == i {
            theme.accent.c()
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
    let width = ui
        .available_width()
        .max(galley.size().x + pad.x * 2.0)
        .max(120.0);
    let size = vec2(width, galley.size().y + pad.y * 2.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let cr = CornerRadius::same(6);
    if selected {
        ui.painter()
            .rect_filled(rect, cr, theme.accent.with_alpha(34));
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
    ui.painter().galley(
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
    let track = egui::Rect::from_center_size(pos2(rect.right() - 24.0, rect.center().y), vec2(40.0, 22.0));
    ui.painter().text(
        pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        theme.text.c(),
    );
    let fill = if *on {
        theme.accent.with_alpha(210)
    } else {
        theme.text.with_alpha(28)
    };
    ui.painter().rect_filled(track, CornerRadius::same(11), fill);
    let knob_x = if *on {
        track.right() - 11.0
    } else {
        track.left() + 11.0
    };
    ui.painter().circle_filled(
        pos2(knob_x, track.center().y),
        8.5,
        theme.bg.c().gamma_multiply(1.3),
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
        Stroke::new(1.0, theme.glass_border.c()),
    );
}

/// A single-line input painted to match the glass surfaces.
///
/// The stock text edit sits on egui's own background, which reads as a hole in
/// the royal-black panels; this paints our own fill, hairline and focus ring.
/// `secret` masks the text, for an API token.
pub fn text_field(ui: &mut Ui, theme: &Theme, value: &mut String, hint: &str, secret: bool) -> Response {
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
    let corner = CornerRadius::same(8);
    ui.painter().rect_filled(
        rect,
        corner,
        theme.bg.c().gamma_multiply(1.5),
    );
    ui.painter().rect_stroke(
        rect,
        corner,
        Stroke::new(1.0, theme.glass_border.c()),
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
    let corner = CornerRadius::same(8);
    ui.painter().rect_filled(
        rect,
        corner,
        theme.bg.c().gamma_multiply(1.5),
    );
    ui.painter().rect_stroke(
        rect,
        corner,
        Stroke::new(1.0, theme.glass_border.c()),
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
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, colour);
    let size = galley.size() + vec2(12.0, 6.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let cr = CornerRadius::same(6);
    if active {
        ui.painter()
            .rect_filled(rect, cr, theme.accent.with_alpha(34));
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
pub fn stat_card(ui: &mut Ui, theme: &Theme, label: &str, value: &str, delta: Option<&str>) {
    card(ui, theme, 16.0, |ui| {
        section_label(ui, theme, label);
        ui.add_space(4.0);
        ui.label(
            RichText::new(value)
                .font(fonts::mono(24.0))
                .color(theme.text.c()),
        );
        if let Some(d) = delta {
            ui.add_space(2.0);
            ui.label(RichText::new(d).font(fonts::mono(11.0)).color(theme.good.c()));
        }
    });
}

/// Thin progress meter used by course and curriculum widgets.
pub fn progress(ui: &mut Ui, theme: &Theme, fraction: f32, height: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let f = fraction.clamp(0.0, 1.0);
    ui.painter().rect_filled(
        rect,
        CornerRadius::same((height / 2.0) as u8),
        theme.text.with_alpha(18),
    );
    if f > 0.0 {
        let filled = egui::Rect::from_min_size(rect.min, vec2(rect.width() * f, height));
        ui.painter().rect_filled(
            filled,
            CornerRadius::same((height / 2.0) as u8),
            theme.accent.with_alpha(220),
        );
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

    let readout_galley = ui.painter().layout_no_wrap(
        readout.to_owned(),
        fonts::mono(11.0),
        theme.text.c(),
    );
    let readout_w = readout_galley.size().x;

    let height = 26.0;
    let width = ui.available_width().min(420.0);
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());

    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos() {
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

    let radius = if response.hovered() || response.dragged() {
        7.0
    } else {
        6.0
    };
    p.circle_filled(
        egui::pos2(handle_x, center_y),
        radius,
        theme.accent.c(),
    );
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

    #[test]
    fn glass_gradient_meshes_are_cached_by_geometry_and_colours() {
        let rect = egui::Rect::from_min_size(pos2(10.0, 20.0), vec2(140.0, 40.0));
        let a = gradient_mesh(rect, 8.0, Color32::from_rgb(10, 20, 30), Color32::from_rgb(1, 2, 3));
        let b = gradient_mesh(rect, 8.0, Color32::from_rgb(10, 20, 30), Color32::from_rgb(1, 2, 3));
        assert!(Arc::ptr_eq(&a, &b), "same geometry should hit the mesh cache");
        let c = gradient_mesh(rect, 8.0, Color32::from_rgb(11, 20, 30), Color32::from_rgb(1, 2, 3));
        assert!(!Arc::ptr_eq(&a, &c), "colour change must rebuild");
        assert!(a.vertices.len() > 4 && !a.indices.is_empty());
    }

    #[test]
    fn themed_text_controls_allocate_their_full_box() {
        let ctx = egui::Context::default();
        let theme = Theme::royal_black();
        let mut value = "1. e4 e5".to_string();
        let mut area_rect = egui::Rect::NOTHING;
        let mut button_rect = egui::Rect::NOTHING;
        let out = ctx.run_ui(Default::default(), |ui| {
            let resp = text_area(ui, &theme, &mut value, 4, fonts::mono(11.0), 200.0);
            area_rect = resp.rect;
            let resp = text_button(
                ui,
                &theme,
                "e4",
                fonts::mono(11.0),
                theme.text.c(),
                true,
            );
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
        let theme = Theme::royal_black();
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
