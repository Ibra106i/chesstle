//! Shared sound controls: mute, volume and the per-category toggles. Used by
//! the Appearance & sounds drawer and by the Settings screen so both edit the
//! same persisted `SoundConfig`.

use egui::{RichText, Ui};

use crate::app::App;
use crate::assets::fonts;
use crate::sound::SoundKind;
use crate::theme::Theme;
use crate::ui::widgets::{self, ButtonKind};

pub fn draw(app: &mut App, ui: &mut Ui, theme: &Theme) {
    let mut config = app.sound.config();
    let before = config;

    if widgets::toggle(ui, theme, &mut config.enabled, "Sounds").changed() {
        apply(app, config);
    }
    ui.add_space(4.0);
    let mut volume = config.volume;
    let readout = format!("{:.0}%", volume * 100.0);
    if widgets::slider(ui, theme, &mut volume, 0.0..=1.0, 0.05, &readout).changed() {
        config.volume = volume;
        apply(app, config);
    }
    ui.add_space(4.0);
    let muted = !config.enabled;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        if widgets::toggle(ui, theme, &mut config.moves, "Moves").changed() {
            apply(app, config);
        }
        if widgets::toggle(ui, theme, &mut config.check, "Check & time").changed() {
            apply(app, config);
        }
        if widgets::toggle(ui, theme, &mut config.game, "Game start & end").changed() {
            apply(app, config);
        }
    });
    if muted {
        ui.add_space(2.0);
        ui.label(
            RichText::new("Muted — no sounds will play.")
                .font(egui::FontId::proportional(11.0))
                .color(theme.text_dim.c()),
        );
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("Output · {}", app.sound.backend_label()))
                .font(fonts::mono(10.5))
                .color(theme.text_dim.c()),
        );
        if widgets::button(ui, theme, "Play test", ButtonKind::Ghost).clicked() {
            app.sound.play(SoundKind::Move);
        }
    });
    if !app.sound.available() {
        ui.label(
            RichText::new(
                "No system audio player was found on PATH, so sounds are silent on this machine.",
            )
            .font(egui::FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
    }
    let _ = before;
}

fn apply(app: &mut App, config: crate::sound::SoundConfig) {
    app.sound.set_config(config);
    app.persist_sound(config);
}
