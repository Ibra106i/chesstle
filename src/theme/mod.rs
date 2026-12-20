//! Single monochrome design-token system.
//!
//! Every colour, radius and stroke the application paints comes from
//! [`Theme`]. There is one shipped theme: a near-black diagonal gradient with
//! a very faint static light streak, dark hairline-bordered surfaces, a soft
//! white primary action and a muted grey board. No accents, presets or skins.

use egui::Color32;

/// RGBA colour stored as bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }

    pub const fn from_rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a])
    }

    pub fn to_hex(self) -> String {
        let [r, g, b, a] = self.0;
        if a == 255 {
            format!("#{r:02X}{g:02X}{b:02X}")
        } else {
            format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
        }
    }

    pub fn c(self) -> Color32 {
        let [r, g, b, a] = self.0;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }

    /// Linear blend between two token colours, alpha ignored (both opaque).
    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let blend = |a: u8, b: u8| -> u8 {
            (a as f32 + (b as f32 - a as f32) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self([
            blend(self.0[0], other.0[0]),
            blend(self.0[1], other.0[1]),
            blend(self.0[2], other.0[2]),
            blend(self.0[3], other.0[3]),
        ])
    }

    /// Same colour with a different alpha.
    pub fn with_alpha(self, a: u8) -> Color32 {
        let [r, g, b, _] = self.0;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }

    /// True for pure white and any near-white triple (all channels >= 240).
    #[cfg(test)]
    pub fn is_near_white(self) -> bool {
        self.0[0] >= 240 && self.0[1] >= 240 && self.0[2] >= 240
    }
}

/// Monochrome shades for the ten move classifications, in the order of
/// `Classification::ALL`. Kept here so badges, move lists and charts all read
/// the same neutral palette.
pub const CLASS_SHADES: [u8; 10] = [0xF2, 0xDC, 0xE6, 0xC6, 0xB4, 0x9C, 0xCE, 0xD6, 0xA8, 0x88];

/// Floating left rail: 68 px container, inset 8 px from the window edge. The
/// slot is what the content layout reserves; the container floats inside it.
pub const RAIL_W: f32 = 68.0;
pub const RAIL_INSET: f32 = 8.0;
pub const RAIL_SLOT_W: f32 = RAIL_W + 2.0 * RAIL_INSET;
/// Active rail tile and its corner radius (spec: 44–48 px, radius 12–14).
pub const RAIL_TILE: f32 = 46.0;

/// Side drawer opened by the rail's three-dots button. Every spacing value
/// used by the drawer lives here so the rail and drawer stay in one rhythm.
pub const DRAWER_W: f32 = 268.0;
/// Gap between the rail's right edge and the drawer (matches the rail inset,
/// so the drawer starts where the rail's layout slot ends).
pub const DRAWER_GAP: f32 = RAIL_INSET;
/// Inner padding of the drawer panel around its scroll viewport.
pub const DRAWER_PAD_X: f32 = 10.0;
pub const DRAWER_PAD_Y: f32 = 12.0;
/// Navigation row height and the horizontal padding inside each row.
pub const DRAWER_ROW_H: f32 = 40.0;
pub const DRAWER_ROW_PAD_X: f32 = 12.0;
/// Vertical gap between consecutive rows in a section.
pub const DRAWER_ROW_GAP: f32 = 2.0;
/// Row corner radius on the 0/2/4/6/8 scale.
pub const DRAWER_ROW_RADIUS: f32 = 8.0;
/// Height of a section header row.
pub const DRAWER_HEADER_H: f32 = 24.0;
/// Gap between one section's last row and the next section header.
pub const DRAWER_SECTION_GAP: f32 = 18.0;
/// Padding below the final row so it can scroll fully clear of the edge.
pub const DRAWER_SCROLL_BOTTOM: f32 = 16.0;
/// Scrollbar geometry and minimum handle size.
pub const DRAWER_SCROLLBAR_W: f32 = 5.0;
pub const DRAWER_SCROLLBAR_THIN_W: f32 = 3.0;
pub const DRAWER_SCROLLBAR_MIN_H: f32 = 28.0;
/// Active-entry left marker.
pub const DRAWER_MARKER_W: f32 = 3.0;
pub const DRAWER_MARKER_H: f32 = 18.0;
pub const DRAWER_MARKER_INSET: f32 = 4.0;
/// Drawer slide distance and animation durations (open 180 ms, close 140 ms).
pub const DRAWER_SLIDE: f32 = 24.0;
pub const DRAWER_OPEN_S: f32 = 0.18;
pub const DRAWER_CLOSE_S: f32 = 0.14;
/// Breathing room between the open drawer and the page content it makes room
/// for, so the page header is never covered.
pub const DRAWER_CONTENT_GAP: f32 = 20.0;

