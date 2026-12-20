//! Bespoke SVG icon set.
//!
//! Every icon is a 24 px grid drawing with one stroke weight and the same
//! round caps/joins; the SVGs are pure line art with no fills. They are
//! embedded source files in `assets/icons`, rasterised with resvg, then tinted
//! with the theme colour at draw time. The source artwork is a white mask so a
//! single texture serves every colour.
//!
//! This module also builds the pre-rendered silver chrome ring for the active
//! rail tile. A rounded-rect gradient stroke is not a native egui primitive,
//! so the ring is rasterised once into a texture and cached in egui memory.

use egui::{Color32, ColorImage, Context, Rect, TextureHandle, TextureOptions, Ui, pos2};

pub const NAMES: &[&str] = &[
    "brand",
    "route-home",
    "route-bot-ladder",
    "route-live-game",
    "route-game-review",
    "route-accounts",
    "route-insights",
    "route-puzzles",
    "route-bot-builder",
    "route-training",
    "route-settings",
    "route-theme-editor",
    "route-learn",
    "route-pathway",
    "route-course-creator",
    "route-lesson",
    "route-calibration",
    "route-review-queue",
    "route-game-catalog",
    "play",
    "swap",
    "sync",
    "arrow-right",
    "flip",
    "skip-back",
    "step-back",
    "step-forward",
    "skip-forward",
    "more",
    "flag",
    "draw",
    "download",
    "cog",
    "bulb",
    "flame",
    "check",
    "result-win",
    "result-loss",
    "result-draw",
    "list",
    "lesson-watch",
    "lesson-find",
    "lesson-quiz",
];

const SOURCES: &[(&str, &str)] = &[
    ("brand", include_str!("../../assets/icons/brand.svg")),
    (
        "route-home",
        include_str!("../../assets/icons/route-home.svg"),
    ),
    (
        "route-bot-ladder",
        include_str!("../../assets/icons/route-bot-ladder.svg"),
    ),
    (
        "route-live-game",
        include_str!("../../assets/icons/route-live-game.svg"),
    ),
    (
        "route-game-review",
        include_str!("../../assets/icons/route-game-review.svg"),
    ),
    (
        "route-accounts",
        include_str!("../../assets/icons/route-accounts.svg"),
    ),
    (
        "route-insights",
        include_str!("../../assets/icons/route-insights.svg"),
    ),
    (
        "route-puzzles",
        include_str!("../../assets/icons/route-puzzles.svg"),
    ),
    (
        "route-bot-builder",
        include_str!("../../assets/icons/route-bot-builder.svg"),
    ),
    (
        "route-training",
        include_str!("../../assets/icons/route-training.svg"),
    ),
    (
        "route-settings",
        include_str!("../../assets/icons/route-settings.svg"),
    ),
    (
        "route-theme-editor",
        include_str!("../../assets/icons/route-theme-editor.svg"),
    ),
    (
        "route-learn",
        include_str!("../../assets/icons/route-learn.svg"),
    ),
    (
        "route-pathway",
        include_str!("../../assets/icons/route-pathway.svg"),
    ),
    (
        "route-course-creator",
        include_str!("../../assets/icons/route-course-creator.svg"),
    ),
    (
        "route-lesson",
        include_str!("../../assets/icons/route-lesson.svg"),
    ),
    (
        "route-calibration",
        include_str!("../../assets/icons/route-calibration.svg"),
    ),
    (
        "route-review-queue",
        include_str!("../../assets/icons/route-review-queue.svg"),
    ),
    (
        "route-game-catalog",
        include_str!("../../assets/icons/route-game-catalog.svg"),
    ),
    ("play", include_str!("../../assets/icons/play.svg")),
    ("swap", include_str!("../../assets/icons/swap.svg")),
    ("sync", include_str!("../../assets/icons/sync.svg")),
    (
        "arrow-right",
        include_str!("../../assets/icons/arrow-right.svg"),
    ),
    ("flip", include_str!("../../assets/icons/flip.svg")),
    (
        "skip-back",
        include_str!("../../assets/icons/skip-back.svg"),
    ),
    (
        "step-back",
        include_str!("../../assets/icons/step-back.svg"),
    ),
    (
        "step-forward",
        include_str!("../../assets/icons/step-forward.svg"),
    ),
    (
        "skip-forward",
        include_str!("../../assets/icons/skip-forward.svg"),
    ),
    ("more", include_str!("../../assets/icons/more.svg")),
    ("flag", include_str!("../../assets/icons/flag.svg")),
    ("draw", include_str!("../../assets/icons/draw.svg")),
    ("download", include_str!("../../assets/icons/download.svg")),
    ("cog", include_str!("../../assets/icons/cog.svg")),
    ("bulb", include_str!("../../assets/icons/bulb.svg")),
    ("flame", include_str!("../../assets/icons/flame.svg")),
    ("check", include_str!("../../assets/icons/check.svg")),
    (
        "result-win",
        include_str!("../../assets/icons/result-win.svg"),
    ),
    (
        "result-loss",
        include_str!("../../assets/icons/result-loss.svg"),
    ),
    (
        "result-draw",
        include_str!("../../assets/icons/result-draw.svg"),
    ),
    ("list", include_str!("../../assets/icons/list.svg")),
    (
        "lesson-watch",
        include_str!("../../assets/icons/lesson-watch.svg"),
    ),
    (
        "lesson-find",
        include_str!("../../assets/icons/lesson-find.svg"),
    ),
    (
        "lesson-quiz",
        include_str!("../../assets/icons/lesson-quiz.svg"),
    ),
];

