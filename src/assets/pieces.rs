//! Chess piece artwork.
//!
//! The Cburnett SVGs are embedded in the binary and rasterised with resvg the
//! first time a size is needed, then kept as GPU textures. Rasterising on
//! demand matters because the board is resizable: a 45 px viewBox blown up to
//! 96 px is soft, so each size bucket gets its own crisp render.
//!
//! The SVG files are the unmodified Cburnett set.

use std::collections::HashMap;

use std::time::Duration;

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use shakmaty::{Color, Role};

/// The twelve two-letter keys a piece set uses, in board-file order.
pub const KEYS: [&str; 12] = [
    "wk", "wq", "wr", "wb", "wn", "wp", "bk", "bq", "br", "bb", "bn", "bp",
];

/// An imported set: SVG source keyed by the same two-letter code.
pub type PieceSources = HashMap<String, String>;

/// Source artwork, embedded so a release binary has no external asset paths.
const FILES: [(Color, Role, &str, &str); 12] = [
    (Color::White, Role::King, "wk", include_str!("../../assets/pieces/cburnett/wk.svg")),
    (Color::White, Role::Queen, "wq", include_str!("../../assets/pieces/cburnett/wq.svg")),
    (Color::White, Role::Rook, "wr", include_str!("../../assets/pieces/cburnett/wr.svg")),
    (Color::White, Role::Bishop, "wb", include_str!("../../assets/pieces/cburnett/wb.svg")),
    (Color::White, Role::Knight, "wn", include_str!("../../assets/pieces/cburnett/wn.svg")),
    (Color::White, Role::Pawn, "wp", include_str!("../../assets/pieces/cburnett/wp.svg")),
    (Color::Black, Role::King, "bk", include_str!("../../assets/pieces/cburnett/bk.svg")),
    (Color::Black, Role::Queen, "bq", include_str!("../../assets/pieces/cburnett/bq.svg")),
    (Color::Black, Role::Rook, "br", include_str!("../../assets/pieces/cburnett/br.svg")),
    (Color::Black, Role::Bishop, "bb", include_str!("../../assets/pieces/cburnett/bb.svg")),
    (Color::Black, Role::Knight, "bn", include_str!("../../assets/pieces/cburnett/bn.svg")),
    (Color::Black, Role::Pawn, "bp", include_str!("../../assets/pieces/cburnett/bp.svg")),
];

/// Rendered textures, keyed by piece and the pixel size they were rendered at.
pub struct PieceArt {
    textures: HashMap<(u8, u8, u32), TextureHandle>,
    /// Sizes are rounded up to this grid so resizing the window does not
    /// rasterise a new texture for every intermediate pixel width.
    step: u32,
    /// The size bucket currently drawn. During a resize the old bucket stays
    /// active until the new size has been stable for the debounce window, so
    /// dragging a window edge never rasterises a burst of intermediate sizes.
    active_bucket: Option<u32>,
    /// New bucket waiting for the resize to settle, with the time first seen.
    pending_bucket: Option<(u32, f64)>,
    /// An imported set, or `None` for the embedded Cburnett artwork.
    sources: Option<PieceSources>,
}

/// How long the board size must stay unchanged before the next bucket is
/// rasterised.
pub const RESIZE_DEBOUNCE_SECS: f64 = 0.12;

impl Default for PieceArt {
    fn default() -> Self {
        Self::new()
    }
}

impl PieceArt {
    pub fn new() -> Self {
        Self {
            textures: HashMap::new(),
            step: 8,
            active_bucket: None,
            pending_bucket: None,
            sources: None,
        }
    }

    /// Swap the artwork source. Cached textures are dropped, because a
    /// texture rendered from the old set would otherwise keep being drawn.
    pub fn set_sources(&mut self, sources: Option<PieceSources>) {
        if self.sources == sources {
            return;
        }
        self.sources = sources;
        self.textures.clear();
        self.active_bucket = None;
        self.pending_bucket = None;
    }

