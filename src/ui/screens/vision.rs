//! F35 Vision Trainer, embedded as the Vision tab under Training.
//!
//! Three timed 60-second drills: find a named square, judge square colour, and
//! trace a knight path. Scores are stored per profile and drill in `vision_scores`.

use std::time::{Duration, Instant};

use egui::{Align, Layout, RichText, Sense, Ui, vec2};

use crate::app::App;
use crate::assets::fonts;
use crate::data::vision::VisionScore;
use crate::jobs::Job;
use crate::learn::vision::{
    VISION_ROUND_MS, VisionDrill, VisionPrompt, is_knight_step, next_seed, prompt_for,
    square_is_light, square_name,
};
use crate::theme::Theme;
use crate::ui::widgets::{self, ButtonKind};

struct ScoresData {
    drill: VisionDrill,
    scores: Vec<VisionScore>,
}

type ScoresJob = Job<Result<ScoresData, String>>;

pub struct VisionUi {
    drill: VisionDrill,
    scores: Vec<VisionScore>,
    scores_key: Option<(u64, i64, VisionDrill)>,
    loading: bool,
    job: Option<ScoresJob>,
    save_job: Option<Job<Result<u32, String>>>,
    error: Option<String>,

    active: bool,
    started: Option<Instant>,
    ends_at: Option<Instant>,
    seed: u64,
    prompt: VisionPrompt,
    score: u32,
    answered: u32,
    knight_at: Option<String>,
    knight_steps: Vec<String>,
    feedback: Option<(String, bool)>,
    saved: bool,
    last_best: Option<u32>,
    typed_square: String,
}

impl Default for VisionUi {
    fn default() -> Self {
        Self {
            drill: VisionDrill::Coordinate,
            scores: Vec::new(),
            scores_key: None,
            loading: false,
            job: None,
            save_job: None,
            error: None,
            active: false,
            started: None,
            ends_at: None,
            seed: 0x5eed_1234,
            prompt: prompt_for(VisionDrill::Coordinate, 0x5eed_1234),
            score: 0,
            answered: 0,
            knight_at: None,
            knight_steps: Vec::new(),
            feedback: None,
            saved: true,
            last_best: None,
            typed_square: String::new(),
        }
    }
}

impl VisionUi {
    #[cfg(test)]
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Harness-only: true once the score query has settled.
    pub(crate) fn perf_ready(&self) -> bool {
        self.job.is_none() && self.save_job.is_none() && !self.loading
    }

    /// Harness-only: start a timed round without a pointer click.
    pub(crate) fn perf_start(&mut self) {
        self.start_round();
    }

    fn select_drill(&mut self, drill: VisionDrill) {
        if drill == self.drill {
            return;
        }
        self.drill = drill;
        self.active = false;
        self.ends_at = None;
        self.saved = true;
        self.feedback = None;
        self.typed_square.clear();
        self.seed = self.seed.wrapping_add(17);
        self.next_prompt();
        self.scores_key = None;
    }

