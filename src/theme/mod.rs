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
            (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8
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
    /// Very faint static diagonal light streak (alpha under 6%).
    pub streak: Rgba,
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
            bg: Rgba::rgb(0x0A, 0x0A, 0x0B),
            bg_to: Rgba::rgb(0x1C, 0x1D, 0x20),
            surface: Rgba::rgb(0x13, 0x14, 0x16),
            surface_2: Rgba::rgb(0x1A, 0x1B, 0x1E),
            surface_3: Rgba::rgb(0x22, 0x23, 0x27),
            border: Rgba::rgb(0x2C, 0x2D, 0x31),
            secondary: Rgba::rgb(0x14, 0x15, 0x17),
            secondary_border: Rgba::rgb(0x3A, 0x3B, 0x40),
            secondary_border_hover: Rgba::rgb(0x6A, 0x6B, 0x70),
            top_highlight: Rgba::from_rgba(255, 255, 255, 20),
            streak: Rgba::from_rgba(230, 230, 235, 11),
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

    /// Paint the single static background: a diagonal gradient from near-black
    /// top-left to dark grey bottom-right plus one very faint diagonal light
    /// streak (under 5% white). Built as tiny constant meshes — no animation,
    /// blur or shadows.
    pub fn paint_background(&self, painter: &egui::Painter, rect: egui::Rect) {
        let mid = self.bg.mix(self.bg_to, 0.5);
        let mut mesh = egui::Mesh::default();
        // TL is the near-black end, BR the dark-grey end; TR and BL are the
        // midpoint, which makes the bilinear interpolation run diagonally.
        mesh.colored_vertex(rect.left_top(), self.bg.c());
        mesh.colored_vertex(rect.right_top(), mid.c());
        mesh.colored_vertex(rect.left_bottom(), mid.c());
        mesh.colored_vertex(rect.right_bottom(), self.bg_to.c());
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 1, 3);
        painter.add(egui::Shape::mesh(mesh));

        // One soft static light band at 30 degrees, fading to zero at both
        // edges. 16 vertices, no texture, no per-frame allocation beyond the
        // mesh; maximum opacity is under 5%.
        let angle = 30.0_f32.to_radians();
        let dir = egui::vec2(angle.cos(), angle.sin());
        let perp = egui::vec2(-angle.sin(), angle.cos());
        let centre = rect.center();
        let half_len = rect.size().length();
        let half_width = (rect.width() * 0.20).max(120.0);
        let peak = self.streak.0[3] as f32;
        let mut band = egui::Mesh::default();
        const STEPS: usize = 8;
        let mut prev: Option<u32> = None;
        for i in 0..=STEPS {
            let t = -1.0 + 2.0 * i as f32 / STEPS as f32;
            let off = t * half_width;
            let fall = (-3.2 * t * t).exp();
            let col = self
                .streak
                .with_alpha((peak * fall).round().clamp(0.0, 255.0) as u8);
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
    fn theme_apply_disables_egui_animations() {
        let ctx = egui::Context::default();
        super::Theme::mono().apply(&ctx);
        assert_eq!(ctx.style_of(egui::Theme::Dark).animation_time, 0.0);
        assert_eq!(ctx.style_of(egui::Theme::Light).animation_time, 0.0);
    }
}