/// Live game layout: board-dominant column with 48 px player strips above and
/// below, 12 px gaps, 24 px between column and side panel, and a flexible side
/// panel sized at 28% of the window clamped to 320–460 px.
pub const LIVE_MARGIN_Y: f32 = 12.0;
pub const LIVE_GAP: f32 = 24.0;
pub const LIVE_STRIP_H: f32 = 48.0;
pub const LIVE_STRIP_GAP: f32 = 12.0;
/// Player-strip typography and spacing. The two-line text block is
/// 20 + 2 + 16 = 38 px tall, centered inside the 48 px strip with 5 px above
/// and below, and sits 10 px right of the 36 px avatar.
pub const LIVE_STRIP_NAME_SIZE: f32 = 15.0;
pub const LIVE_STRIP_NAME_LINE_H: f32 = 20.0;
pub const LIVE_STRIP_SUB_SIZE: f32 = 12.0;
pub const LIVE_STRIP_SUB_LINE_H: f32 = 16.0;
/// Vertical gap between the player's name and the rating / strength line.
pub const LIVE_STRIP_LINE_GAP: f32 = 2.0;
pub const LIVE_STRIP_AVATAR_GAP: f32 = 10.0;
pub const LIVE_PANEL_PCT: f32 = 28.0;
pub const LIVE_PANEL_MIN: f32 = 320.0;
pub const LIVE_PANEL_MAX: f32 = 460.0;
pub const LIVE_PANEL_COLLAPSED: f32 = 56.0;
pub const LIVE_BOARD_STEP: f32 = 8.0;
pub const LIVE_AVATAR_PX: f32 = 36.0;
pub const LIVE_CLOCK_W: f32 = 104.0;
pub const LIVE_CLOCK_FONT: f32 = 23.0;
pub const LIVE_COORD_FONT: f32 = 11.5;
pub const LIVE_PANEL_PAD: f32 = 16.0;
pub const LIVE_ACTION_ROW_H: f32 = 44.0;
pub const LIVE_STATUS_H: f32 = 30.0;
pub const LIVE_MOVE_ROW_H: f32 = 26.0;