    fn start_round(&mut self) {
        let now = Instant::now();
        self.active = true;
        self.saved = false;
        self.started = Some(now);
        self.ends_at = Some(now + Duration::from_millis(VISION_ROUND_MS as u64));
        self.score = 0;
        self.answered = 0;
        self.last_best = None;
        self.feedback = None;
        self.seed = self.seed.wrapping_add(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1),
        );
        self.next_prompt();
    }

    fn next_prompt(&mut self) {
        self.seed = next_seed(self.seed);
        self.prompt = prompt_for(self.drill, self.seed);
        self.knight_at = self.prompt.start.clone();
        self.knight_steps.clear();
    }

    fn finish_round(&mut self, app: &mut App) {
        if !self.active && self.saved {
            return;
        }
        self.active = false;
        self.ends_at = None;
        if self.saved {
            return;
        }
        self.saved = true;
        let duration = self
            .started
            .map(|s| s.elapsed().as_millis().clamp(0, u128::from(u32::MAX)) as u32)
            .unwrap_or(VISION_ROUND_MS as u32);
        let profile = app.active_profile;
        let drill = self.drill.key();
        let score = self.score;
        let correct = self.score;
        let answered = self.answered.max(self.score);
        self.save_job = Some(app.db_job(move |db| {
            db.save_vision_score(profile, drill, score, correct, answered, duration)
                .map_err(|e| format!("Could not save the vision score: {e}"))
        }));
        self.scores_key = None;
    }

    fn ensure_scores(&mut self, app: &mut App) {
        if self.job.is_some() || self.save_job.is_some() {
            return;
        }
        let rev = crate::data::mutation_generation();
        let key = (rev, app.active_profile, self.drill);
        if self.scores_key == Some(key) {
            return;
        }
        self.scores_key = Some(key);
        self.loading = true;
        let profile = app.active_profile;
        let drill = self.drill;
        self.job = Some(app.db_job(move |db| {
            let scores = db
                .vision_scores(profile, drill.key(), 5)
                .map_err(|e| format!("Could not read vision scores: {e}"))?;
            Ok(ScoresData { drill, scores })
        }));
    }

    fn pump(&mut self) {
        if let Some(job) = self.save_job.as_mut()
            && let Some(result) = job.poll()
        {
            self.save_job = None;
            match result {
                Ok(best) => {
                    self.last_best = Some(best);
                    self.error = None;
                }
                Err(e) => self.error = Some(e),
            }
        }
        if let Some(job) = self.job.as_mut()
            && let Some(result) = job.poll()
        {
            self.job = None;
            self.loading = false;
            match result {
                Ok(data) => {
                    if data.drill == self.drill {
                        self.scores = data.scores;
                    }
                    self.error = None;
                }
                Err(e) => {
                    self.error = Some(e);
                }
            }
        }
    }

    fn answer(&mut self, correct: bool, app: &mut App) {
        if !self.active {
            return;
        }
        self.answered = self.answered.saturating_add(1);
        if correct {
            self.score = self.score.saturating_add(1);
            self.feedback = Some(("Correct.".into(), true));
            self.next_prompt();
        } else {
            self.feedback = Some(("Not that one. Try again.".into(), false));
        }
        let _ = app;
    }

    fn click_square(&mut self, square: &str, app: &mut App) {
        if !self.active {
            return;
        }
        match self.drill {
            VisionDrill::Coordinate => {
                let correct = square.eq_ignore_ascii_case(&self.prompt.target);
                self.answer(correct, app);
            }
            VisionDrill::SquareColour => {
                // The colour buttons are the answer path; ignore grid clicks.
                let _ = square;
            }
            VisionDrill::KnightPath => {
                let Some(current) = self.knight_at.clone() else {
                    return;
                };
                if !is_knight_step(&current, square) {
                    self.feedback = Some((
                        format!("{square} is not a knight move from {current}."),
                        false,
                    ));
                    return;
                }
                if self.knight_steps.contains(&square.to_string()) {
                    self.feedback = Some(("That square is already in the path.".into(), false));
                    return;
                }
                self.knight_steps.push(square.to_string());
                self.knight_at = Some(square.to_string());
                if square.eq_ignore_ascii_case(&self.prompt.target) {
                    self.answer(true, app);
                } else {
                    self.feedback = Some(("Good move. Keep going.".into(), true));
                }
            }
        }
    }

    fn submit_typed(&mut self, text: &str, app: &mut App) {
        let square = text.trim().to_ascii_lowercase();
        if square.len() != 2 {
            self.feedback = Some(("Type a square such as e4.".into(), false));
            return;
        }
        match self.drill {
            VisionDrill::SquareColour => {
                let light = matches!(square.as_str(), "l" | "light");
                let dark = matches!(square.as_str(), "d" | "dark");
                if !light && !dark {
                    self.feedback = Some(("Type Light or Dark.".into(), false));
                    return;
                }
                let correct = square_is_light(&self.prompt.target) == Some(light);
                self.answer(correct, app);
            }
            _ => self.click_square(&square, app),
        }
    }
}