fn source(name: &str) -> Option<&'static str> {
    SOURCES.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

/// Rasterise one icon to a square RGBA image.
pub fn rasterize(name: &str, px: u32) -> Option<ColorImage> {
    let svg = source(name)?;
    let options = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_str(svg, &options, &resolvers).ok()?;
    let intrinsic = tree.size();
    let scale = px as f32 / intrinsic.width().max(intrinsic.height()).max(1.0);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some(ColorImage::from_rgba_premultiplied(
        [px as usize, px as usize],
        pixmap.data(),
    ))
}

/// Icon sizes we rasterise. Calling code asks for 16, 20, 24 or larger; the
/// texture is rendered at the smallest bucket that covers the request.
pub fn bucket(px: f32) -> u32 {
    const BUCKETS: [u32; 8] = [16, 20, 24, 32, 48, 64, 96, 144];
    BUCKETS
        .into_iter()
        .find(|b| *b as f32 >= px - 0.5)
        .unwrap_or(144)
}

fn texture(ctx: &Context, name: &str, px: u32) -> Option<TextureHandle> {
    let id = egui::Id::unique(("ct-icon-texture", name, px));
    if let Some(handle) = ctx.data_mut(|d| d.get_temp::<TextureHandle>(id)) {
        return Some(handle);
    }
    let image = rasterize(name, px)?;
    let handle = ctx.load_texture(format!("icon-{name}-{px}"), image, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
    Some(handle)
}

/// Paint an icon into an explicit rect, tinted with `colour`.
pub fn paint(ui: &Ui, name: &str, rect: Rect, colour: Color32) {
    let px = bucket(rect.width().max(rect.height()));
    if let Some(tex) = texture(ui.ctx(), name, px) {
        ui.painter().image(
            tex.id(),
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            colour,
        );
    }
}

/// Pre-render the common sizes at startup so first paint never rasterises
/// inside a frame (the developer UI-thread guard would flag resvg there).
pub fn prewarm(ctx: &Context) {
    for name in NAMES {
        for px in [16, 20, 24] {
            let _ = texture(ctx, name, px);
        }
    }
    let _ = texture(ctx, "route-live-game", 144);
    let theme = crate::theme::Theme::mono();
    for px in [46_u32, 92, 138] {
        let _ = ring_texture(ctx, &theme, px, 13.0 * px as f32 / 46.0, 1.75 * px as f32 / 46.0);
    }
}

/// Paint the silver chrome ring around the active rail tile. The texture is
/// generated once per pixel size and cached; opacity lets the tile fade in.
pub fn paint_chrome_ring(ctx: &Context, painter: &egui::Painter, theme: &crate::theme::Theme, rect: Rect, radius: f32, opacity: f32) {
    if opacity <= 0.004 {
        return;
    }
    let ppp = ctx.pixels_per_point();
    let px = (rect.width().max(rect.height()) * ppp).ceil().max(16.0) as u32;
    let radius_px = radius * ppp;
    let thickness_px = (1.75 * ppp).max(1.0);
    let Some(tex) = ring_texture(ctx, theme, px, radius_px, thickness_px) else {
        // Fallback: a plain thin silver-grey stroke if the texture is unavailable.
        painter.rect_stroke(
            rect,
            egui::CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8),
            egui::Stroke::new(1.5, theme.ring_dim.c()),
            egui::StrokeKind::Inside,
        );
        return;
    };
    let tint = Color32::from_white_alpha((opacity.clamp(0.0, 1.0) * 255.0).round() as u8);
    painter.image(
        tex.id(),
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        tint,
    );
}