/// Game Review side panel: one hairline-divided container the same height as
/// the live board column, mirroring the live panel rhythm.
pub const REVIEW_GRAPH_H: f32 = 96.0;
pub const REVIEW_GRAPH_PAD_X: f32 = 10.0;
pub const REVIEW_GRAPH_PAD_Y: f32 = 8.0;
pub const REVIEW_ACC_NUM_SIZE: f32 = 34.0;
pub const REVIEW_ACC_NAME_SIZE: f32 = 11.5;
pub const REVIEW_HEADER_SIZE: f32 = 11.0;
pub const REVIEW_EVAL_SIZE: f32 = 14.0;
pub const REVIEW_SECTION_GAP: f32 = 12.0;
pub const REVIEW_CTRL_ROW_H: f32 = 44.0;
pub const REVIEW_MOVE_ROW_H: f32 = 26.0;
pub const REVIEW_MOVE_ROW_GAP: f32 = 2.0;
pub const REVIEW_QUALITY_HEADER_H: f32 = 14.0;
pub const REVIEW_QUALITY_ROW_H: f32 = 15.5;
pub const REVIEW_MOVE_NUM_W: f32 = 30.0;
pub const REVIEW_MOVE_CELL_PAD: f32 = 5.0;
pub const REVIEW_MOVE_BADGE: f32 = 14.0;
pub const REVIEW_CTRL_GAP: f32 = 4.0;
/// Shared right-side drawer sheet padding and header spacing.
pub const DRAWER_SHEET_PAD: f32 = 18.0;
pub const DRAWER_SHEET_HEADER_GAP: f32 = 10.0;
/// Default sound level (40%) and the longest allowed sound duration.
pub const SOUND_DEFAULT_VOLUME: f32 = 0.4;
pub const SOUND_MAX_MS: u32 = 250;
/// Appearance list row height (56–64 px) and preview tile.
pub const APPEARANCE_ROW_H: f32 = 60.0;
pub const APPEARANCE_TILE: f32 = 44.0;
pub const APPEARANCE_DRAWER_W: f32 = 360.0;
/// Sentinel board id for the monochrome theme's own square colours.
pub const APPEARANCE_DEFAULT_BOARD: &str = "mono";
/// Piece set id that uses the bundled/imported artwork.
pub const APPEARANCE_DEFAULT_PIECE: &str = "cburnett";

/// Side panel width: 28% of the window clamped to 320–460 px.
pub fn live_panel_width(window_w: f32) -> f32 {
    (window_w * LIVE_PANEL_PCT / 100.0).clamp(LIVE_PANEL_MIN, LIVE_PANEL_MAX)
}

/// The single board-size function for every full-size board in the app.
///
/// Sized from the window height first (two 48 px player strips, two 12 px
/// gaps and two 12 px margins), rounded down to an 8 px step. If the full
/// side panel would make the board smaller than that, the panel collapses to
/// icons so the board keeps its full size; only when even an icon panel
/// cannot fit does the board shrink.
pub fn board_side(window_w: f32, window_h: f32) -> f32 {
    let vertical =
        (window_h - 2.0 * LIVE_STRIP_H - 2.0 * LIVE_STRIP_GAP - 2.0 * LIVE_MARGIN_Y).max(0.0);
    let target = (vertical / LIVE_BOARD_STEP).floor() * LIVE_BOARD_STEP;
    let panel = live_panel_width(window_w);
    let room_full = window_w - RAIL_SLOT_W - panel - 2.0 * LIVE_GAP;
    if room_full >= target {
        return target;
    }
    let room_collapsed = window_w - RAIL_SLOT_W - LIVE_PANEL_COLLAPSED - 2.0 * LIVE_GAP;
    let board = room_collapsed.min(target).max(0.0);
    (board / LIVE_BOARD_STEP).floor() * LIVE_BOARD_STEP
}

/// The same shared [`board_side`], capped to the room a card layout gives it.
///
/// Screens with their own multi-column card layout call this rather than
/// inventing a fourth clamp; the result stays on the same 8 px step.
pub fn fit_board_side(window_w: f32, window_h: f32, max_w: f32, max_h: f32) -> f32 {
    let target = board_side(window_w, window_h);
    let cap = max_w.min(max_h).max(0.0);
    let side = target.min(cap);
    (side / LIVE_BOARD_STEP).floor() * LIVE_BOARD_STEP
}

/// Resolve the full-bleed game geometry for a window: the shared
/// [`board_side`] plus the side-panel width and whether it collapses.
/// Returns `(board_side, panel_width, panel_collapsed)`.
pub fn live_layout(window_w: f32, window_h: f32) -> (f32, f32, bool) {
    let board = board_side(window_w, window_h);
    let panel = live_panel_width(window_w);
    let vertical =
        (window_h - 2.0 * LIVE_STRIP_H - 2.0 * LIVE_STRIP_GAP - 2.0 * LIVE_MARGIN_Y).max(0.0);
    let target = (vertical / LIVE_BOARD_STEP).floor() * LIVE_BOARD_STEP;
    let room_full = window_w - RAIL_SLOT_W - panel - 2.0 * LIVE_GAP;
    if room_full >= target {
        (board, panel, false)
    } else {
        (board, LIVE_PANEL_COLLAPSED, true)
    }
}

