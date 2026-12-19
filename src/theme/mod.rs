//! Single monochrome design-token system.
//!
//! Every colour the application paints comes from [`Theme`]. There is one
//! shipped theme: a near-black canvas with a faint static top glow, dark
//! hairline-bordered surfaces, white pill primary actions and a muted grey
//! board. No user themes, presets or skins.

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
    /// Soft-white active/selected/primary token.
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub accent_highlight: Rgba,
    pub accent_deep: Rgba,
    pub text: Rgba,
    pub text_dim: Rgba,
    /// Muted grey board squares.
    pub board_light: Rgba,
    pub board_dark: Rgba,
    pub highlight: Rgba,
    /// Neutral status shades (no saturated accents).
    pub good: Rgba,
    pub warn: Rgba,
    pub bad: Rgba,
    /// Monochrome classification shades.
    pub class: [Rgba; 10],
    /// Panel and control corner radius in points.
    pub radius: f32,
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
            bg: Rgba::rgb(0x05, 0x05, 0x06),
            bg_to: Rgba::rgb(0x0B, 0x0B, 0x0D),
            surface: Rgba::rgb(0x0D, 0x0D, 0x0F),
            surface_2: Rgba::rgb(0x14, 0x14, 0x17),
            surface_3: Rgba::rgb(0x1D, 0x1D, 0x21),
            border: Rgba::rgb(0x24, 0x24, 0x28),
            accent: grey(0xF5),
            accent_hover: grey(0xD9),
            accent_highlight: grey(0xFF),
            accent_deep: grey(0xB8),
            text: grey(0xF2),
            text_dim: grey(0x8C),
            board_light: Rgba::rgb(0xBE, 0xC1, 0xC5),
            board_dark: Rgba::rgb(0x7C, 0x80, 0x87),
            highlight: Rgba::from_rgba(0xE6, 0xE6, 0xE6, 54),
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
        }
    }

    /// Dark text/icons on the soft-white primary button.
    pub fn on_accent(&self) -> Color32 {
        Color32::from_rgb(0x11, 0x11, 0x11)
    }

    /// Paint the single static background: a near-black vertical gradient with
    /// a faint, diffuse glow near the top — no animation, blur or shadows.
    pub fn paint_background(&self, painter: &egui::Painter, rect: egui::Rect) {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(rect.left_top(), self.bg.c());
        mesh.colored_vertex(rect.right_top(), self.bg.c());
        mesh.colored_vertex(rect.left_bottom(), self.bg_to.c());
        mesh.colored_vertex(rect.right_bottom(), self.bg_to.c());
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 1, 3);
        painter.add(egui::Shape::mesh(mesh));

        // Static radial glow: a triangle fan fading from a faint grey at the
        // centre to fully transparent at the rim. Cheap and constant, so it
        // never re-tessellates or animates.
        let centre = egui::pos2(rect.center().x, rect.top() + rect.height() * 0.12);
        let radius = (rect.width() * 0.62).max(320.0);
        let inner = egui::Color32::from_rgba_unmultiplied(180, 180, 190, 22);
        let outer = egui::Color32::from_rgba_unmultiplied(180, 180, 190, 0);
        let mut glow = egui::Mesh::default();
        glow.colored_vertex(centre, inner);
        const SEGMENTS: usize = 28;
        for i in 0..SEGMENTS {
            let a = std::f32::consts::TAU * i as f32 / SEGMENTS as f32;
            glow.colored_vertex(
                centre + egui::vec2(a.cos(), a.sin()) * radius,
                outer,
            );
        }
        for i in 0..SEGMENTS {
            let next = (i + 1) % SEGMENTS;
            glow.add_triangle(0, 1 + i as u32, 1 + next as u32);
        }
        painter.add(egui::Shape::mesh(glow));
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
        let mut tokens: Vec<(&str, super::Rgba)> = vec![
            ("bg", t.bg),
            ("bg_to", t.bg_to),
            ("surface", t.surface),
            ("surface_2", t.surface_2),
            ("surface_3", t.surface_3),
            ("border", t.border),
            ("accent", t.accent),
            ("accent_hover", t.accent_hover),
            ("accent_highlight", t.accent_highlight),
            ("accent_deep", t.accent_deep),
            ("text", t.text),
            ("text_dim", t.text_dim),
            ("board_light", t.board_light),
            ("board_dark", t.board_dark),
            ("highlight", t.highlight),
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
        assert_eq!(t.accent.c(), egui::Color32::from_rgb(0xF5, 0xF5, 0xF5));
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
