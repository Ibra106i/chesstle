//! Design-token system.
//!
//! Every colour the application paints comes from a [`Theme`]. Royal Black is
//! the default; Wood is the second shipped preset. A custom theme is the same
//! struct with different values, which is what makes the Theme Editor and the
//! JSON import/export possible without touching the UI code.

use egui::Color32;
use serde::{Deserialize, Serialize};

/// RGBA colour stored as bytes so a theme round-trips through JSON and the
/// database without depending on egui's internal representation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }

    pub const fn from_rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a])
    }

    pub fn from_hex(s: &str) -> Option<Self> {
        let s = s.trim().trim_start_matches('#');
        let parse = |i: usize| u8::from_str_radix(s.get(i..i + 2)?, 16).ok();
        match s.len() {
            6 => Some(Self::rgb(parse(0)?, parse(2)?, parse(4)?)),
            8 => Some(Self([parse(0)?, parse(2)?, parse(4)?, parse(6)?])),
            _ => None,
        }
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

    /// Same colour with a different alpha, for glass fills derived from a token.
    pub fn with_alpha(self, a: u8) -> Color32 {
        let [r, g, b, _] = self.0;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }

    /// True for pure white and any near-white triple (all channels >= 240).
    pub fn is_near_white(self) -> bool {
        self.0[0] >= 240 && self.0[1] >= 240 && self.0[2] >= 240
    }
}

/// Board colour scheme, layered over whichever theme is active.
///
/// A palette only replaces the two square colours; every other token still
/// comes from the theme, so a Wood game keeps its wood chrome while the board
/// can be recoloured independently.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoardSkin {
    /// The active theme's own board tokens.
    Theme,
    Tournament,
    Emerald,
    Ocean,
    Slate,
}

impl BoardSkin {
    pub const ALL: [BoardSkin; 5] = [
        BoardSkin::Theme,
        BoardSkin::Tournament,
        BoardSkin::Emerald,
        BoardSkin::Ocean,
        BoardSkin::Slate,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BoardSkin::Theme => "Theme",
            BoardSkin::Tournament => "Tournament",
            BoardSkin::Emerald => "Emerald",
            BoardSkin::Ocean => "Ocean",
            BoardSkin::Slate => "Slate",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            BoardSkin::Theme => "theme",
            BoardSkin::Tournament => "tournament",
            BoardSkin::Emerald => "emerald",
            BoardSkin::Ocean => "ocean",
            BoardSkin::Slate => "slate",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    /// Light and dark squares, or `None` when the theme's own tokens win.
    pub fn squares(self) -> Option<(Rgba, Rgba)> {
        match self {
            BoardSkin::Theme => None,
            BoardSkin::Tournament => Some((Rgba::rgb(238, 238, 210), Rgba::rgb(118, 150, 86))),
            BoardSkin::Emerald => Some((Rgba::rgb(230, 240, 228), Rgba::rgb(70, 110, 82))),
            BoardSkin::Ocean => Some((Rgba::rgb(220, 234, 244), Rgba::rgb(66, 100, 130))),
            BoardSkin::Slate => Some((Rgba::rgb(216, 216, 220), Rgba::rgb(104, 104, 116))),
        }
    }
}

/// Move classifications shared by the coach, review and puzzles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Class {
    Brilliant,
    Great,
    Best,
    Excellent,
    Good,
    Book,
    Inaccuracy,
    Mistake,
    Miss,
    Blunder,
}

impl Class {
    pub const ALL: [Class; 10] = [
        Class::Brilliant,
        Class::Great,
        Class::Best,
        Class::Excellent,
        Class::Good,
        Class::Book,
        Class::Inaccuracy,
        Class::Mistake,
        Class::Miss,
        Class::Blunder,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Class::Brilliant => "Brilliant",
            Class::Great => "Great",
            Class::Best => "Best",
            Class::Excellent => "Excellent",
            Class::Good => "Good",
            Class::Book => "Book",
            Class::Inaccuracy => "Inaccuracy",
            Class::Mistake => "Mistake",
            Class::Miss => "Miss",
            Class::Blunder => "Blunder",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    pub bg: Rgba,
    pub surface: Rgba,
    pub glass_tint: Rgba,
    pub glass_border: Rgba,
    pub accent: Rgba,
    pub accent_highlight: Rgba,
    pub accent_deep: Rgba,
    pub text: Rgba,
    pub text_dim: Rgba,
    pub board_light: Rgba,
    pub board_dark: Rgba,
    pub highlight: Rgba,
    pub good: Rgba,
    pub warn: Rgba,
    pub bad: Rgba,
    pub class: [Rgba; 10],
    /// 0.0 = very light glass tint, 1.0 = heaviest restrained tint.
    pub glass_strength: f32,
    /// Panel and control corner radius in points.
    pub radius: f32,
    pub builtin: bool,
}

impl Theme {
    pub fn class_color(&self, c: Class) -> Color32 {
        self.class[c.index()].c()
    }