fn ring_texture(
    ctx: &Context,
    theme: &crate::theme::Theme,
    px: u32,
    radius_px: f32,
    thickness_px: f32,
) -> Option<TextureHandle> {
    let ppp = ctx.pixels_per_point();
    let id = egui::Id::unique((
        "chrome-ring",
        px,
        (radius_px * 100.0).round() as u32,
        (thickness_px * 100.0).round() as u32,
        (ppp * 100.0).round() as u32,
        theme.ring_bright.0,
        theme.ring_dim.0,
    ));
    if let Some(handle) = ctx.data_mut(|d| d.get_temp::<TextureHandle>(id)) {
        return Some(handle);
    }
    let image = ring_image(px, radius_px, thickness_px, theme);
    let handle = ctx.load_texture(format!("chrome-ring-{px}"), image, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
    Some(handle)
}

/// Rasterise a 1.75 px rounded-rectangle ring with a static polished-silver
/// gradient: bright near the top-left and bottom-right corners, dimmer at the
/// other two corners. Alpha is antialiased with a rounded-box SDF.
fn ring_image(
    px: u32,
    radius_px: f32,
    thickness_px: f32,
    theme: &crate::theme::Theme,
) -> ColorImage {
    let n = px.max(8) as usize;
    let half = n as f32 * 0.5 - 1.0;
    let outer_r = (radius_px - 1.0).max(0.0);
    let inner_half = (half - thickness_px).max(0.5);
    let inner_r = (outer_r - thickness_px).max(0.0);
    let mut pixels = vec![Color32::TRANSPARENT; n * n];
    for y in 0..n {
        for x in 0..n {
            let p = pos2(x as f32 + 0.5 - n as f32 * 0.5, y as f32 + 0.5 - n as f32 * 0.5);
            let sd_outer = rounded_box_sd(p, half, outer_r);
            let cover_outer = (0.5 - sd_outer).clamp(0.0, 1.0);
            if cover_outer <= 0.0 {
                continue;
            }
            let sd_inner = rounded_box_sd(p, inner_half, inner_r);
            let cover_inner = (0.5 + sd_inner).clamp(0.0, 1.0);
            let alpha = (cover_outer * cover_inner * 255.0).round() as u8;
            if alpha == 0 {
                continue;
            }
            let nx = x as f32 / (n - 1) as f32;
            let ny = y as f32 / (n - 1) as f32;
            // Main diagonal runs TL(0,0) -> BR(1,1): brightest at both ends
            // and dimmest across the middle.
            let f = (std::f32::consts::PI * (nx + ny)).cos().abs();
            let silver = theme.ring_dim.mix(theme.ring_bright, 0.35 + 0.65 * f);
            pixels[y * n + x] = Color32::from_rgba_unmultiplied(silver.0[0], silver.0[1], silver.0[2], alpha);
        }
    }
    ColorImage::new([n, n], pixels)
}

/// Signed distance to a rounded box centred at the origin; negative inside.
fn rounded_box_sd(p: egui::Pos2, half: f32, radius: f32) -> f32 {
    let q = pos2(p.x.abs() - (half - radius), p.y.abs() - (half - radius));
    let outside = egui::vec2(q.x.max(0.0), q.y.max(0.0)).length();
    let inside = q.x.max(q.y).min(0.0);
    outside + inside - radius
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_source_exists_and_renders_at_16_20_24_px() {
        assert_eq!(NAMES.len(), SOURCES.len());
        for name in NAMES {
            assert!(source(name).is_some(), "missing source for {name}");
            for px in [16, 20, 24] {
                let image =
                    rasterize(name, px).unwrap_or_else(|| panic!("{name} at {px}px failed"));
                assert_eq!(image.resolution(), [px as usize, px as usize]);
                let covered = image.pixels().iter().filter(|p| p.a() > 0).count();
                assert!(
                    covered >= 8,
                    "{name} at {px}px rendered almost empty ({covered} pixels)"
                );
            }
        }
    }
}
