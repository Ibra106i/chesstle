//! Chess piece artwork.
//!
//! The Cburnett SVGs are embedded in the binary and rasterised with resvg the
//! first time a size is needed, then kept as GPU textures. Rasterising on
//! demand matters because the board is resizable: a 45 px viewBox blown up to
//! 96 px is soft, so each size bucket gets its own crisp render.
//!
//! The SVG files are the unmodified Cburnett set.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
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
    (
        Color::White,
        Role::King,
        "wk",
        include_str!("../../assets/pieces/cburnett/wk.svg"),
    ),
    (
        Color::White,
        Role::Queen,
        "wq",
        include_str!("../../assets/pieces/cburnett/wq.svg"),
    ),
    (
        Color::White,
        Role::Rook,
        "wr",
        include_str!("../../assets/pieces/cburnett/wr.svg"),
    ),
    (
        Color::White,
        Role::Bishop,
        "wb",
        include_str!("../../assets/pieces/cburnett/wb.svg"),
    ),
    (
        Color::White,
        Role::Knight,
        "wn",
        include_str!("../../assets/pieces/cburnett/wn.svg"),
    ),
    (
        Color::White,
        Role::Pawn,
        "wp",
        include_str!("../../assets/pieces/cburnett/wp.svg"),
    ),
    (
        Color::Black,
        Role::King,
        "bk",
        include_str!("../../assets/pieces/cburnett/bk.svg"),
    ),
    (
        Color::Black,
        Role::Queen,
        "bq",
        include_str!("../../assets/pieces/cburnett/bq.svg"),
    ),
    (
        Color::Black,
        Role::Rook,
        "br",
        include_str!("../../assets/pieces/cburnett/br.svg"),
    ),
    (
        Color::Black,
        Role::Bishop,
        "bb",
        include_str!("../../assets/pieces/cburnett/bb.svg"),
    ),
    (
        Color::Black,
        Role::Knight,
        "bn",
        include_str!("../../assets/pieces/cburnett/bn.svg"),
    ),
    (
        Color::Black,
        Role::Pawn,
        "bp",
        include_str!("../../assets/pieces/cburnett/bp.svg"),
    ),
];

/// Rendered textures, keyed by piece and the pixel size they were rendered at.
pub struct PieceArt {
    textures: HashMap<(u8, u8, u32), TextureHandle>,
    /// Faint contrast halo rendered from each piece's alpha mask: dark for
    /// white pieces, light for black pieces. Drawn behind a piece when it sits
    /// on a similarly-toned square.
    halos: HashMap<(u8, u8, u32), TextureHandle>,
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
    /// One in-flight rasterisation batch. resvg runs on a worker thread so
    /// the interface never blocks while pieces are decoded or the window is
    /// resized; finished bitmaps are uploaded on the next frame.
    render_rx: Option<RenderRx>,
    render_generation: u64,
    /// Bumped whenever the texture set or its contents change, so callers can
    /// cache painted squares keyed by this revision.
    revision: u64,
    /// Bucket currently requested from the worker, to avoid respawning it
    /// every frame before the bitmaps land.
    render_requested: Option<u32>,
}