    /// Text/icon colour that stays readable on an accent-filled control.
    ///
    /// Derived from the theme tokens rather than a fixed dark literal, so a
    /// custom theme with a dark accent gets the theme's light text instead.
    pub fn on_accent(&self) -> Color32 {
        let a = self.accent.c();
        let luminance = 0.2126 * a.r() as f32 + 0.7152 * a.g() as f32 + 0.0722 * a.b() as f32;
        if luminance > 140.0 {
            self.bg.c()
        } else {
            self.text.c()
        }
    }

    pub fn royal_black() -> Self {
        let class = |rgb: (u8, u8, u8)| Rgba::rgb(rgb.0, rgb.1, rgb.2);
        Self {
            name: "Royal Black".into(),
            bg: Rgba::rgb(0, 0, 0),
            surface: Rgba::rgb(13, 13, 13),
            glass_tint: Rgba::rgb(23, 19, 10),
            glass_border: Rgba::from_rgba(245, 236, 208, 26),
            accent: Rgba::rgb(212, 175, 55),
            accent_highlight: Rgba::rgb(245, 215, 110),
            accent_deep: Rgba::rgb(138, 109, 29),
            text: Rgba::rgb(245, 236, 208),
            text_dim: Rgba::rgb(168, 152, 104),
            board_light: Rgba::rgb(240, 217, 181),
            board_dark: Rgba::rgb(181, 136, 99),
            highlight: Rgba::from_rgba(212, 175, 55, 70),
            good: Rgba::rgb(123, 199, 77),
            warn: Rgba::rgb(245, 197, 66),
            bad: Rgba::rgb(229, 72, 77),
            class: [
                class((0x26, 0xC2, 0xA3)),
                class((0x5B, 0x8B, 0xF5)),
                class((0x7B, 0xC7, 0x4D)),
                class((0x9B, 0xD6, 0x5C)),
                class((0xA8, 0xB5, 0xA2)),
                class((0xB0, 0x89, 0x68)),
                class((0xF5, 0xC5, 0x42)),
                class((0xD1, 0x8F, 0x4C)),
                class((0xE5, 0x69, 0x4F)),
                class((0xE5, 0x48, 0x4D)),
            ],
            glass_strength: 0.6,
            radius: 8.0,
            builtin: true,
        }
    }

    pub fn wood() -> Self {
        let mut t = Self::royal_black();
        t.name = "Wood".into();
        t.bg = Rgba::rgb(0, 0, 0);
        t.surface = Rgba::rgb(58, 38, 24);
        t.glass_tint = Rgba::rgb(70, 46, 29);
        t.glass_border = Rgba::from_rgba(243, 231, 214, 30);
        t.accent = Rgba::rgb(224, 164, 74);
        t.accent_highlight = Rgba::rgb(245, 206, 140);
        t.accent_deep = Rgba::rgb(138, 90, 51);
        t.text = Rgba::rgb(243, 231, 214);
        t.text_dim = Rgba::rgb(190, 168, 143);
        t.board_light = Rgba::rgb(232, 207, 161);
        t.board_dark = Rgba::rgb(138, 90, 51);
        t
    }

    /// Editable preset slot Custom 1: cool slate with a steel-blue accent.
    pub fn custom_1() -> Self {
        let mut t = Self::royal_black();
        t.name = "Custom 1".into();
        t.builtin = false;
        t.bg = Rgba::rgb(10, 14, 20);
        t.surface = Rgba::rgb(18, 24, 34);
        t.glass_tint = Rgba::rgb(24, 32, 44);
        t.glass_border = Rgba::from_rgba(220, 230, 242, 28);
        t.accent = Rgba::rgb(104, 140, 188);
        t.accent_highlight = Rgba::rgb(168, 198, 232);
        t.accent_deep = Rgba::rgb(58, 82, 116);
        t.text = Rgba::rgb(232, 238, 246);
        t.text_dim = Rgba::rgb(150, 164, 184);
        t.board_light = Rgba::rgb(224, 230, 236);
        t.board_dark = Rgba::rgb(104, 132, 162);
        t.radius = 6.0;
        t
    }

