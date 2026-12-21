//! Screen 2: Bot Ladder.
//!
//! Every card is a real opponent: one `reference_elo` key configures the
//! engine, and the Chess.com and FIDE columns come from the rating map. The
//! mechanism line names how the bot will actually play, which is derived from
//! the range the engine advertised, so a card can never claim a strength the
//! engine cannot produce.
//!
//! The ladder reads through [`Db::ladder_for`] so a profile's custom bots sit
//! beside the shipped ones. Selecting a card opens its details in the side
//! panel, and a custom bot shows the personality settings that reach the
//! engine.

use std::collections::HashMap;

use egui::{CornerRadius, CursorIcon, FontId, RichText, Stroke, StrokeKind, vec2};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::data::ladder::{Band, Bot};
use crate::engine::{Personality, StrengthPlan};
use crate::ui::widgets::{self, ButtonKind};

/// Column width the grid aims for before it drops to fewer columns.
const TARGET_CARD: f32 = 252.0;
/// Minimum width of the selected-bot side panel.
const SIDE_MIN: f32 = 300.0;
/// Maximum width of the selected-bot side panel.
const SIDE_MAX: f32 = 380.0;
/// Fixed height of one opponent card, so the card can register its click
/// before the Play button inside it.
const CARD_HEIGHT: f32 = 236.0;

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let locale = app.locale;
    // Cloned so the body can mutate `app` when a game is launched.
    let ladder = app
        .db
        .ladder_for(app.active_profile)
        .unwrap_or_else(|_| Vec::new());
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

    let selected_id = resolve_selection(&ladder, app.ladder_selected);
    app.ladder_selected = selected_id;
    let selected_bot = selected_id.and_then(|id| ladder.iter().find(|b| b.id == id).cloned());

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
        ui.add_space(widgets::GAP);
        if create_custom_card(ui, &theme, false) {
            app.navigate(Route::BotBuilder, ui.ctx());
        }
        return;
    }

    summary(&theme, ui, &ladder, calibrated, measured, range);
    ui.add_space(widgets::GAP);

    let total = ui.available_width();
    let side_w = (total * 0.31).clamp(SIDE_MIN, SIDE_MAX).min(total - 280.0);
    let left_w = (total - side_w - 18.0).max(260.0);

    let mut launch: Option<Bot> = None;
    let mut select: Option<i64> = None;
    let mut open_builder = false;
    let mut open_calibration = false;

    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            vec2(left_w, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(left_w);
                let columns = columns_for(ui.available_width());
                let width = card_width(ui.available_width(), columns);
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

                    // Explicit rows: a `Grid` sizes its columns to their content,
                    // which silently shrank every card to its minimum width.
                    for row in bots.chunks(columns) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = widgets::GAP;
                            for bot in row {
                                ui.allocate_ui_with_layout(
                                    vec2(width, 0.0),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.set_width(width);
                                        let outcome = bot_card(
                                            ui,
                                            &theme,
                                            bot,
                                            range,
                                            played.get(&bot.id),
                                            selected_id == Some(bot.id),
                                        );
                                        if outcome.play {
                                            launch = Some(bot.clone());
                                        } else if outcome.select {
                                            select = Some(bot.id);
                                        }
                                    },
                                );
                            }
                        });
                        ui.add_space(widgets::GAP);
                    }
                    ui.add_space(widgets::GAP + 6.0);
                }
            },
        );
        ui.add_space(18.0);
        ui.allocate_ui_with_layout(
            vec2(side_w, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(side_w);
                if let Some(bot) = selected_bot.as_ref() {
                    if side_panel(ui, &theme, bot, range, played.get(&bot.id)) {
                        launch = Some(bot.clone());
                    }
                    ui.add_space(widgets::GAP);
                }
                if create_custom_card(ui, &theme, true) {
                    open_builder = true;
                }
                ui.add_space(widgets::GAP);
                if open_calibration_button(ui, &theme) {
                    open_calibration = true;
                }
            },
        );
    });

    if let Some(bot) = launch {
        app.play_bot(bot, ui.ctx());
        return;
    }
    if let Some(id) = select {
        app.ladder_selected = Some(id);
    }
    if open_builder {
        app.navigate(Route::BotBuilder, ui.ctx());
    }
    if open_calibration {
        app.navigate(Route::Calibration, ui.ctx());
    }

    ui.add_space(widgets::GAP);
    foot_note(&theme, ui, measured, calibrated, locale);
}

