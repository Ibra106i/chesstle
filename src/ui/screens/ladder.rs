//! Screen 2: Bot Ladder.
//!
//! Every card is a real opponent: one `reference_elo` key configures the
//! engine, and the Chess.com and FIDE columns come from the rating map. The
//! mechanism line names how the bot will actually play, which is derived from
//! the range the engine advertised, so a card can never claim a strength the
//! engine cannot produce.
//!
//! No supplied design exists for this screen; the visual language follows the
//! rating-card grid of the profile reference.

use std::collections::HashMap;

use egui::{FontId, RichText, vec2};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::data::ladder::{Band, Bot};
use crate::engine::StrengthPlan;
use crate::ui::widgets::{self, ButtonKind};

/// Column width the grid aims for before it drops to fewer columns.
const TARGET_CARD: f32 = 252.0;

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let locale = app.locale;
    // Cloned so the body can mutate `app` when a game is launched.
    let ladder = app.db.ladder().unwrap_or_else(|_| Vec::new());
    let played: HashMap<i64, (u32, u32, u32)> = app
        .db
        .played_bots(app.active_profile)
        .unwrap_or_default()
        .into_iter()
        .map(|(id, w, d, l)| (id, (w, d, l)))
        .collect();
    let range = app.engine.engine_info().and_then(|i| i.elo_range());
    let calibrated = ladder.iter().filter(|b| b.calibrated).count();
    let measured = ladder.iter().filter(|b| b.measured()).count();

    let subtitle = if ladder.is_empty() {
        "The ladder could not be read from this profile's database.".to_string()
    } else {
        format!(
            "{} opponents across five bands. Chess.com and FIDE columns are derived from the \
             Stockfish key through this profile's rating map.",
            ladder.len()
        )
    };

    page_header(ui, &theme, "Bot Ladder", &subtitle, |ui| {
        if widgets::button(ui, &theme, "Calibration", ButtonKind::Secondary).clicked() {
            app.navigate(Route::Calibration, ui.ctx());
        }
        match range {
            Some((min, max)) => widgets::chip(
                ui,
                &theme,
                &format!("UCI_Elo {min}–{max}"),
                theme.text_dim.c(),
            ),
            None => widgets::chip(ui, &theme, "engine starting", theme.text_dim.c()),
        };
    });

    if ladder.is_empty() {
        widgets::card(ui, &theme, 18.0, |ui| {
            ui.label(
                RichText::new("No opponents are stored for this profile.")
                    .font(FontId::proportional(12.5))
                    .color(theme.text_dim.c()),
            );
        });
        return;
    }

    summary(&theme, ui, &ladder, calibrated, measured, range);
    ui.add_space(widgets::GAP);

    let columns = columns_for(ui.available_width());

    for band in Band::ALL {
        let bots: Vec<Bot> = ladder
            .iter()
            .filter(|b| b.band() == band)
            .cloned()
            .collect();
        if bots.is_empty() {
            continue;
        }
        band_header(ui, &theme, band, bots.len());
        ui.add_space(8.0);

        let mut launch: Option<Bot> = None;
        // Explicit rows: a `Grid` sizes its columns to their content, which
        // silently shrank every card to its minimum width.
        let width = card_width(ui.available_width(), columns);
        for row in bots.chunks(columns) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = widgets::GAP;
                for bot in row {
                    ui.allocate_ui_with_layout(
                        vec2(width, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(width);
                            if bot_card(ui, &theme, bot, range, played.get(&bot.id)) {
                                launch = Some(bot.clone());
                            }
                        },
                    );
                }
            });
            ui.add_space(widgets::GAP);
        }
        if let Some(bot) = launch {
            app.play_bot(bot, ui.ctx());
            return;
        }
        ui.add_space(widgets::GAP + 6.0);
    }

    foot_note(&theme, ui, measured, calibrated, locale);
}

fn columns_for(width: f32) -> usize {
    ((width + widgets::GAP) / (TARGET_CARD + widgets::GAP))
        .floor()
        .clamp(1.0, 4.0) as usize
}