/// The one and only Chesstle theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    /// Primary background and the far end of the static background gradient.
    pub bg: Rgba,
    pub bg_to: Rgba,
    /// The three dark-grey surface levels.
    pub surface: Rgba,
    pub surface_2: Rgba,
    pub surface_3: Rgba,
    /// Hairline borders on surfaces and controls.
    pub border: Rgba,
    /// Secondary button fill and its 1 px outline (normal and hover).
    pub secondary: Rgba,
    pub secondary_border: Rgba,
    pub secondary_border_hover: Rgba,
    /// 1 px top-edge highlight allowed on raised surfaces and the rail.
    pub top_highlight: Rgba,
    /// Static silvery liquid sheen: soft silver sweep and brighter specular
    /// ribbon painted over the black canvas.
    pub streak: Rgba,
    pub sheen_bright: Rgba,
    /// Soft-white active/selected/primary token.
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub accent_highlight: Rgba,
    pub accent_deep: Rgba,
    pub text: Rgba,
    pub text_dim: Rgba,
    /// Muted grey board squares and translucent monochrome highlights.
    pub board_light: Rgba,
    pub board_dark: Rgba,
    pub highlight: Rgba,
    pub highlight_selected: Rgba,
    /// Polished-silver chrome ring around the active rail tile.
    pub ring_bright: Rgba,
    pub ring_dim: Rgba,
    /// Neutral status shades (no saturated accents).
    pub good: Rgba,
    pub warn: Rgba,
    pub bad: Rgba,
    /// Monochrome classification shades.
    pub class: [Rgba; 10],
    /// Panel and control corner radius in points.
    pub radius: f32,
    /// Rail container and active-tile corner radii.
    pub rail_radius: f32,
    pub tile_radius: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Self::mono()
    }
}

impl Theme {
    pub fn mono() -> Self {
        let grey = |v: u8| Rgba::rgb(v, v, v);
        Self {
            name: "Monochrome".into(),
            bg: Rgba::rgb(0x04, 0x04, 0x05),
            bg_to: Rgba::rgb(0x0D, 0x0E, 0x11),
            surface: Rgba::rgb(0x13, 0x14, 0x16),
            surface_2: Rgba::rgb(0x1A, 0x1B, 0x1E),
            surface_3: Rgba::rgb(0x22, 0x23, 0x27),
            border: Rgba::rgb(0x2C, 0x2D, 0x31),
            secondary: Rgba::rgb(0x14, 0x15, 0x17),
            secondary_border: Rgba::rgb(0x3A, 0x3B, 0x40),
            secondary_border_hover: Rgba::rgb(0x6A, 0x6B, 0x70),
            top_highlight: Rgba::from_rgba(255, 255, 255, 20),
            streak: Rgba::from_rgba(214, 218, 226, 30),
            sheen_bright: Rgba::from_rgba(240, 243, 248, 48),
            accent: grey(0xE6),
            accent_hover: grey(0xCF),
            accent_highlight: grey(0xF2),
            accent_deep: grey(0xB8),
            text: grey(0xE6),
            text_dim: Rgba::rgb(0x8A, 0x8B, 0x90),
            board_light: Rgba::rgb(0xB9, 0xBB, 0xC0),
            board_dark: Rgba::rgb(0x5B, 0x5D, 0x63),
            highlight: Rgba::from_rgba(0xE6, 0xE6, 0xE6, 42),
            highlight_selected: Rgba::from_rgba(0xE6, 0xE6, 0xE6, 78),
            ring_bright: grey(0xFF),
            ring_dim: grey(0xB8),
            good: grey(0xBA),
            warn: grey(0xCC),
            bad: grey(0xE0),
            class: [
                grey(CLASS_SHADES[0]),
                grey(CLASS_SHADES[1]),
                grey(CLASS_SHADES[2]),
                grey(CLASS_SHADES[3]),
                grey(CLASS_SHADES[4]),
                grey(CLASS_SHADES[5]),
                grey(CLASS_SHADES[6]),
                grey(CLASS_SHADES[7]),
                grey(CLASS_SHADES[8]),
                grey(CLASS_SHADES[9]),
            ],
            radius: 14.0,
            rail_radius: 22.0,
            tile_radius: 13.0,
        }
    }