fn draw_grid(
    ui: &mut Ui,
    theme: &Theme,
    board_theme: &Theme,
    state: &mut VisionUi,
    pending: &mut Vec<String>,
) {
    let cell = 36.0;
    let label = 16.0;
    let gap = 2.0;
    let board_w = label + 8.0 * (cell + gap) + 8.0;
    ui.allocate_ui_with_layout(vec2(board_w, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.horizontal(|ui| {
            ui.add_space(label);
            for file in 0..8 {
                let text = ((b'a' + file as u8) as char).to_string();
                ui.allocate_ui_with_layout(
                    vec2(cell + gap, 14.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(
                            RichText::new(text)
                                .font(fonts::mono(10.0))
                                .color(theme.text_dim.c()),
                        );
                    },
                );
            }
        });
        for rank in (0..8).rev() {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(label, cell),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(
                            RichText::new((rank + 1).to_string())
                                .font(fonts::mono(10.0))
                                .color(theme.text_dim.c()),
                        );
                    },
                );
                for file in 0..8 {
                    let index = rank * 8 + file;
                    let name = square_name(index);
                    let light = (file + rank) % 2 == 1;
                    let base = if light {
                        board_theme.board_light.c()
                    } else {
                        board_theme.board_dark.c()
                    };
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(cell, cell),
                        if state.active {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    let mut colour = base;
                    let current = state
                        .knight_at
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case(&name));
                    let target = state.prompt.target.eq_ignore_ascii_case(&name)
                        && state.drill == VisionDrill::KnightPath
                        && state.knight_steps.last().is_some();
                    if current {
                        colour = theme.accent.c();
                    } else if target {
                        colour = theme.good.c();
                    } else if response.hovered() && state.active {
                        colour = base.gamma_multiply(1.12);
                    }
                    ui.painter()
                        .rect_filled(rect, egui::CornerRadius::same(2), colour);
                    if response.clicked() {
                        pending.push(name);
                    }
                }
                ui.add_space(gap);
            });
            ui.add_space(gap);
        }
    });
}

/// Keyboard action for Vision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisionKey {
    StartStop,
    Drill(usize),
    Light,
    Dark,
}

pub fn handle_shortcut(app: &mut App, key: VisionKey) {
    let mut state = std::mem::take(&mut app.vision_ui);
    match key {
        VisionKey::StartStop => {
            if state.active {
                state.finish_round(app);
            } else {
                state.start_round();
            }
        }
        VisionKey::Drill(index) => {
            state.select_drill(VisionDrill::from_index(index));
        }
        VisionKey::Light | VisionKey::Dark => {
            if state.active && state.drill == VisionDrill::SquareColour {
                let want_light = matches!(key, VisionKey::Light);
                let correct = square_is_light(&state.prompt.target) == Some(want_light);
                state.answer(correct, app);
            }
        }
    }
    app.vision_ui = state;
}

/// Escape ends an active Vision round; returns false when the Training screen
/// should handle Escape itself (leaving the tab).
pub fn handle_escape(app: &mut App) -> bool {
    let mut state = std::mem::take(&mut app.vision_ui);
    let consumed = if state.active {
        state.finish_round(app);
        true
    } else {
        false
    };
    app.vision_ui = state;
    consumed
}