fn resolve_selection(ladder: &[Bot], selected: Option<i64>) -> Option<i64> {
    selected
        .filter(|id| ladder.iter().any(|b| b.id == *id))
        .or_else(|| ladder.first().map(|b| b.id))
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

/// What a card click asked for. Play wins over selection when both fire in the
/// same frame.
#[derive(Clone, Copy, Debug, Default)]
struct CardOutcome {
    play: bool,
    select: bool,
}

/// One opponent card. The card registers its click before any inner button so
/// the Play button keeps winning the hit test, while a click anywhere else
/// selects the bot.
fn bot_card(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    bot: &Bot,
    range: Option<(i64, i64)>,
    record: Option<&(u32, u32, u32)>,
    selected: bool,
) -> CardOutcome {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, CARD_HEIGHT), egui::Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let radius = CornerRadius::same(theme.radius.clamp(0.0, 8.0) as u8);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, widgets::panel_fill(theme));
    let stroke = if selected {
        Stroke::new(1.5, theme.accent.c())
    } else {
        Stroke::new(1.0, theme.border.c())
    };
    painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);

    let inner_rect = rect.shrink(14.0);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner_rect)
            .layout(egui::Layout::top_down(egui::Align::Min))
            .id_salt(("bot-card-inner", bot.id)),
    );
    child.set_width(inner_rect.width());

    let mut outcome = CardOutcome {
        play: false,
        select: false,
    };
    {
        let ui = &mut child;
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
                outcome.play = true;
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
    }
    if response.clicked() {
        outcome.select = true;
    }
    outcome
}

/// Details of the selected opponent. Returns true when its Play button was
/// pressed.
fn side_panel(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    bot: &Bot,
    range: Option<(i64, i64)>,
    record: Option<&(u32, u32, u32)>,
) -> bool {
    let mut play = false;
    widgets::card(ui, theme, 16.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Selected opponent");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let tag = if bot.builtin {
                    bot.band().label()
                } else {
                    "Custom bot"
                };
                widgets::chip(ui, theme, tag, theme.text_dim.c());
            });
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new(&bot.name)
                .font(fonts::heading(19.0))
                .color(theme.text.c()),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new(&bot.tagline)
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        widgets::divider(ui, theme);
        ui.add_space(8.0);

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
        ui.add_space(8.0);

        let status = if bot.measured() {
            format!(
                "calibrated · measured {} in {} games",
                bot.measured_elo.unwrap_or(bot.reference_elo),
                bot.measured_games
            )
        } else if bot.calibrated {
            format!("map calibrated · reference setting {}", bot.reference_elo)
        } else {
            format!("provisional · reference setting {}", bot.reference_elo)
        };
        ui.label(
            RichText::new(status)
                .font(fonts::mono(10.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new(mechanism(bot, range))
                .font(fonts::mono(10.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        widgets::divider(ui, theme);
        ui.add_space(8.0);

        detail_row(ui, theme, "Style", &bot.style);
        let record_text = match record {
            Some((w, d, l)) if w + d + l > 0 => format!("{w}W {d}D {l}L"),
            _ => "No games yet".to_string(),
        };
        detail_row(ui, theme, "Record", &record_text);
        detail_row(
            ui,
            theme,
            "Reference",
            &format!("{} Stockfish", bot.reference_elo),
        );

        if !bot.builtin {
            ui.add_space(8.0);
            widgets::divider(ui, theme);
            ui.add_space(8.0);
            widgets::section_label(ui, theme, "Personality");
            ui.add_space(6.0);
            for (label, value) in personality_rows(&bot.personality) {
                detail_row(ui, theme, label, &value);
            }
        }

        ui.add_space(12.0);
        if widgets::button(ui, theme, "Play", ButtonKind::Primary).clicked() {
            play = true;
        }
    });
    play
}

/// One label/value line in the side panel.
fn detail_row(ui: &mut egui::Ui, theme: &crate::theme::Theme, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(FontId::proportional(10.5))
                .color(theme.text_dim.c()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(value)
                        .font(fonts::mono(10.5))
                        .color(theme.text.c()),
                )
                .truncate(),
            );
        });
    });
    ui.add_space(3.0);
}

