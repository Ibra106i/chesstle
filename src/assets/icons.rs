//! Bespoke SVG icon set.
//!
//! Every icon is a 24 px grid drawing with one stroke weight (1.75) and the
//! same round caps/joins; duotone accents use a single low-opacity fill. The
//! SVGs are embedded source files in `assets/icons` and rasterised with resvg,
//! then tinted with the active theme colour at draw time. The source artwork
//! is a white mask so a single texture serves every theme colour.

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
