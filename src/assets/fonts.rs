//! Font loading. One family (Inter) in two weights: Regular for body text and
//! SemiBold for headings and emphasis. Evaluations, clocks and move lists use
//! the same family so the interface has a single typographic voice.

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
        "inter-semibold",
        include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
    );

    // Prepend our families but keep egui's emoji/symbol fallbacks behind them.
    let with_prefix = |existing: &mut Vec<String>, prefix: &[&str]| {
        for name in prefix.iter().rev() {
            existing.insert(0, (*name).to_owned());
        }
    };
    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    with_prefix(prop, &["inter", "inter-semibold"]);

    let mono = fonts.families.entry(FontFamily::Monospace).or_default();
    with_prefix(mono, &["inter", "inter-semibold"]);

    let mut heading = vec!["inter-semibold".to_owned()];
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