/// The saved personality settings, in the order the builder edits them.
fn personality_rows(p: &Personality) -> [(&'static str, String); 8] {
    [
        ("Opening style", p.opening_style.label().to_string()),
        ("Signature", p.signature.label().to_string()),
        ("Book", p.book.label().to_string()),
        ("Aggression", format!("{:.0}%", p.aggression * 100.0)),
        (
            "Trade preference",
            format!("{:.0}%", p.trade_preference * 100.0),
        ),
        ("Endgame skill", format!("{:.0}%", p.endgame_skill * 100.0)),
        ("Blunder rate", format!("{:.1}%", p.blunder_rate * 100.0)),
        ("Thinking speed", format!("{:.2}x", p.thinking_speed)),
    ]
}

/// The call to action that opens the builder for a new custom bot.
fn create_custom_card(ui: &mut egui::Ui, theme: &crate::theme::Theme, compact: bool) -> bool {
    let mut open = false;
    widgets::card(ui, theme, 16.0, |ui| {
        widgets::section_label(ui, theme, "Create custom bot");
        ui.add_space(6.0);
        ui.label(
            RichText::new(if compact {
                "Design an opponent with its own opening style, signature and leak. Saved bots join this ladder."
            } else {
                "Design an opponent with its own opening style, aggression, signature and leak. Every saved value reaches the engine."
            })
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        if widgets::button(ui, theme, "Open builder", ButtonKind::Secondary).clicked() {
            open = true;
        }
    });
    open
}

/// Secondary route to Calibration under the side panel, so the page header has
/// one accent-free action and the rail remains the place for next steps.
fn open_calibration_button(ui: &mut egui::Ui, theme: &crate::theme::Theme) -> bool {
    let mut open = false;
    widgets::card(ui, theme, 16.0, |ui| {
        widgets::section_label(ui, theme, "Calibration");
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Run a gauntlet to replace provisional ladder numbers with measured ones.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        if widgets::button(ui, theme, "Open calibration", ButtonKind::Ghost).clicked() {
            open = true;
        }
    });
    open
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{BookChoice, OpeningStyle, SignatureTrait};

    fn bot(id: i64, elo: u32) -> Bot {
        Bot {
            id,
            name: format!("Bot {id}"),
            tagline: String::new(),
            style: "steady".into(),
            reference_elo: elo,
            chesscom: elo,
            fide: elo,
            calibrated: false,
            builtin: true,
            blunder_rate: 0.0,
            measured_elo: None,
            measured_games: 0,
            personality: Personality::neutral(),
        }
    }

    #[test]
    fn selection_falls_back_to_the_first_bot() {
        let ladder = vec![bot(4, 800), bot(7, 1200)];
        assert_eq!(resolve_selection(&ladder, Some(7)), Some(7));
        assert_eq!(resolve_selection(&ladder, Some(99)), Some(4));
        assert_eq!(resolve_selection(&ladder, None), Some(4));
        assert_eq!(resolve_selection(&[], Some(7)), None);
    }

    #[test]
    fn personality_rows_show_every_saved_setting() {
        let p = Personality {
            opening_style: OpeningStyle::GambitLover,
            aggression: 0.8,
            trade_preference: 0.25,
            endgame_skill: 0.6,
            thinking_speed: 1.5,
            blunder_rate: 0.05,
            signature: SignatureTrait::KingHunter,
            book: BookChoice::Wide,
        };
        let rows = personality_rows(&p);
        let values: Vec<&str> = rows.iter().map(|(_, v)| v.as_str()).collect();
        assert_eq!(
            values,
            vec![
                "Gambit lover",
                "King hunter",
                "Wide repertoire",
                "80%",
                "25%",
                "60%",
                "5.0%",
                "1.50x",
            ]
        );
    }

    #[test]
    fn ladder_columns_never_exceed_four() {
        assert_eq!(columns_for(300.0), 1);
        assert_eq!(columns_for(700.0), 2);
        assert_eq!(columns_for(5000.0), 4);
    }
}