/// One batch of rasterised piece bitmaps from the worker: generation, size,
/// one image per (colour, role) slot, and the matching contrast halos.
type RenderRx = Receiver<(
    u64,
    u32,
    Vec<(u8, u8, ColorImage)>,
    Vec<(u8, u8, ColorImage)>,
)>;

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
            halos: HashMap::new(),
            step: 8,
            active_bucket: None,
            pending_bucket: None,
            sources: None,
            render_rx: None,
            render_generation: 0,
            revision: 0,
            render_requested: None,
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
        self.halos.clear();
        self.active_bucket = None;
        self.pending_bucket = None;
        self.render_rx = None;
        self.render_requested = None;
        self.render_generation = self.render_generation.wrapping_add(1);
        self.revision = self.revision.wrapping_add(1);
    }

    /// Monotonic revision of the texture contents. It changes when the source
    /// set is swapped or a render batch finishes uploading.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Upload finished piece bitmaps from the worker thread.
    fn poll_render(&mut self, ctx: &Context) {
        let Some(rx) = self.render_rx.as_ref() else {
            return;
        };
        let Ok((generation, bucket, images, halos)) = rx.try_recv() else {
            return;
        };
        self.render_rx = None;
        self.render_requested = None;
        if generation != self.render_generation {
            return;
        }
        let mut uploaded = false;
        for (colour, role, image) in images {
            let key = (colour, role, bucket);
            if self.textures.contains_key(&key) {
                continue;
            }
            crate::perf::count_texture_upload();
            let handle = ctx.load_texture(
                format!("piece-{colour}-{role}-{bucket}"),
                image,
                TextureOptions::LINEAR,
            );
            self.textures.insert(key, handle);
            uploaded = true;
        }
        for (colour, role, image) in halos {
            let key = (colour, role, bucket);
            if self.halos.contains_key(&key) {
                continue;
            }
            let handle = ctx.load_texture(
                format!("piece-halo-{colour}-{role}-{bucket}"),
                image,
                TextureOptions::LINEAR,
            );
            self.halos.insert(key, handle);
            uploaded = true;
        }
        if uploaded {
            self.revision = self.revision.wrapping_add(1);
        }
        // Switch to the freshly rendered bucket only once it is complete, so
        // resizing never flashes an empty board.
        if self.pending_bucket.is_none() || self.active_bucket.is_none() {
            self.active_bucket = Some(bucket);
        }
    }

    /// Keep the artwork in step with the board size.
    ///
    /// The first size seen is rasterised in full immediately (startup). Later
    /// sizes are held back until the size has been stable for
    /// [`RESIZE_DEBOUNCE_SECS`]; while waiting, the previous bucket keeps
    /// drawing at its original quality instead of uploading on every frame.
    /// Returns the bucket that [`texture`](Self::texture) will use.
    pub fn sync_size(&mut self, ctx: &Context, px: f32, now: f64) -> u32 {
        self.poll_render(ctx);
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

    /// Request every piece for one bucket from the rasteriser worker.
    fn prewarm_bucket(&mut self, ctx: &Context, size: u32) {
        let complete = FILES.iter().all(|(colour, role, _, _)| {
            self.textures
                .contains_key(&(colour_index(*colour), role_index(*role), size))
        });
        if complete || self.render_requested == Some(size) {
            return;
        }
        self.render_requested = Some(size);
        let sources = self.sources.clone();
        let generation = self.render_generation;
        let ctx = ctx.clone();
        let (tx, rx) = channel();
        let spawned = std::thread::Builder::new()
            .name("ct-pieces".into())
            .spawn(move || {
                let mut images = Vec::with_capacity(FILES.len());
                let mut halos = Vec::with_capacity(FILES.len());
                for (colour, role, _name, _svg) in FILES {
                    if let Some(image) = render(sources.as_ref(), colour, role, size) {
                        let halo = halo_image(&image, colour == Color::White);
                        images.push((colour_index(colour), role_index(role), image));
                        halos.push((colour_index(colour), role_index(role), halo));
                    }
                }
                let _ = tx.send((generation, size, images, halos));
                ctx.request_repaint();
            });
        if spawned.is_ok() {
            self.render_rx = Some(rx);
        } else {
            self.render_requested = None;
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
        self.poll_render(ctx);
        let size = self
            .active_bucket
            .or_else(|| self.textures.keys().next().map(|k| k.2))
            .unwrap_or_else(|| self.bucket(px));
        let key = (colour_index(colour), role_index(role), size);
        if let Some(handle) = self.textures.get(&key) {
            return Some(handle);
        }
        // While a newly requested bucket is still rasterising, draw the
        // previous bucket for the same piece rather than blinking the board.
        let colour_i = colour_index(colour);
        let role_i = role_index(role);
        self.textures
            .iter()
            .find(|(k, _)| k.0 == colour_i && k.1 == role_i)
            .map(|(_, handle)| handle)
    }

    /// The contrast halo matching [`texture`](Self::texture) for this piece.
    pub fn halo(
        &mut self,
        ctx: &Context,
        colour: Color,
        role: Role,
        px: f32,
    ) -> Option<&TextureHandle> {
        self.poll_render(ctx);
        let size = self
            .active_bucket
            .or_else(|| self.halos.keys().next().map(|k| k.2))
            .unwrap_or_else(|| self.bucket(px));
        let key = (colour_index(colour), role_index(role), size);
        if let Some(handle) = self.halos.get(&key) {
            return Some(handle);
        }
        let colour_i = colour_index(colour);
        let role_i = role_index(role);
        self.halos
            .iter()
            .find(|(k, _)| k.0 == colour_i && k.1 == role_i)
            .map(|(_, handle)| handle)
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
        let image =
            render_piece(svg, 48).ok_or_else(|| format!("{key}.svg could not be rendered"))?;
        let opaque = image.pixels().iter().filter(|p| p.a() > 0).count();
        if opaque < 64 {
            return Err(format!("{key}.svg rendered almost empty"));
        }
    }
    Ok(())
}

/// Rasterise one piece into a square RGBA image.
fn render(
    sources: Option<&PieceSources>,
    colour: Color,
    role: Role,
    size: u32,
) -> Option<ColorImage> {
    let svg = svg_for(sources, colour, role)?;
    render_piece(svg, size)
}

pub(crate) fn render_piece(svg: &str, size: u32) -> Option<ColorImage> {
    crate::ui_thread_guard!("piece rasterisation (resvg)");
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

/// Build a faint silhouette halo from a piece bitmap's alpha channel.
///
/// The alpha mask is dilated by a small radius and tinted dark for white
/// pieces (to separate them from light squares) or light for black pieces (to
/// separate them from dark squares). It is drawn behind the piece itself, so
/// only the rim beyond the artwork is visible.
fn halo_image(image: &ColorImage, light_halo: bool) -> ColorImage {
    let [w, h] = image.resolution();
    let alpha: Vec<u8> = image.pixels().iter().map(|p| p.a()).collect();
    let radius = ((w.max(h) as f32) * 0.022).round().clamp(1.0, 4.0) as usize;
    let dilate = |src: &[u8], horizontal: bool| -> Vec<u8> {
        let mut out = vec![0u8; src.len()];
        for y in 0..h {
            for x in 0..w {
                let mut best = 0u8;
                for d in 0..=radius * 2 {
                    let offset = d as isize - radius as isize;
                    let (sx, sy) = if horizontal {
                        (x as isize + offset, y as isize)
                    } else {
                        (x as isize, y as isize + offset)
                    };
                    if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                        best = best.max(src[sy as usize * w + sx as usize]);
                    }
                }
                out[y * w + x] = best;
            }
        }
        out
    };
    let horizontal = dilate(&alpha, true);
    let dilated = dilate(&horizontal, false);
    let (r, g, b) = if light_halo {
        (238u8, 238u8, 238u8)
    } else {
        (16u8, 16u8, 16u8)
    };
    let mut pixels = Vec::with_capacity(w * h);
    for a in dilated {
        // Faint rim: 55% opacity at the dilated edge.
        let out_a = (a as u16 * 140 / 255) as u8;
        let scale = |c: u8| ((c as u16 * out_a as u16) / 255) as u8;
        pixels.push(egui::Color32::from_rgba_premultiplied(
            scale(r),
            scale(g),
            scale(b),
            out_a,
        ));
    }
    ColorImage::new([w, h], pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;

    #[test]
    fn startup_prewarms_every_piece_and_resize_is_debounced() {
        let ctx = Context::default();
        let mut art = PieceArt::new();
        let first = art.sync_size(&ctx, 64.0, 10.0);
        for _ in 0..200 {
            std::thread::sleep(Duration::from_millis(5));
            art.poll_render(&ctx);
            if art.textures.len() == 12 {
                break;
            }
        }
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
        for _ in 0..200 {
            std::thread::sleep(Duration::from_millis(5));
            art.poll_render(&ctx);
            if art.textures.len() == 24 {
                break;
            }
        }
        assert_ne!(after, first);
        assert_eq!(art.textures.len(), 24);
    }

    #[test]
    fn every_piece_has_artwork_and_rasterises() {
        for (colour, role, name, svg) in FILES {
            assert!(svg.contains("<svg"), "{name}.svg is not an SVG");
            let image =
                render(None, colour, role, 48).unwrap_or_else(|| panic!("{name}.svg failed"));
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
            assert!(
                opaque > 8,
                "knight rendered nearly empty at {size} ({opaque} px)"
            );
        }
    }

    #[test]
    fn halo_dilates_the_piece_mask_and_tints_by_piece_colour() {
        let mut pixels = vec![Color32::TRANSPARENT; 16 * 16];
        pixels[8 * 16 + 8] = Color32::WHITE;
        let image = ColorImage::new([16, 16], pixels);

        let dark = halo_image(&image, false);
        let lit = dark.pixels().iter().filter(|p| p.a() > 0).count();
        assert!(lit > 1, "halo should dilate the mask, got {lit}");
        for p in dark.pixels().iter().filter(|p| p.a() > 0) {
            assert!(p.a() <= 140, "halo stays faint");
            assert!(p.r() < 30 && p.g() < 30 && p.b() < 30, "dark halo tint");
        }

        let light = halo_image(&image, true);
        for p in light.pixels().iter().filter(|p| p.a() > 0) {
            assert!(p.r() > 100 && p.g() > 100 && p.b() > 100, "light halo tint");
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
