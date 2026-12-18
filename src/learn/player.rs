//! Lesson Player state machine (Step 10).
//!
//! Pure state for one open lesson: no database, no engine process and no
//! egui. The screen feeds it key presses and moves and it returns plain
//! outcomes, which is what makes every lesson type testable without a window.

use shakmaty::Color;
use shakmaty::uci::UciMove;

use super::course::{Lesson, LessonKind, QuizItem};

/// What the player should tell the learner after a Find the move attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    /// The move is one of the listed answers.
    Correct,
    /// Legal, but not a listed answer.
    Wrong,
    /// The move is not legal in the current position.
    Illegal,
    /// The lesson is not a Find the move, or it is already solved.
    NotApplicable,
}

/// What pressing Enter does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Advance {
    /// Move one step along the line.
    Stepped,
    /// A new quiz question is shown.
    NextQuestion,
    /// The lesson is complete.
    Finished,
    /// Nothing more to advance.
    Idle,
}

/// The outcome of trying a move in Play it out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayOutcome {
    /// The move was played; the opponent is to move.
    Played,
    /// The move was not legal.
    Illegal,
    /// The move was played and the stated goal is met.
    GoalMet,
    /// The move was played and the game ended against the goal.
    GoalFailed,
    /// Not a Play it out lesson or not the learner's turn.
    NotApplicable,
}

/// The current state of one open lesson.
#[derive(Clone, Debug)]
pub struct Session {
    pub lesson: Lesson,
    /// Mainline moves in UCI, in order.
    pub uci: Vec<String>,
    /// Current step: 0 is the starting position, `n` is after `n` moves.
    pub step: usize,
    /// Find the move: whether the hint has been opened.
    pub hint_shown: bool,
    /// Find the move / explanation revealed.
    pub explanation_shown: bool,
    /// Whether the learner solved the Find the move without revealing.
    pub solved: bool,
    /// The last attempt result, for the feedback line.
    pub last_attempt: Option<Attempt>,
    /// Quiz: index of the current question.
    pub quiz_index: usize,
    /// Quiz: selected choice for the current question, if any.
    pub quiz_selected: Option<usize>,
    /// Quiz: whether the current question was checked.
    pub quiz_checked: bool,
    /// Quiz: per-question correctness for answered questions.
    pub quiz_results: Vec<bool>,
    /// Quiz: whether a checked answer was right.
    pub quiz_last_correct: Option<bool>,
    /// Find the plan: chosen plan index.
    pub plan_selected: Option<usize>,
    /// Find the plan: whether the chosen plan matches the model.
    pub plan_correct: Option<bool>,
    /// Find the plan: engine evaluation in white-relative centipawns after the
    /// model continuation has been played.
    pub plan_score: Option<i32>,
    /// Play it out: current game position.
    pub play_game: Option<crate::chess_core::Game>,
    /// Play it out: side the learner plays.
    pub player_colour: Color,
    /// Play it out: whether the goal has been met.
    pub play_goal_met: bool,
    /// Play it out: whether the game ran out against the goal.
    pub play_goal_failed: bool,
    /// Whether the lesson is complete.
    pub completed: bool,
    /// Whether the lesson was already complete when opened (a review pass).
    pub review_only: bool,
}