fn card_width(available: f32, columns: usize) -> f32 {
    let gaps = widgets::GAP * (columns.saturating_sub(1)) as f32;
    ((available - gaps) / columns as f32).max(180.0)
}

fn summary(
    theme: &crate::theme::Theme,
    ui: &mut egui::Ui,
    ladder: &[Bot],
    calibrated: usize,
    measured: usize,
    range: Option<(i64, i64)>,
) {
    let weakest = ladder.iter().map(|b| b.reference_elo).min().unwrap_or(0);
    let strongest = ladder.iter().map(|b| b.reference_elo).max().unwrap_or(0);
    let engine = match range {
        Some((min, max)) => format!("{min}–{max}"),
        None => "-".into(),
    };
    widgets::card(ui, theme, 14.0, |ui| {
        let width = ui.available_width();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(width * 0.32, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    widgets::section_label(ui, theme, "Opponents");
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(ladder.len().to_string())
                            .font(fonts::mono(24.0))
                            .color(theme.text.c()),
                    );
                    ui.label(
                        RichText::new(format!("{weakest}–{strongest} Stockfish"))
                            .font(FontId::proportional(10.5))
                            .color(theme.text_dim.c()),
                    );
                },
            );
            ui.add_space(20.0);
            ui.vertical(|ui| {
                compact_metric(
                    ui,
                    theme,
                    "Measured",
                    &measured.to_string(),
                    "from a real gauntlet",
                );
                ui.add_space(8.0);
                compact_metric(
                    ui,
                    theme,
                    "Calibrated points",
                    &calibrated.to_string(),
                    "rest of the map is provisional",
                );
                ui.add_space(8.0);
                compact_metric(
                    ui,
                    theme,
                    "Engine range",
                    &engine,
                    "read from the handshake",
                );
            });
        });
    });
}

fn compact_metric(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    label: &str,
    value: &str,
    sub: &str,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(FontId::proportional(10.5))
                .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        ui.label(
            RichText::new(value)
                .font(fonts::mono(13.0))
                .color(theme.text.c()),
        );
    });
    ui.label(
        RichText::new(sub)
            .font(FontId::proportional(10.0))
            .color(theme.text_dim.c()),
    );
}

fn band_header(ui: &mut egui::Ui, theme: &crate::theme::Theme, band: Band, count: usize) {
    let (lo, hi) = band.range();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(band.label())
                .font(fonts::heading(16.0))
                .color(theme.text.c()),
        );
        ui.label(
            RichText::new(format!("{lo}–{hi}"))
                .font(fonts::mono(11.0))
                .color(theme.text_dim.c()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!(
                    "{count} {}",
                    if count == 1 { "bot" } else { "bots" }
                ))
                .font(fonts::mono(11.0))
                .color(theme.text_dim.c()),
            );
        });
    });
    ui.add_space(6.0);
    widgets::divider(ui, theme);
    ui.add_space(4.0);
    ui.label(
        RichText::new(band.blurb())
            .font(FontId::proportional(10.5))
            .color(theme.text_dim.c()),
    );
}