    /// Keep the artwork in step with the board size.
    ///
    /// The first size seen is rasterised in full immediately (startup). Later
    /// sizes are held back until the size has been stable for
    /// [`RESIZE_DEBOUNCE_SECS`]; while waiting, the previous bucket keeps
    /// drawing at its original quality instead of uploading on every frame.
    /// Returns the bucket that [`texture`](Self::texture) will use.
    pub fn sync_size(&mut self, ctx: &Context, px: f32, now: f64) -> u32 {
        let desired = self.bucket(px);
        let Some(active) = self.active_bucket else {
            self.prewarm_bucket(ctx, desired);
            self.active_bucket = Some(desired);
            self.pending_bucket = None;
            return desired;
        };
        if desired == active {
            self.pending_bucket = None;
            return active;
        }
        let since = match self.pending_bucket {
            Some((bucket, since)) if bucket == desired => since,
            _ => now,
        };
        if now - since >= RESIZE_DEBOUNCE_SECS {
            self.prewarm_bucket(ctx, desired);
            self.active_bucket = Some(desired);
            self.pending_bucket = None;
            desired
        } else {
            self.pending_bucket = Some((desired, since));
            ctx.request_repaint_after(Duration::from_secs_f64(
                (RESIZE_DEBOUNCE_SECS - (now - since)).max(0.0),
            ));
            active
        }
    }

    /// Rasterise every piece for one bucket in one pass.
    fn prewarm_bucket(&mut self, ctx: &Context, size: u32) {
        for (colour, role, _name, _svg) in FILES {
            let key = (colour_index(colour), role_index(role), size);
            if self.textures.contains_key(&key) {
                continue;
            }
            let Some(image) = render(self.sources.as_ref(), colour, role, size) else {
                continue;
            };
            crate::perf::count_texture_upload();
            let handle = ctx.load_texture(
                format!("piece-{}-{}-{size}", key.0, key.1),
                image,
                TextureOptions::LINEAR,
            );
            self.textures.insert(key, handle);
        }
    }


    /// The texture for a piece at (at least) `px` device pixels per square.
    ///
    /// The returned handle stays owned by the cache; callers only draw it.
    pub fn texture(
        &mut self,
        ctx: &Context,
        colour: Color,
        role: Role,
        px: f32,
    ) -> Option<&TextureHandle> {
        let size = self.active_bucket.unwrap_or_else(|| self.bucket(px));
        let key = (colour_index(colour), role_index(role), size);
        if !self.textures.contains_key(&key) {
            let image = render(self.sources.as_ref(), colour, role, size)?;
            crate::perf::count_texture_upload();
            let handle = ctx.load_texture(
                format!("piece-{}-{}-{size}", key.0, key.1),
                image,
                TextureOptions::LINEAR,
            );
            self.textures.insert(key, handle);
        }
        self.textures.get(&key)
    }

    fn bucket(&self, px: f32) -> u32 {
        let clamped = px.clamp(16.0, 192.0);
        ((clamped / self.step as f32).ceil() * self.step as f32) as u32
    }

}

fn colour_index(colour: Color) -> u8 {
    match colour {
        Color::White => 0,
        Color::Black => 1,
    }
}

fn role_index(role: Role) -> u8 {
    match role {
        Role::Pawn => 0,
        Role::Knight => 1,
        Role::Bishop => 2,
        Role::Rook => 3,
        Role::Queen => 4,
        Role::King => 5,
    }
}

fn svg_for(sources: Option<&PieceSources>, colour: Color, role: Role) -> Option<&str> {
    if let Some(sources) = sources {
        let key = FILES
            .iter()
            .find(|(c, r, _, _)| *c == colour && *r == role)
            .map(|(_, _, key, _)| *key)?;
        return sources.get(key).map(String::as_str);
    }
    FILES
        .iter()
        .find(|(c, r, _, _)| *c == colour && *r == role)
        .map(|(_, _, _, svg)| *svg)
}