    /// Editable preset slot Custom 2: muted moss with a sage accent.
    pub fn custom_2() -> Self {
        let mut t = Self::royal_black();
        t.name = "Custom 2".into();
        t.builtin = false;
        t.bg = Rgba::rgb(10, 16, 12);
        t.surface = Rgba::rgb(20, 30, 24);
        t.glass_tint = Rgba::rgb(26, 40, 32);
        t.glass_border = Rgba::from_rgba(224, 238, 226, 28);
        t.accent = Rgba::rgb(124, 160, 118);
        t.accent_highlight = Rgba::rgb(184, 212, 174);
        t.accent_deep = Rgba::rgb(68, 96, 66);
        t.text = Rgba::rgb(232, 240, 228);
        t.text_dim = Rgba::rgb(154, 174, 152);
        t.board_light = Rgba::rgb(228, 236, 220);
        t.board_dark = Rgba::rgb(110, 144, 104);
        t.radius = 8.0;
        t
    }

    /// Reset a theme index to its shipped slot defaults, keeping a custom
    /// name when the theme is an extra user slot.
    pub fn reset_slot(index: usize, current_name: &str) -> Self {
        let mut t = match index {
            0 => Self::royal_black(),
            1 => Self::wood(),
            2 => Self::custom_1(),
            3 => Self::custom_2(),
            _ => {
                let mut t = Self::royal_black();
                t.name = current_name.to_string();
                t.builtin = false;
                t
            }
        };
        if index >= 4 {
            t.name = current_name.to_string();
            t.builtin = false;
        }
        t
    }

    /// This theme with a board palette applied over its square tokens.
    pub fn with_board_skin(mut self, skin: BoardSkin) -> Self {
        if let Some((light, dark)) = skin.squares() {
            self.board_light = light;
            self.board_dark = dark;
        }
        self
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() || self.name.len() > 60 {
            return Err("Theme name must be 1-60 characters".into());
        }
        if !(0.0..=1.0).contains(&self.glass_strength) {
            return Err("Glass intensity must be between 0 and 1".into());
        }
        const RADIUS_SCALE: [f32; 5] = [0.0, 2.0, 4.0, 6.0, 8.0];
        if !RADIUS_SCALE
            .iter()
            .any(|step| (self.radius - step).abs() < 0.01)
        {
            return Err("Corner roundness must be one of 0, 2, 4, 6 or 8".into());
        }
        if self.bg.is_near_white() {
            return Err("Background colour must not be pure white".into());
        }
        Ok(())
    }
}

/// Holds shipped presets plus any user themes, and which one is active.
#[derive(Clone, Debug)]
pub struct ThemeStore {
    pub themes: Vec<Theme>,
    pub active: usize,
}

impl ThemeStore {
    pub fn new() -> Self {
        Self {
            themes: vec![
                Theme::royal_black(),
                Theme::wood(),
                Theme::custom_1(),
                Theme::custom_2(),
            ],
            active: 0,
        }
    }

    pub fn current(&self) -> &Theme {
        self.themes.get(self.active).unwrap_or(&self.themes[0])
    }

    pub fn set_active(&mut self, idx: usize) {
        if idx < self.themes.len() {
            self.active = idx;
        }
    }

    /// Push the active theme into egui so every widget that does not opt into
    /// the glass treatment still respects the tokens.
    pub fn apply(&self, ctx: &egui::Context) {
        let t = self.current();
        ctx.set_theme(egui::ThemePreference::Dark);

        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = Some(t.text.c());
        visuals.panel_fill = t.bg.c();
        visuals.window_fill = t.surface.c();
        visuals.extreme_bg_color = t.bg.c();
        visuals.faint_bg_color = t.glass_tint.with_alpha(40);
        visuals.selection.bg_fill = t.accent.with_alpha(60);
        visuals.selection.stroke = egui::Stroke::new(1.0, t.accent.c());
        visuals.hyperlink_color = t.accent.c();
        visuals.widgets.noninteractive.bg_fill = t.surface.with_alpha(120);
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, t.glass_border.c());
        visuals.widgets.inactive.bg_fill = t.glass_tint.with_alpha(90);
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, t.glass_border.c());
        visuals.widgets.hovered.bg_fill = t.accent.with_alpha(30);
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, t.accent.with_alpha(150));
        visuals.widgets.active.bg_fill = t.accent.with_alpha(48);
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, t.accent.c());
        visuals.window_corner_radius = egui::CornerRadius::same(t.radius as u8);
        visuals.window_shadow = egui::epaint::Shadow::NONE;
        visuals.popup_shadow = egui::epaint::Shadow::NONE;

        // There is no light theme; both slots carry the same dark visuals so a
        // system light-mode preference cannot leak through.
        ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
        ctx.set_visuals_of(egui::Theme::Light, visuals);

        ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.button_padding = egui::vec2(12.0, 8.0);
            // Hover, focus and press changes are instant colour or border swaps.
            style.animation_time = 0.0;
        });
    }
}