/// One opponent card. Returns true when its Play button was pressed.
fn bot_card(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    bot: &Bot,
    range: Option<(i64, i64)>,
    record: Option<&(u32, u32, u32)>,
) -> bool {
    let mut play = false;
    widgets::card_sized(ui, theme, 14.0, Some(236.0), |ui| {
        // The name gets the full card width. A chip beside it collided with
        // longer names once the grid narrowed, so the status moved below.
        ui.add(
            egui::Label::new(
                RichText::new(&bot.name)
                    .font(fonts::heading(14.5))
                    .color(theme.text.c()),
            )
            .truncate(),
        );
        ui.add_space(3.0);
        ui.label(
            RichText::new(&bot.tagline)
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(8.0);
        widgets::divider(ui, theme);
        ui.add_space(6.0);

        let (chesscom, fide) = (bot.chesscom, bot.fide);
        let width = ui.available_width();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(width * 0.38, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| rating(ui, theme, "Stockfish", &bot.stockfish_label()),
            );
            ui.allocate_ui_with_layout(
                vec2(width * 0.28, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| rating(ui, theme, "Chess.com", &chesscom.to_string()),
            );
            ui.allocate_ui_with_layout(
                vec2(width * 0.28, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| rating(ui, theme, "FIDE", &fide.to_string()),
            );
        });

        ui.add_space(6.0);
        let (status, status_colour) = if bot.measured() {
            (
                format!(
                    "calibrated · measured {} in {} games",
                    bot.measured_elo.unwrap_or(bot.reference_elo),
                    bot.measured_games
                ),
                theme.text.c(),
            )
        } else if bot.calibrated {
            (
                format!("map calibrated · reference setting {}", bot.reference_elo),
                theme.text.c(),
            )
        } else {
            (
                format!("provisional · reference setting {}", bot.reference_elo),
                theme.text_dim.c(),
            )
        };
        ui.add(
            egui::Label::new(
                RichText::new(status)
                    .font(fonts::mono(9.5))
                    .color(status_colour),
            )
            .truncate(),
        );
        ui.label(
            RichText::new(mechanism(bot, range))
                .font(fonts::mono(9.5))
                .color(theme.text_dim.c()),
        );

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, theme, "Play", ButtonKind::Secondary).clicked() {
                play = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                match record {
                    Some((w, d, l)) => ui.label(
                        RichText::new(format!("{w}W {d}D {l}L"))
                            .font(fonts::mono(10.0))
                            .color(theme.text_dim.c()),
                    ),
                    None => ui.label(
                        RichText::new(bot.style.as_str())
                            .font(fonts::mono(10.0))
                            .color(theme.text_dim.c()),
                    ),
                };
            });
        });
    });
    play
}

fn rating(ui: &mut egui::Ui, theme: &crate::theme::Theme, label: &str, value: &str) {
    ui.label(
        RichText::new(label)
            .font(FontId::proportional(9.5))
            .color(theme.text_dim.c()),
    );
    ui.label(
        RichText::new(value)
            .font(fonts::mono(15.0))
            .color(theme.text.c()),
    );
}

/// How this bot will actually play, decided by the range the engine reported.
fn mechanism(bot: &Bot, range: Option<(i64, i64)>) -> String {
    let Some(range) = range else {
        return "waiting for the engine's strength range".into();
    };
    let (min, _) = range;
    let floor = min.clamp(0, u32::MAX as i64) as u32;
    let plan = StrengthPlan::for_bot(bot.reference_elo, bot.blunder_rate, Some(range), floor, 64);
    plan.mechanism()
}

fn foot_note(
    theme: &crate::theme::Theme,
    ui: &mut egui::Ui,
    measured: usize,
    calibrated: usize,
    locale: crate::locale::Locale,
) {
    widgets::card(ui, theme, 16.0, |ui| {
        widgets::section_label(ui, theme, "How to read these numbers");
        ui.add_space(6.0);
        for line in [
            "Stockfish is the internal key: it configures the engine and nothing on the ladder invents a fourth rating.",
            locale.pick(
                "Chess.com and FIDE come from this profile's rating map, which ships as a provisional estimate and is labelled as such.",
                "Chess.com and FIDE come from this profile's rating map, which ships as a provisional estimate and is labeled as such.",
            ),
            "A bot marked measured has been tested in a gauntlet; the calibrated chip on the map means the same thing for that rating point.",
        ] {
            ui.label(
                RichText::new(line)
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
            ui.add_space(3.0);
        }
        if calibrated == 0 && measured == 0 {
            ui.add_space(2.0);
            ui.label(
                RichText::new(
                    "No bot has been measured yet. Run a gauntlet from Calibration to replace \
                     provisional numbers with observed ones.",
                )
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
            );
        }
    });
}