    /// Dark text/icons on the soft-white primary button.
    pub fn on_accent(&self) -> Color32 {
        Color32::from_rgb(0x11, 0x11, 0x11)
    }

    /// Paint the background: a deep black diagonal with a silvery liquid
    /// sheen whose ribbons and bloom drift toward the cursor. The cursor
    /// position is eased in egui memory (~140 ms response) so the sheen glides
    /// instead of snapping, and the gradient itself stays fixed. Constant-size
    /// meshes only: no texture, blur or per-pixel work.
    pub fn paint_background(&self, ctx: &egui::Context, painter: &egui::Painter, rect: egui::Rect) {
        let mid = self.bg.mix(self.bg_to, 0.5);
        let mut mesh = egui::Mesh::default();
        // TL is the near-black end, BR the dark end; TR and BL are the
        // midpoint, which makes the bilinear interpolation run diagonally.
        mesh.colored_vertex(rect.left_top(), self.bg.c());
        mesh.colored_vertex(rect.right_top(), mid.c());
        mesh.colored_vertex(rect.left_bottom(), mid.c());
        mesh.colored_vertex(rect.right_bottom(), self.bg_to.c());
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 1, 3);
        painter.add(egui::Shape::mesh(mesh));

        // Cursor influence, normalised to [-1, 1] around the window centre.
        let (cursor, settled) = self.cursor_influence(ctx, rect);
        let cx = cursor.x.clamp(-1.0, 1.0);
        let cy = cursor.y.clamp(-1.0, 1.0);

        // Liquid silver: broad soft sweep, a soft counter-sweep lower right,
        // and a narrow bright specular ribbon riding the main diagonal. The
        // specular ribbon leans toward the pointer and brightens as it nears.
        let angle = 32.0_f32.to_radians();
        let dir = egui::vec2(angle.cos(), angle.sin());
        let perp = egui::vec2(-angle.sin(), angle.cos());
        let centre = rect.center();
        let half_len = rect.size().length();
        let height = rect.height();
        let width = rect.width().max(1.0);
        let reach = (cy * 0.65 + cx * 0.35).clamp(-1.0, 1.0);
        let paint_band = |offset: f32, half_width: f32, colour: Rgba, peak: f32, falloff: f32| {
            let peak_alpha = colour.0[3] as f32 * peak;
            let mut band = egui::Mesh::default();
            const STEPS: usize = 10;
            let mut prev: Option<u32> = None;
            for i in 0..=STEPS {
                let t = -1.0 + 2.0 * i as f32 / STEPS as f32;
                let off = offset + t * half_width;
                let fall = (-falloff * t * t).exp();
                let col = colour.with_alpha((peak_alpha * fall).round().clamp(0.0, 255.0) as u8);
                let a = band.vertices.len() as u32;
                band.colored_vertex(centre + dir * half_len + perp * off, col);
                let b = band.vertices.len() as u32;
                band.colored_vertex(centre - dir * half_len + perp * off, col);
                if let Some(p) = prev {
                    band.add_triangle(p, a, p + 1);
                    band.add_triangle(p + 1, a, b);
                }
                prev = Some(a);
            }
            painter.add(egui::Shape::mesh(band));
        };
        let shift = reach * height * 0.16;
        // Narrow, tightly-fallen silver sweeps: black stays dominant and the
        // silver reads as glossy liquid ribbons rather than a grey wash.
        paint_band(
            -height * 0.10 + shift * 0.45,
            (width * 0.16).max(110.0),
            self.streak,
            0.72,
            4.6,
        );
        // Brighter narrow specular ribbon riding the diagonal, leaning toward
        // the pointer.
        paint_band(
            -height * 0.20 + shift,
            (width * 0.048).max(32.0),
            self.sheen_bright,
            1.0,
            4.2,
        );
        // Faint counter-ribbon on the other side, drifting opposite so the
        // sheen reads as layered liquid.
        paint_band(
            height * 0.20 - shift * 0.55,
            (width * 0.05).max(34.0),
            self.streak,
            0.5,
            4.8,
        );
        // A hair-thin secondary gleam just below the main ribbon.
        paint_band(
            -height * 0.275 + shift * 0.8,
            (width * 0.016).max(12.0),
            self.sheen_bright,
            0.62,
            5.0,
        );