/// Check that an imported set has all twelve pieces and that each one
/// rasterises with visible pixels. Returns the first problem found.
pub fn validate_sources(sources: &PieceSources) -> Result<(), String> {
    for key in KEYS {
        let svg = sources
            .get(key)
            .ok_or_else(|| format!("{key}.svg is missing from the set"))?;
        if !svg.contains("<svg") {
            return Err(format!("{key}.svg is not an SVG file"));
        }
        let image = render_piece(svg, 48)
            .ok_or_else(|| format!("{key}.svg could not be rendered"))?;
        let opaque = image.pixels().iter().filter(|p| p.a() > 0).count();
        if opaque < 64 {
            return Err(format!("{key}.svg rendered almost empty"));
        }
    }
    Ok(())
}

/// Rasterise one piece into a square RGBA image.
fn render(sources: Option<&PieceSources>, colour: Color, role: Role, size: u32) -> Option<ColorImage> {
    let svg = svg_for(sources, colour, role)?;
    render_piece(svg, size)
}

fn render_piece(svg: &str, size: u32) -> Option<ColorImage> {
    let options = resvg::usvg::Options::default();
    // `Resolvers::default()` has no font resolver and no external image
    // resolver, so the embedded artwork cannot pull anything off disk.
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_str(svg, &options, &resolvers).ok()?;
    let intrinsic = tree.size();
    let scale = size as f32 / intrinsic.width().max(intrinsic.height()).max(1.0);

    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );

    Some(ColorImage::from_rgba_premultiplied(
        [size as usize, size as usize],
        pixmap.data(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_prewarms_every_piece_and_resize_is_debounced() {
        let ctx = Context::default();
        let mut art = PieceArt::new();
        let first = art.sync_size(&ctx, 64.0, 10.0);
        assert_eq!(art.textures.len(), 12, "startup should prewarm all pieces");
        assert!(art.textures.keys().all(|k| k.2 == first));
        // A new size in the same moment keeps the old bucket and schedules a
        // repaint instead of rasterising immediately.
        let during = art.sync_size(&ctx, 96.0, 10.02);
        assert_eq!(during, first);
        assert_eq!(art.textures.len(), 12);
        let during = art.sync_size(&ctx, 92.0, 10.05);
        assert_eq!(during, first);
        // Once the size has been stable past the debounce the new bucket is
        // rasterised in one pass.
        let after = art.sync_size(&ctx, 96.0, 10.05 + RESIZE_DEBOUNCE_SECS);
        assert_ne!(after, first);
        assert_eq!(art.textures.len(), 24);
    }

    #[test]
    fn every_piece_has_artwork_and_rasterises() {
        for (colour, role, name, svg) in FILES {
            assert!(svg.contains("<svg"), "{name}.svg is not an SVG");
            let image = render(None, colour, role, 48).unwrap_or_else(|| panic!("{name}.svg failed"));
            assert_eq!(image.resolution(), [48, 48]);
            let pixels = image.pixels();
            let opaque = pixels.iter().filter(|p| p.a() > 0).count();
            assert!(
                opaque > pixels.len() / 10,
                "{name}.svg rendered almost empty ({opaque} pixels)"
            );
        }
    }

    #[test]
    fn every_bucket_size_rasterises() {
        for size in (16..=192).step_by(8) {
            let image = render(None, Color::White, Role::Knight, size)
                .unwrap_or_else(|| panic!("knight failed at {size}"));
            assert_eq!(image.resolution(), [size as usize; 2]);
            let opaque = image.pixels().iter().filter(|p| p.a() > 0).count();
            assert!(opaque > 8, "knight rendered nearly empty at {size} ({opaque} px)");
        }
    }

    #[test]
    fn size_buckets_snap_and_clamp() {
        let art = PieceArt::new();
        assert_eq!(art.bucket(40.0), 40);
        assert_eq!(art.bucket(41.0), 48);
        assert_eq!(art.bucket(4.0), 16);
        assert_eq!(art.bucket(1000.0), 192);
    }
}