pub fn draw(app: &mut App, ui: &mut Ui) {
    let theme = app.theme().clone();
    let board_theme = app.board_theme();
    let mut state = std::mem::take(&mut app.vision_ui);
    state.pump();
    state.ensure_scores(app);
    state.pump();

    if state.active && state.ends_at.is_some_and(|end| Instant::now() >= end) {
        state.finish_round(app);
    }
    if state.active {
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }

    widgets::card(ui, &theme, 18.0, |ui| {
        ui.horizontal_wrapped(|ui| {
            widgets::section_label(ui, &theme, "Vision trainer");
            widgets::chip(ui, &theme, "60 second rounds", theme.accent.c());
            if let Some(best) = state.scores.first() {
                widgets::chip(ui, &theme, &format!("Best {}", best.score), theme.good.c());
            }
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new("Train board vision: find squares instantly, name square colours and trace knight paths. Scores are saved per profile.")
                .font(fonts::prose(12.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        let mut drill_idx = state.drill.index();
        if widgets::segmented(
            ui,
            &theme,
            egui::Id::unique("vision-drills"),
            &["Find the square", "Square colour", "Knight path"],
            &mut drill_idx,
        ) {
            state.select_drill(VisionDrill::from_index(drill_idx));
        }
        ui.add_space(10.0);

        let remaining = state
            .ends_at
            .map(|end| end.saturating_duration_since(Instant::now()).as_secs_f32())
            .unwrap_or(0.0);
        ui.horizontal_wrapped(|ui| {
            widgets::chip(
                ui,
                &theme,
                &format!("{:.0}s left", remaining.ceil()),
                if state.active && remaining <= 10.0 {
                    theme.bad.c()
                } else {
                    theme.text_dim.c()
                },
            );
            widgets::chip(
                ui,
                &theme,
                &format!("Score {}", state.score),
                theme.text.c(),
            );
            widgets::chip(
                ui,
                &theme,
                &format!("Answered {}", state.answered),
                theme.text_dim.c(),
            );
            if !state.active {
                let label = if state.started.is_some() && state.saved {
                    "Play again"
                } else {
                    "Start 60s drill"
                };
                if widgets::button(ui, &theme, label, ButtonKind::Primary).clicked() {
                    state.start_round();
                }
            } else if widgets::button(ui, &theme, "Stop", ButtonKind::Ghost).clicked() {
                state.finish_round(app);
            }
        });
        if let Some(error) = state.error.clone() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(error)
                    .font(fonts::prose(11.5))
                    .color(theme.bad.c()),
            );
        }
        ui.add_space(8.0);
        widgets::divider(ui, &theme);
        ui.add_space(10.0);

        let prompt_text = match state.drill {
            VisionDrill::Coordinate => format!("Find {}", state.prompt.target),
            VisionDrill::SquareColour => format!("Is {} light or dark?", state.prompt.target),
            VisionDrill::KnightPath => format!(
                "Knight path: {} to {} · at {}{}",
                state.prompt.start.as_deref().unwrap_or("?"),
                state.prompt.target,
                state.knight_at.as_deref().unwrap_or("?"),
                if state.knight_steps.is_empty() {
                    String::new()
                } else {
                    format!(" · {} moves", state.knight_steps.len())
                }
            ),
        };
        ui.label(
            RichText::new(prompt_text)
                .font(fonts::heading(16.0))
                .color(theme.text.c()),
        );
        if !state.active {
            ui.add_space(4.0);
            ui.label(
                RichText::new("Press Start 60s drill to begin.")
                    .font(fonts::prose(11.5))
                    .color(theme.text_dim.c()),
            );
        }
        ui.add_space(8.0);

        let mut clicked_squares = Vec::new();
        if state.drill != VisionDrill::SquareColour {
            draw_grid(ui, &theme, &board_theme, &mut state, &mut clicked_squares);
        } else {
            ui.horizontal(|ui| {
                if widgets::button(ui, &theme, "Light", ButtonKind::Secondary).clicked() {
                    let correct = square_is_light(&state.prompt.target) == Some(true);
                    state.answer(correct, app);
                }
                if widgets::button(ui, &theme, "Dark", ButtonKind::Secondary).clicked() {
                    let correct = square_is_light(&state.prompt.target) == Some(false);
                    state.answer(correct, app);
                }
            });
        }
        for square in clicked_squares {
            state.click_square(&square, app);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let hint = match state.drill {
                VisionDrill::SquareColour => "Type Light or Dark, then Enter",
                VisionDrill::KnightPath => "Type the next square, then Enter",
                VisionDrill::Coordinate => "Type the square, then Enter",
            };
            let response =
                widgets::text_field_sized(ui, &theme, &mut state.typed_square, hint, false, 220.0);
            let submitted = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let typed = state.typed_square.trim().to_string();
            let button = widgets::button(ui, &theme, "Answer", ButtonKind::Secondary).clicked();
            if (submitted || button) && !typed.is_empty() {
                state.submit_typed(&typed, app);
                state.typed_square.clear();
            }
        });

        if let Some((text, ok)) = state.feedback.clone() {
            ui.add_space(6.0);
            ui.label(RichText::new(text).font(fonts::prose(12.0)).color(if ok {
                theme.good.c()
            } else {
                theme.bad.c()
            }));
        }
        if state.started.is_some() && !state.active && state.saved {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "Round saved: {} correct out of {} answered.",
                    state.score,
                    state.answered.max(state.score)
                ))
                .font(fonts::prose(12.0))
                .color(theme.good.c()),
            );
        }
    });

    ui.add_space(widgets::GAP);
    widgets::card(ui, &theme, 18.0, |ui| {
        widgets::section_label(ui, &theme, &format!("{} high scores", state.drill.title()));
        ui.add_space(8.0);
        if state.loading && state.scores.is_empty() {
            ui.spinner();
        } else if state.scores.is_empty() {
            ui.label(
                RichText::new("No scores yet for this drill. Finish a 60 second round to set one.")
                    .font(fonts::prose(12.0))
                    .color(theme.text_dim.c()),
            );
        } else {
            for (i, score) in state.scores.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{}. {}", i + 1, score.score))
                            .font(fonts::mono(12.0))
                            .color(theme.text.c()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} correct of {} · {:.0}s",
                                score.correct,
                                score.answered,
                                score.duration_ms as f32 / 1000.0
                            ))
                            .font(fonts::mono(10.5))
                            .color(theme.text_dim.c()),
                        );
                    });
                });
            }
        }
    });

    app.vision_ui = state;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vision_state_defaults_to_coordinate_and_starts_saved() {
        let state = VisionUi::default();
        assert_eq!(state.drill, VisionDrill::Coordinate);
        assert!(state.saved);
        assert!(!state.active);
    }
}
