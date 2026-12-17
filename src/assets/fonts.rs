//! Font loading. Inter for interface text, JetBrains Mono for evaluations,
//! clocks and move lists. Both are bundled OFL-licensed families.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, FontId};

pub const HEADING: &str = "heading";

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add(
        "inter",
        include_bytes!("../../assets/fonts/Inter-Regular.ttf"),
    );
    add(
        "inter-medium",
        include_bytes!("../../assets/fonts/Inter-Medium.ttf"),
    );
    add(
        "inter-semibold",
        include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
    );
    add(
        "mono",
        include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf"),
    );
    add(
        "mono-medium",
        include_bytes!("../../assets/fonts/JetBrainsMono-Medium.ttf"),
    );

    // Prepend our families but keep egui's emoji/symbol fallbacks behind them.
    let with_prefix = |existing: &mut Vec<String>, prefix: &[&str]| {
        for name in prefix.iter().rev() {
            existing.insert(0, (*name).to_owned());
        }
    };
    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    with_prefix(prop, &["inter", "inter-medium", "inter-semibold"]);

    let mono = fonts.families.entry(FontFamily::Monospace).or_default();
    with_prefix(mono, &["mono", "mono-medium"]);

    let mut heading = vec!["inter-semibold".to_owned(), "inter-medium".to_owned()];
    // Reuse the proportional fallbacks so missing glyphs still resolve.
    heading.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts
        .families
        .insert(FontFamily::Name(HEADING.into()), heading);

    ctx.set_fonts(fonts);
}

pub fn heading(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(HEADING.into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Body text at the theme's proportional face.
pub fn prose(size: f32) -> eframe::egui::FontId {
    eframe::egui::FontId::proportional(size)
}