#[cfg(test)]
mod tests {
    fn luminance(c: [u8; 3]) -> f32 {
        fn linear(v: u8) -> f32 {
            let s = v as f32 / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
    }

    fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn every_preset_passes_validation_and_design_limits() {
        let store = super::ThemeStore::new();
        assert_eq!(store.themes.len(), 4);
        let names: Vec<&str> = store.themes.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["Royal Black", "Wood", "Custom 1", "Custom 2"]);
        for t in &store.themes {
            t.validate()
                .unwrap_or_else(|e| panic!("{} failed validation: {e}", t.name));
            assert!(
                !t.bg.is_near_white(),
                "{} has a near-white background",
                t.name
            );
            assert!(
                !t.surface.is_near_white(),
                "{} has a near-white surface",
                t.name
            );
            assert!(
                [0.0, 2.0, 4.0, 6.0, 8.0]
                    .iter()
                    .any(|step| (t.radius - step).abs() < 0.01),
                "{} radius outside token scale",
                t.name
            );
            let mut tokens: Vec<(&str, super::Rgba)> = vec![
                ("bg", t.bg),
                ("surface", t.surface),
                ("glass_tint", t.glass_tint),
                ("glass_border", t.glass_border),
                ("accent", t.accent),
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
                tokens.push((super::Class::ALL[idx].label(), *c));
            }
            for (label, c) in tokens {
                let [r, g, b, _] = c.0;
                let max = r.max(g).max(b) as f32 / 255.0;
                let min = r.min(g).min(b) as f32 / 255.0;
                let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
                assert!(
                    !(sat >= 0.80 && max >= 0.85),
                    "{} token {label} is neon (sat {sat:.3}, val {max:.3})",
                    t.name
                );
            }
            let mistake = crate::review::Classification::Mistake.rgb();
            assert!(contrast(mistake, t.bg.0[..3].try_into().unwrap()) >= 4.5);
            assert!(contrast(mistake, t.surface.0[..3].try_into().unwrap()) >= 4.5);
            assert!(contrast(mistake, [12, 12, 12]) >= 4.5);
        }
    }

    #[test]
    fn white_background_and_off_scale_radius_are_refused() {
        let mut t = super::Theme::custom_1();
        t.bg = super::Rgba::rgb(255, 255, 255);
        assert!(t.validate().unwrap_err().contains("white"));
        let mut t = super::Theme::custom_1();
        t.radius = 3.0;
        assert!(t.validate().is_err());
        let mut t = super::Theme::royal_black();
        t.bg = super::Rgba::rgb(250, 250, 250);
        assert!(t.validate().is_err());
    }

    #[test]
    fn theme_json_round_trips_and_slots_reset() {
        let t = super::Theme::custom_2();
        let json = serde_json::to_string(&t).unwrap();
        let back: super::Theme = serde_json::from_str(&json).unwrap();
        assert_eq!(back, t);
        assert_eq!(super::Theme::reset_slot(0, "x").name, "Royal Black");
        assert_eq!(super::Theme::reset_slot(1, "x").name, "Wood");
        assert_eq!(super::Theme::reset_slot(2, "x").name, "Custom 1");
        assert_eq!(super::Theme::reset_slot(3, "x").name, "Custom 2");
        let extra = super::Theme::reset_slot(7, "My theme");
        assert_eq!(extra.name, "My theme");
        assert!(!extra.builtin);
    }

    #[test]
    fn theme_apply_disables_egui_animations() {
        let ctx = egui::Context::default();
        super::ThemeStore::new().apply(&ctx);
        assert_eq!(ctx.style_of(egui::Theme::Dark).animation_time, 0.0);
        assert_eq!(ctx.style_of(egui::Theme::Light).animation_time, 0.0);
    }
}