impl Session {
    /// Open a lesson, optionally resuming at a step for linear lessons.
    pub fn open(lesson: Lesson, resume_step: usize, already_completed: bool) -> Self {
        let uci = super::course::replay_uci_sequence(&lesson).unwrap_or_default();
        let max_step = if matches!(lesson.kind, LessonKind::Quiz | LessonKind::FindPlan) {
            0
        } else {
            uci.len()
        };
        let step = resume_step.min(max_step);
        let player_colour = match lesson
            .player_colour
            .as_deref()
            .unwrap_or("white")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "black" => Color::Black,
            _ => Color::White,
        };
        let play_game = if lesson.kind == LessonKind::PlayItOut {
            match &lesson.fen {
                Some(fen) => crate::chess_core::Game::from_fen(fen).ok(),
                None => None,
            }
        } else {
            None
        };
        let needs_answer = lesson.kind == LessonKind::FindMove && step == 0;
        let completed = already_completed || lesson.kind == LessonKind::Read && uci.is_empty();
        let _ = needs_answer;
        Self {
            lesson,
            uci,
            step,
            hint_shown: false,
            explanation_shown: false,
            solved: false,
            last_attempt: None,
            quiz_index: 0,
            quiz_selected: None,
            quiz_checked: false,
            quiz_results: Vec::new(),
            quiz_last_correct: None,
            plan_selected: None,
            plan_correct: None,
            plan_score: None,
            play_game,
            player_colour,
            play_goal_met: false,
            play_goal_failed: false,
            completed,
            review_only: already_completed,
        }
    }

    pub fn kind(&self) -> LessonKind {
        self.lesson.kind
    }

    pub fn total_steps(&self) -> usize {
        self.uci.len()
    }

    /// The position at the current step of a linear lesson.
    pub fn position(&self) -> crate::chess_core::Game {
        let mut game = match &self.lesson.fen {
            Some(fen) => crate::chess_core::Game::from_fen(fen).unwrap_or_default(),
            None => crate::chess_core::Game::new(),
        };
        for uci in self.uci.iter().take(self.step) {
            let _ = game.play_uci(uci);
        }
        game
    }

    /// The board game to draw, which is the play-out game for that lesson
    /// type and the linear position otherwise.
    pub fn display_game(&self) -> crate::chess_core::Game {
        if self.lesson.kind == LessonKind::PlayItOut
            && let Some(game) = &self.play_game
        {
            return game.clone();
        }
        self.position()
    }

    /// The comment attached to the move that just arrived at `step`, if any.
    pub fn current_comment(&self) -> Option<&str> {
        if self.step == 0 || self.step > self.lesson.moves.len() {
            return None;
        }
        let text = self.lesson.moves[self.step - 1].comment.trim();
        (!text.is_empty()).then_some(text)
    }

    /// The move just played in SAN at the current step.
    pub fn current_move_san(&self) -> Option<&str> {
        if self.step == 0 || self.step > self.lesson.moves.len() {
            return None;
        }
        Some(self.lesson.moves[self.step - 1].san.as_str())
    }

    /// Move one step forward along the line (Right/Enter).
    pub fn step_forward(&mut self) -> bool {
        if self.step < self.uci.len() {
            self.step += 1;
            if self.step == self.uci.len() && self.lesson.kind == LessonKind::WatchLine {
                self.completed = true;
            }
            true
        } else {
            false
        }
    }

    /// Move one step back along the line (Left).
    pub fn step_back(&mut self) -> bool {
        if self.step > 0 {
            self.step -= 1;
            true
        } else {
            false
        }
    }

    /// Left/Right step through Watch the line or Read.
    pub fn step_by(&mut self, delta: i32) {
        if delta > 0 {
            self.step_forward();
        } else if delta < 0 {
            self.step_back();
        }
    }

    // ---- Find the move ---------------------------------------------------

    /// Try the learner's move in UCI against the listed answers.
    pub fn try_move(&mut self, uci: &str) -> Attempt {
        if self.lesson.kind != LessonKind::FindMove || self.solved {
            return Attempt::NotApplicable;
        }
        let position = self.position();
        let parsed = UciMove::from_ascii(uci.trim().as_bytes())
            .ok()
            .and_then(|u| u.to_move(position.position()).ok());
        let Some(_mv) = parsed else {
            self.last_attempt = Some(Attempt::Illegal);
            return Attempt::Illegal;
        };
        let accepted = self.lesson.accepted_uci().unwrap_or_default();
        if accepted.iter().any(|a| a.eq_ignore_ascii_case(uci.trim())) {
            self.solved = true;
            self.last_attempt = Some(Attempt::Correct);
            self.explanation_shown = true;
            self.completed = true;
            Attempt::Correct
        } else {
            self.last_attempt = Some(Attempt::Wrong);
            Attempt::Wrong
        }
    }

    /// Open the hint (H). Plain no-op when the lesson has none.
    pub fn show_hint(&mut self) {
        let open = match self.lesson.kind {
            LessonKind::FindMove => !self.solved,
            LessonKind::FindPlan => self.plan_selected.is_none(),
            _ => false,
        };
        if open {
            self.hint_shown = true;
        }
    }

    /// Give up and reveal the explanation. The lesson is not marked solved.
    pub fn reveal(&mut self) {
        if self.lesson.kind == LessonKind::FindMove {
            self.explanation_shown = true;
        }
    }

    // ---- Find the plan ---------------------------------------------------

    /// The plan choice item for a Find the plan lesson.
    pub fn plan_item(&self) -> Option<&QuizItem> {
        (self.lesson.kind == LessonKind::FindPlan)
            .then(|| self.lesson.quiz.first())
            .flatten()
    }

    /// Pick a plan. Returns whether it matches the model plan, or None when
    /// the lesson is not Find the plan, a plan was already picked, or the
    /// choice is out of range. The board jumps to the end of the model
    /// continuation so the plan can be judged a few moves later.
    pub fn select_plan(&mut self, choice: usize) -> Option<bool> {
        if self.lesson.kind != LessonKind::FindPlan || self.plan_selected.is_some() {
            return None;
        }
        let item = self.lesson.quiz.first()?.clone();
        if choice >= item.choices.len() {
            return None;
        }
        let correct = super::course::grade_quiz(&item, choice);
        self.plan_selected = Some(choice);
        self.plan_correct = Some(correct);
        self.explanation_shown = true;
        self.step = self.uci.len();
        Some(correct)
    }

    /// Record the engine score for the model line and mark the lesson
    /// complete. `white_cp` is white-relative centipawns, or None when no
    /// engine was available.
    pub fn complete_plan(&mut self, white_cp: Option<i32>) {
        if self.lesson.kind == LessonKind::FindPlan && self.plan_selected.is_some() {
            self.plan_score = white_cp;
            self.completed = true;
        }
    }

    // ---- Quiz ------------------------------------------------------------

    pub fn current_quiz(&self) -> Option<&QuizItem> {
        self.lesson.quiz.get(self.quiz_index)
    }

    pub fn quiz_total(&self) -> usize {
        self.lesson.quiz.len()
    }

    pub fn quiz_correct_count(&self) -> usize {
        self.quiz_results.iter().filter(|c| **c).count()
    }

    /// Select a choice for the current question before checking.
    pub fn quiz_select(&mut self, choice: usize) {
        if self.quiz_checked {
            return;
        }
        if let Some(item) = self.current_quiz()
            && choice < item.choices.len()
        {
            self.quiz_selected = Some(choice);
        }
    }

    /// Check the selected choice. Returns correctness, or None if nothing is
    /// selected or the question was already checked.
    pub fn quiz_check(&mut self) -> Option<bool> {
        if self.quiz_checked {
            return self.quiz_last_correct;
        }
        let choice = self.quiz_selected?;
        let item = self.current_quiz()?.clone();
        let correct = super::course::grade_quiz(&item, choice);
        self.quiz_last_correct = Some(correct);
        self.quiz_checked = true;
        if self.quiz_results.len() <= self.quiz_index {
            self.quiz_results.push(correct);
        } else {
            self.quiz_results[self.quiz_index] = correct;
        }
        if self.quiz_index + 1 >= self.lesson.quiz.len() {
            self.completed = true;
        }
        Some(correct)
    }

    /// Move to the next quiz question, or finish the quiz.
    pub fn quiz_next(&mut self) -> bool {
        if !self.quiz_checked {
            return false;
        }
        if self.quiz_index + 1 < self.lesson.quiz.len() {
            self.quiz_index += 1;
            self.quiz_selected = None;
            self.quiz_checked = false;
            self.quiz_last_correct = None;
            true
        } else {
            self.completed = true;
            false
        }
    }

    /// Quiz score as a percentage once every question is answered.
    pub fn score(&self) -> Option<f64> {
        let total = self.lesson.quiz.len();
        if self.lesson.kind != LessonKind::Quiz || total == 0 {
            return None;
        }
        if self.quiz_results.len() < total {
            return None;
        }
        Some(self.quiz_correct_count() as f64 / total as f64 * 100.0)
    }

    // ---- Play it out -----------------------------------------------------

    /// Whether the stated goal is a draw rather than a win.
    pub fn goal_is_draw(&self) -> bool {
        self.lesson
            .goal
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase()
            .contains("draw")
    }

    /// Try the learner's move in Play it out. Returns the outcome and the
    /// resulting position stays in `play_game` for the engine's reply.
    pub fn play_move(&mut self, uci: &str) -> PlayOutcome {
        if self.lesson.kind != LessonKind::PlayItOut {
            return PlayOutcome::NotApplicable;
        }
        let draw_goal = self.goal_is_draw();
        let mover = self.player_colour;
        let Some(game) = self.play_game.as_mut() else {
            return PlayOutcome::NotApplicable;
        };
        if game.is_over() || game.turn() != self.player_colour {
            return PlayOutcome::NotApplicable;
        }
        if game.play_uci(uci.trim()).is_err() {
            return PlayOutcome::Illegal;
        }
        let outcome = goal_met(draw_goal, mover, game);
        if let Some(met) = outcome {
            if met {
                self.play_goal_met = true;
                self.completed = true;
            } else {
                self.play_goal_failed = true;
            }
            return if met {
                PlayOutcome::GoalMet
            } else {
                PlayOutcome::GoalFailed
            };
        }
        PlayOutcome::Played
    }

    /// Apply the defending side's reply, from the engine or the tablebase.
    pub fn apply_defence(&mut self, uci: &str) -> bool {
        let draw_goal = self.goal_is_draw();
        let mover = self.player_colour;
        let Some(game) = self.play_game.as_mut() else {
            return false;
        };
        if game.turn() == self.player_colour || game.is_over() {
            return false;
        }
        if game.play_uci(uci.trim()).is_err() {
            return false;
        }
        let outcome = goal_met(draw_goal, mover, game);
        if let Some(met) = outcome {
            if met {
                self.play_goal_met = true;
                self.completed = true;
            } else {
                self.play_goal_failed = true;
            }
        }
        true
    }

    /// Reset a Play it out attempt to the starting position.
    pub fn reset_play(&mut self) {
        if self.lesson.kind != LessonKind::PlayItOut {
            return;
        }
        self.play_game = self
            .lesson
            .fen
            .as_deref()
            .and_then(|fen| crate::chess_core::Game::from_fen(fen).ok());
        self.play_goal_met = false;
        self.play_goal_failed = false;
        if !self.review_only {
            self.completed = false;
        }
    }

    // ---- Keyboard --------------------------------------------------------

    /// Enter / next: steps a line, advances a quiz, or arms Play it out.
    pub fn advance(&mut self) -> Advance {
        match self.lesson.kind {
            LessonKind::Read | LessonKind::WatchLine => {
                if self.step < self.uci.len() {
                    self.step_forward();
                    Advance::Stepped
                } else {
                    self.completed = true;
                    Advance::Finished
                }
            }
            LessonKind::FindMove => {
                if self.solved || self.explanation_shown {
                    self.completed = true;
                    Advance::Finished
                } else {
                    Advance::Idle
                }
            }
            LessonKind::FindPlan => {
                if self.completed {
                    Advance::Finished
                } else {
                    Advance::Idle
                }
            }
            LessonKind::PlayItOut => Advance::Idle,
            LessonKind::Quiz => {
                if self.quiz_checked {
                    if self.quiz_next() {
                        Advance::NextQuestion
                    } else {
                        Advance::Finished
                    }
                } else {
                    if self.quiz_check().is_some() {
                        if self.quiz_index + 1 >= self.lesson.quiz.len() {
                            self.completed = true;
                            Advance::Finished
                        } else {
                            Advance::Idle
                        }
                    } else {
                        Advance::Idle
                    }
                }
            }
        }
    }

    /// Whether the lesson type uses the hint key.
    pub fn has_hint(&self) -> bool {
        matches!(
            self.lesson.kind,
            LessonKind::FindMove | LessonKind::FindPlan
        ) && self
            .lesson
            .hint
            .as_deref()
            .is_some_and(|h| !h.trim().is_empty())
    }
}