        // Soft silver bloom that sits at the top-left by default and follows
        // the cursor, like light on mercury.
        let home = egui::pos2(
            rect.left() + width * 0.10,
            rect.top() + rect.height() * 0.04,
        );
        let target = egui::pos2(
            rect.left() + width * (0.5 + 0.42 * cx),
            rect.top() + rect.height() * (0.5 + 0.42 * cy),
        );
        let bloom_weight = 0.55 + 0.45 * (0.5 + 0.5 * reach);
        let bloom_centre = home.lerp(target, 0.6);
        let bloom_radius = (width * 0.34).max(260.0);
        let mut bloom = egui::Mesh::default();
        const RING: usize = 20;
        bloom.colored_vertex(
            bloom_centre,
            self.streak.with_alpha((20.0 * bloom_weight).round() as u8),
        );
        for i in 0..RING {
            let a = std::f32::consts::TAU * i as f32 / RING as f32;
            bloom.colored_vertex(
                bloom_centre + egui::vec2(a.cos(), a.sin() * 0.7) * bloom_radius,
                self.streak.with_alpha(0),
            );
        }
        for i in 0..RING {
            let next = (i + 1) % RING;
            bloom.add_triangle(0, 1 + i as u32, 1 + next as u32);
        }
        painter.add(egui::Shape::mesh(bloom));

        // A smaller, brighter glint right at the eased cursor position, so the
        // sheen visibly responds where the pointer is.
        let glint = egui::pos2(
            rect.left() + width * (0.5 + 0.46 * cx),
            rect.top() + rect.height() * (0.5 + 0.46 * cy),
        );
        let glint_radius = (width * 0.13).max(110.0);
        let mut halo = egui::Mesh::default();
        halo.colored_vertex(glint, self.sheen_bright.with_alpha(26));
        for i in 0..RING {
            let a = std::f32::consts::TAU * i as f32 / RING as f32;
            halo.colored_vertex(
                glint + egui::vec2(a.cos(), a.sin()) * glint_radius,
                self.sheen_bright.with_alpha(0),
            );
        }
        for i in 0..RING {
            let next = (i + 1) % RING;
            halo.add_triangle(0, 1 + i as u32, 1 + next as u32);
        }
        painter.add(egui::Shape::mesh(halo));