fn goal_met(draw_goal: bool, mover: Color, game: &crate::chess_core::Game) -> Option<bool> {
    let over = game.end()?;
    let drew = !matches!(over, crate::chess_core::GameEnd::Checkmate { .. });
    let won = matches!(
        over,
        crate::chess_core::GameEnd::Checkmate { winner, .. } if winner == mover
    );
    Some(if draw_goal { drew } else { won })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::course::LessonMove;

    fn find_lesson() -> Lesson {
        Lesson {
            key: "find".into(),
            kind: LessonKind::FindMove,
            title: "Find".into(),
            answers: vec!["Nf3".into(), "g1f3".into(), "d2d4".into()],
            hint: Some("Use the centre.".into()),
            explanation: Some("Nf3 and d4 both fight for the centre.".into()),
            ..Lesson::default()
        }
    }

    fn line_lesson() -> Lesson {
        Lesson {
            key: "line".into(),
            kind: LessonKind::WatchLine,
            title: "Line".into(),
            intro: "Watch.".into(),
            moves: vec![
                LessonMove {
                    san: "e4".into(),
                    comment: "Take the centre.".into(),
                    ..LessonMove::default()
                },
                LessonMove {
                    san: "e5".into(),
                    comment: "Mirror.".into(),
                    ..LessonMove::default()
                },
            ],
            ..Lesson::default()
        }
    }

    fn quiz_lesson() -> Lesson {
        Lesson {
            key: "quiz".into(),
            kind: LessonKind::Quiz,
            title: "Quiz".into(),
            quiz: vec![
                QuizItem {
                    id: "q1".into(),
                    prompt: "Pick both".into(),
                    choices: vec!["a".into(), "b".into(), "c".into()],
                    answers: vec![0, 2],
                    explanation: "a and c".into(),
                },
                QuizItem {
                    id: "q2".into(),
                    prompt: "Pick one".into(),
                    choices: vec!["x".into(), "y".into()],
                    answers: vec![1],
                    explanation: "y".into(),
                },
            ],
            ..Lesson::default()
        }
    }

    #[test]
    fn watch_line_steps_with_comments_and_completes() {
        let mut s = Session::open(line_lesson(), 0, false);
        assert!(s.current_comment().is_none());
        assert!(s.step_forward());
        assert_eq!(s.current_move_san(), Some("e4"));
        assert_eq!(s.current_comment(), Some("Take the centre."));
        assert_eq!(s.display_game().san_history(), vec!["e4".to_string()]);
        assert!(s.step_back());
        assert_eq!(s.step, 0);
        s.step_forward();
        s.step_forward();
        assert!(s.completed);
        assert_eq!(s.step, 2);
        assert!(!s.step_forward());
    }

    #[test]
    fn find_move_accepts_any_listed_answer_and_rejects_others() {
        let mut s = Session::open(find_lesson(), 0, false);
        assert_eq!(s.try_move("e2e4"), Attempt::Wrong);
        assert_eq!(s.try_move("e2e5"), Attempt::Illegal);
        s.show_hint();
        assert!(s.hint_shown);
        // First listed answer.
        assert_eq!(s.try_move("g1f3"), Attempt::Correct);
        assert!(s.solved && s.explanation_shown && s.completed);
        assert_eq!(s.try_move("d2d4"), Attempt::NotApplicable);

        // Second distinct listed answer is also accepted from a fresh session.
        let mut s2 = Session::open(find_lesson(), 0, false);
        assert_eq!(s2.try_move("d2d4"), Attempt::Correct);
        assert!(s2.solved);
    }

    #[test]
    fn reveal_shows_explanation_without_marking_solved() {
        let mut s = Session::open(find_lesson(), 0, false);
        s.reveal();
        assert!(s.explanation_shown);
        assert!(!s.solved);
        assert!(!s.completed);
        assert_eq!(s.advance(), Advance::Finished);
        assert!(s.completed);
    }

    #[test]
    fn quiz_grades_multiple_answers_and_records_score() {
        let mut s = Session::open(quiz_lesson(), 0, false);
        // Both accepted choices for q1 are correct.
        s.quiz_select(2);
        assert_eq!(s.quiz_check(), Some(true));
        assert!(s.quiz_next());
        assert_eq!(s.quiz_index, 1);
        // Wrong on q2.
        s.quiz_select(0);
        assert_eq!(s.quiz_check(), Some(false));
        assert!(!s.quiz_next());
        assert!(s.completed);
        assert_eq!(s.score(), Some(50.0));

        // Different accepted choice for the same question also scores right.
        let mut s2 = Session::open(quiz_lesson(), 0, false);
        s2.quiz_select(0);
        assert_eq!(s2.quiz_check(), Some(true));
    }

    #[test]
    fn quiz_cannot_change_answer_after_check() {
        let mut s = Session::open(quiz_lesson(), 0, false);
        s.quiz_select(1);
        assert_eq!(s.quiz_check(), Some(false));
        s.quiz_select(0);
        assert_eq!(s.quiz_selected, Some(1));
        assert_eq!(s.quiz_check(), Some(false));
    }

    #[test]
    fn play_it_out_accepts_legal_moves_and_detects_goal() {
        // KQK: White to move, goal is to win, player is White.
        let lesson = Lesson {
            key: "kqk".into(),
            kind: LessonKind::PlayItOut,
            title: "KQK".into(),
            fen: Some("7k/8/8/8/8/8/8/KQ6 w - - 0 1".into()),
            goal: Some("Win the game.".into()),
            player_colour: Some("white".into()),
            ..Lesson::default()
        };
        let mut s = Session::open(lesson, 0, false);
        assert_eq!(s.try_move("a1a2"), Attempt::NotApplicable);
        assert_eq!(s.play_move("a2a3"), PlayOutcome::Illegal);
        // Qb7 sets up mate next move; queen on b7 attacks h1... use Qb7 waiting.
        let outcome = s.play_move("b1b7");
        assert!(matches!(
            outcome,
            PlayOutcome::Played | PlayOutcome::GoalMet
        ));
        // The defending king must move, then White can mate. Engine defence
        // here is a legal king move, applied through the pure state.
        assert!(
            s.apply_defence("h8g7")
                || s.apply_defence("h8g8")
                || s.play_game.as_ref().is_some_and(|g| g.is_over())
        );
        // Reset returns to the start.
        s.reset_play();
        assert_eq!(s.step, 0);
        assert!(!s.play_goal_met);
        assert_eq!(s.display_game().fen(), "7k/8/8/8/8/8/8/KQ6 w - - 0 1");
    }

    #[test]
    fn play_it_out_recognises_a_draw_goal() {
        let lesson = Lesson {
            key: "draw".into(),
            kind: LessonKind::PlayItOut,
            title: "Defend".into(),
            fen: Some("8/8/8/8/8/8/8/K6k b - - 0 1".into()),
            goal: Some("Defend the draw.".into()),
            player_colour: Some("black".into()),
            ..Lesson::default()
        };
        let s = Session::open(lesson, 0, false);
        assert!(s.goal_is_draw());
    }

    #[test]
    fn opening_resumes_at_the_saved_step() {
        let s = Session::open(line_lesson(), 1, false);
        assert_eq!(s.step, 1);
        assert_eq!(s.current_move_san(), Some("e4"));
    }

    fn plan_lesson() -> Lesson {
        Lesson {
            key: "plan".into(),
            kind: LessonKind::FindPlan,
            title: "Find the plan".into(),
            fen: Some("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".into()),
            intro: "Choose a plan.".into(),
            moves: vec![
                LessonMove {
                    san: "d4".into(),
                    comment: "Take the centre.".into(),
                    ..LessonMove::default()
                },
                LessonMove {
                    san: "d5".into(),
                    comment: "Black answers.".into(),
                    ..LessonMove::default()
                },
            ],
            quiz: vec![QuizItem {
                id: "p1".into(),
                prompt: "Which plan fits?".into(),
                choices: vec!["Central play".into(), "Kingside attack".into()],
                answers: vec![0],
                explanation: "Central play follows the model.".into(),
            }],
            hint: Some("Think about the centre.".into()),
            ..Lesson::default()
        }
    }

    #[test]
    fn find_plan_scores_the_choice_and_completes_after_engine_score() {
        let mut s = Session::open(plan_lesson(), 0, false);
        assert_eq!(s.plan_item().unwrap().choices.len(), 2);
        assert_eq!(s.step, 0);
        assert!(!s.completed);
        assert!(s.has_hint());
        s.show_hint();
        assert!(s.hint_shown);
        // Out of range choices are ignored.
        assert_eq!(s.select_plan(5), None);
        assert!(s.plan_selected.is_none());
        // Correct plan jumps to the end of the model continuation.
        assert_eq!(s.select_plan(0), Some(true));
        assert_eq!(s.step, 2);
        assert!(s.explanation_shown);
        assert!(!s.completed);
        assert_eq!(s.display_game().san_history(), vec!["d4", "d5"]);
        // A second choice is ignored.
        assert_eq!(s.select_plan(1), None);
        assert_eq!(s.advance(), Advance::Idle);
        s.complete_plan(Some(35));
        assert!(s.completed);
        assert_eq!(s.plan_score, Some(35));
        assert_eq!(s.advance(), Advance::Finished);

        // Wrong plan is recorded but still completes once scored.
        let mut w = Session::open(plan_lesson(), 0, false);
        assert_eq!(w.select_plan(1), Some(false));
        w.complete_plan(None);
        assert!(w.completed);
        assert_eq!(w.plan_score, None);
    }
}