        // Keep repainting while the eased cursor is still catching up.
        if !settled {
            ctx.request_repaint();
        }
    }

    /// Eased cursor position relative to the window centre, in [-1, 1] on
    /// each axis, plus whether the easing has settled. The target is the
    /// pointer when over the window, or the centre of the screen otherwise.
    fn cursor_influence(&self, ctx: &egui::Context, rect: egui::Rect) -> (egui::Pos2, bool) {
        let centre = rect.center();
        let half = egui::vec2(rect.width().max(1.0) * 0.5, rect.height().max(1.0) * 0.5);
        let pointer = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos()));
        let target = match pointer {
            Some(p) => egui::pos2(
                ((p.x - centre.x) / half.x).clamp(-1.0, 1.0),
                ((p.y - centre.y) / half.y).clamp(-1.0, 1.0),
            ),
            None => egui::pos2(0.0, 0.0),
        };
        let now = ctx.input(|i| i.time);
        let id = egui::Id::unique("bg-cursor-ease");
        let (mut pos, mut last) = ctx
            .data(|d| d.get_temp::<(egui::Pos2, f64)>(id))
            .unwrap_or((target, now));
        let dt = (now - last).clamp(0.0, 0.1) as f32;
        last = now;
        // Exponential ease; ~140 ms to close most of the gap.
        let k = 1.0 - (-dt / 0.11).exp();
        pos.x += (target.x - pos.x) * k;
        pos.y += (target.y - pos.y) * k;
        let remaining = (target - pos).length();
        let settled = remaining < 0.002;
        if settled {
            pos = target;
        }
        ctx.data_mut(|d| d.insert_temp(id, (pos, last)));
        (pos, settled)
    }

    /// Push the theme into egui so stock widgets respect the flat monochrome tokens.
    pub fn apply(&self, ctx: &egui::Context) {
        ctx.set_theme(egui::ThemePreference::Dark);

        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = Some(self.text.c());
        visuals.panel_fill = self.bg.c();
        visuals.window_fill = self.surface.c();
        visuals.extreme_bg_color = self.bg.c();
        visuals.faint_bg_color = self.surface_2.c();
        visuals.selection.bg_fill = self.accent.with_alpha(48);
        visuals.selection.stroke = egui::Stroke::new(1.0, self.accent.c());
        visuals.hyperlink_color = self.text.c();
        visuals.widgets.noninteractive.bg_fill = self.surface.c();
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, self.border.c());
        visuals.widgets.inactive.bg_fill = self.surface_2.c();
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, self.border.c());
        visuals.widgets.hovered.bg_fill = self.surface_3.c();
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, self.text_dim.c());
        visuals.widgets.active.bg_fill = self.accent.with_alpha(32);
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, self.accent.c());
        visuals.window_corner_radius = egui::CornerRadius::same(self.radius as u8);
        visuals.window_shadow = egui::epaint::Shadow::NONE;
        visuals.popup_shadow = egui::epaint::Shadow::NONE;

        ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
        ctx.set_visuals_of(egui::Theme::Light, visuals);

        ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.button_padding = egui::vec2(12.0, 8.0);
            style.animation_time = 0.0;
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn single_theme_is_monochrome_and_passes_design_limits() {
        let t = super::Theme::mono();
        assert_eq!(t.name, "Monochrome");
        assert!(!t.bg.is_near_white());
        assert!(!t.surface.is_near_white());
        assert!(!t.surface_2.is_near_white());
        assert!(!t.surface_3.is_near_white());
        assert!((t.radius - 14.0).abs() < 0.01);
        assert!((t.rail_radius - 22.0).abs() < 0.01);
        assert!((t.tile_radius - 13.0).abs() < 0.01);
        let mut tokens: Vec<(&str, super::Rgba)> = vec![
            ("bg", t.bg),
            ("bg_to", t.bg_to),
            ("surface", t.surface),
            ("surface_2", t.surface_2),
            ("surface_3", t.surface_3),
            ("border", t.border),
            ("secondary", t.secondary),
            ("secondary_border", t.secondary_border),
            ("secondary_border_hover", t.secondary_border_hover),
            ("top_highlight", t.top_highlight),
            ("streak", t.streak),
            ("sheen_bright", t.sheen_bright),
            ("accent", t.accent),
            ("accent_hover", t.accent_hover),
            ("accent_highlight", t.accent_highlight),
            ("accent_deep", t.accent_deep),
            ("text", t.text),
            ("text_dim", t.text_dim),
            ("board_light", t.board_light),
            ("board_dark", t.board_dark),
            ("highlight", t.highlight),
            ("highlight_selected", t.highlight_selected),
            ("ring_bright", t.ring_bright),
            ("ring_dim", t.ring_dim),
            ("good", t.good),
            ("warn", t.warn),
            ("bad", t.bad),
        ];
        for (idx, c) in t.class.iter().enumerate() {
            let _ = idx;
            tokens.push(("class", *c));
        }
        for (label, c) in tokens {
            let [r, g, b, _] = c.0;
            assert!(
                (r as i16 - g as i16).abs() <= 8 && (g as i16 - b as i16).abs() <= 8,
                "token {label} is not monochrome: {:?}",
                c.0
            );
        }
    }

    #[test]
    fn primary_button_uses_dark_text() {
        let t = super::Theme::mono();
        assert_eq!(t.accent.c(), egui::Color32::from_rgb(0xE6, 0xE6, 0xE6));
        assert_eq!(t.on_accent(), egui::Color32::from_rgb(0x11, 0x11, 0x11));
    }

    #[test]
    fn live_layout_keeps_boards_large_at_reference_sizes() {
        // 1818x1075: height-first board rounded down to 8 px, full 460 panel.
        let (board, panel, collapsed) = super::live_layout(1818.0, 1075.0);
        assert_eq!(board % 8.0, 0.0);
        assert!(board >= 880.0, "board {board} must be at least 880 px");
        assert_eq!(panel, super::LIVE_PANEL_MAX);
        assert!(!collapsed);

        // 1366x768: board stays at least 600 px with the full panel visible.
        let (board, panel, collapsed) = super::live_layout(1366.0, 768.0);
        assert_eq!(board % 8.0, 0.0);
        assert!(board >= 600.0, "board {board} must be at least 600 px");
        assert!((320.0..=460.0).contains(&panel));
        assert!(!collapsed);
    }

    #[test]
    fn board_side_is_identical_for_live_and_review_at_three_window_sizes() {
        for (w, h) in [(1366.0, 768.0), (1818.0, 1075.0), (1859.0, 1128.0)] {
            let (live_board, _, _) = super::live_layout(w, h);
            let review_board = super::board_side(w, h);
            assert_eq!(live_board, review_board, "live and review must share board size");
            assert_eq!(review_board % 8.0, 0.0, "board must be a multiple of 8 px");
        }
        assert!(super::board_side(1818.0, 1075.0) >= 880.0);
        assert!(super::board_side(1859.0, 1128.0) >= 880.0);
        assert!(super::board_side(1366.0, 768.0) >= 600.0);
    }

    #[test]
    fn live_layout_collapses_panel_before_shrinking_the_board() {
        // 1350x1075: full panel would shrink the 928 px board, so the panel
        // collapses to an icon strip and the board keeps its full height.
        let (board, panel, collapsed) = super::live_layout(1350.0, 1075.0);
        assert_eq!(board, 928.0);
        assert_eq!(panel, super::LIVE_PANEL_COLLAPSED);
        assert!(collapsed);

        // 1000x1075: even the icon panel cannot fit the full board, so only
        // then does the board shrink, still rounded to a multiple of 8 px.
        let (board, panel, collapsed) = super::live_layout(1000.0, 1075.0);
        assert!(board < 928.0);
        assert_eq!(board % 8.0, 0.0);
        assert_eq!(panel, super::LIVE_PANEL_COLLAPSED);
        assert!(collapsed);
    }

    #[test]
    fn theme_apply_disables_egui_animations() {
        let ctx = egui::Context::default();
        super::Theme::mono().apply(&ctx);
        assert_eq!(ctx.style_of(egui::Theme::Dark).animation_time, 0.0);
        assert_eq!(ctx.style_of(egui::Theme::Light).animation_time, 0.0);
    }
}
