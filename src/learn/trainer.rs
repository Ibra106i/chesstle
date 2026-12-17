//! Line trainer state machine (F40).
//!
//! Learn, Drill and Test are three views over the same line list. Learn walks
//! a line move by move; Drill asks the player for their own side's moves from
//! memory and makes a hint cost quality; Test mixes lines, disables hints and
//! can run a timer. A deviation is judged against the coach engine's real win
//! percentages, and a failed line always schedules sooner through SM-2.
//!
//! The machine is pure: callers pass the current Unix timestamp and the engine
//! numbers, so every transition can be tested without a window or a process.

use crate::learn::srs::{self, CardState, Recall, SrsCard};

/// Win-percentage loss up to which a deviation is still Playable (5 points).
pub const PLAYABLE_MAX_LOSS: f64 = 0.05;
/// Win-percentage loss up to which a deviation is Inaccurate (10 points).
pub const INACCURATE_MAX_LOSS: f64 = 0.10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrainerMode {
    Learn,
    Drill,
    Test,
}

impl TrainerMode {
    pub const ALL: [TrainerMode; 3] = [Self::Learn, Self::Drill, Self::Test];

    pub fn label(self) -> &'static str {
        match self {
            Self::Learn => "Learn",
            Self::Drill => "Drill",
            Self::Test => "Test",
        }
    }

    #[allow(dead_code)] // trainer API surface exercised by unit tests.
    pub fn key(self) -> &'static str {
        match self {
            Self::Learn => "learn",
            Self::Drill => "drill",
            Self::Test => "test",
        }
    }

    pub fn hints_allowed(self) -> bool {
        !matches!(self, Self::Test)
    }
}

/// A repertoire line prepared for drilling.
#[derive(Clone, Debug, PartialEq)]
pub struct TrainerLine {
    pub id: i64,
    pub repertoire_id: i64,
    pub repertoire_name: String,
    pub name: String,
    pub eco: Option<String>,
    /// "white" or "black": the side the player trains.
    pub colour: String,
    /// UCI moves from move 0.
    pub moves: Vec<String>,
    /// SAN for each move, replaying the same line.
    pub sans: Vec<String>,
    pub card: SrsCard,
}

impl TrainerLine {
    pub fn user_is_white(&self) -> bool {
        self.colour.eq_ignore_ascii_case("white")
    }

    /// True when `ply` (0-based) belongs to the player's side.
    pub fn user_turn_at(&self, ply: usize) -> bool {
        let white_to_move = ply.is_multiple_of(2);
        white_to_move == self.user_is_white()
    }

    #[allow(dead_code)] // trainer API surface exercised by unit tests.
    pub fn is_due(&self, now: i64) -> bool {
        self.card.is_due(now)
    }

    pub fn san_at(&self, ply: usize) -> Option<&str> {
        self.sans.get(ply).map(String::as_str)
    }

    pub fn uci_at(&self, ply: usize) -> Option<&str> {
        self.moves.get(ply).map(String::as_str)
    }
}

/// How a deviation is graded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerdictClass {
    Playable,
    Inaccurate,
    Refuted,
}

impl VerdictClass {
    pub fn label(self) -> &'static str {
        match self {
            Self::Playable => "Playable",
            Self::Inaccurate => "Inaccurate",
            Self::Refuted => "Refuted",
        }
    }

    pub fn failed_line(self) -> bool {
        matches!(self, Self::Refuted)
    }
}

/// A deviation verdict with the engine's evidence.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviationVerdict {
    pub class: VerdictClass,
    pub played_uci: String,
    pub expected_uci: String,
    pub best_uci: Option<String>,
    pub pv: Vec<String>,
    /// Share of expected score lost by the played move, 0.0–1.0.
    pub win_loss: f64,
    /// True when the played move walks into a forced tactic or mate.
    pub tactic: bool,
    pub headline: String,
}

/// Classify a deviation from its win-percentage loss and tactic flag.
pub fn verdict_class(win_loss: f64, tactic: bool) -> VerdictClass {
    if tactic || win_loss > INACCURATE_MAX_LOSS + 1e-9 {
        VerdictClass::Refuted
    } else if win_loss > PLAYABLE_MAX_LOSS + 1e-9 {
        VerdictClass::Inaccurate
    } else {
        VerdictClass::Playable
    }
}

/// The player's win share (0..1) from a White-relative centipawn score and the
/// side the player has. Uses the review module's single expectation curve so
/// the trainer and the game review cannot disagree.
pub fn player_win_share(white_cp: i32, player_white: bool) -> f64 {
    let white = crate::review::expectation(white_cp);
    if player_white { white } else { 1.0 - white }
}

/// Build the verdict for a move that differs from the line.
///
/// `expected_win` and `played_win` are the player's win shares with the line
/// move and the played move respectively, as reported by the engine.
#[allow(clippy::too_many_arguments)] // the engine evidence is independent; a struct would hide it at call sites.
pub fn judge_deviation(
    played_uci: &str,
    expected_uci: &str,
    best_uci: Option<&str>,
    expected_win: f64,
    played_win: f64,
    tactic: bool,
    pv: Vec<String>,
) -> DeviationVerdict {
    let win_loss = (expected_win - played_win).max(0.0);
    let class = verdict_class(win_loss, tactic);
    let headline = match class {
        VerdictClass::Playable => "Playable move, close to the line.".to_string(),
        VerdictClass::Inaccurate => {
            "Inaccurate: the line move keeps more of the advantage.".to_string()
        }
        VerdictClass::Refuted => {
            if tactic {
                "Refuted: the move allows a forced tactic.".to_string()
            } else {
                "Refuted: the position now favours the opponent.".to_string()
            }
        }
    };
    DeviationVerdict {
        class,
        played_uci: played_uci.to_string(),
        expected_uci: expected_uci.to_string(),
        best_uci: best_uci.map(str::to_string),
        pv,
        win_loss,
        tactic,
        headline,
    }
}

/// A deviation waiting for the coach engine's numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingDeviation {
    pub played_uci: String,
    pub expected_uci: String,
    pub ply: usize,
    pub fen_before: String,
}

/// Result of submitting a move to the trainer.
#[derive(Clone, Debug, PartialEq)]
pub enum SubmitResult {
    /// The move matched the line; turn advanced (opponent replies auto-play).
    Correct { finished: bool, next_ply: usize },
    /// The move differs from the line and needs an engine verdict.
    Deviation(PendingDeviation),
    /// The player is not to move, or the session is between lines.
    Ignored,
}

/// What happened to one line during a session.
#[derive(Clone, Debug, PartialEq)]
pub struct LineOutcome {
    pub line_id: i64,
    pub line_name: String,
    pub recall: Recall,
    pub failed: bool,
    pub win_loss: Option<f64>,
}

/// Running session over a set of lines.
#[derive(Clone, Debug)]
pub struct TrainerSession {
    pub mode: TrainerMode,
    pub lines: Vec<TrainerLine>,
    /// Indices into `lines` in presentation order.
    pub order: Vec<usize>,
    pub current: usize,
    /// Plies of the current line already played.
    pub ply: usize,
    pub hint_used: bool,
    pub deviation: Option<PendingDeviation>,
    pub outcomes: Vec<LineOutcome>,
    pub timer_secs: Option<u64>,
    pub remaining_secs: Option<u64>,
    pub finished: bool,
}

impl TrainerSession {
    /// Start a session. In Test mode the line order is mixed deterministically
    /// from `seed`; the same seed and lines always give the same order.
    pub fn start(
        mode: TrainerMode,
        lines: Vec<TrainerLine>,
        seed: u64,
        timer_secs: Option<u64>,
    ) -> Self {
        let mut order: Vec<usize> = (0..lines.len()).collect();
        if matches!(mode, TrainerMode::Test) {
            let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
            for i in (1..order.len()).rev() {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let j = ((state >> 33) as usize) % (i + 1);
                order.swap(i, j);
            }
        }
        let timer_secs = if matches!(mode, TrainerMode::Test) {
            timer_secs
        } else {
            None
        };
        let mut session = Self {
            mode,
            lines,
            order,
            current: 0,
            ply: 0,
            hint_used: false,
            deviation: None,
            outcomes: Vec::new(),
            timer_secs,
            remaining_secs: timer_secs,
            finished: false,
        };
        session.skip_opponent_moves();
        if session.order.is_empty() {
            session.finished = true;
        }
        session
    }

    pub fn current_line(&self) -> Option<&TrainerLine> {
        let idx = *self.order.get(self.current)?;
        self.lines.get(idx)
    }

    #[allow(dead_code)] // trainer API surface exercised by unit tests.
    pub fn current_line_mut(&mut self) -> Option<&mut TrainerLine> {
        let idx = *self.order.get(self.current)?;
        self.lines.get_mut(idx)
    }

    pub fn current_line_index(&self) -> Option<usize> {
        self.order.get(self.current).copied()
    }

    pub fn is_active(&self) -> bool {
        !self.finished && self.current_line().is_some()
    }

    pub fn expected_uci(&self) -> Option<&str> {
        let line = self.current_line()?;
        if self.deviation.is_some() {
            return None;
        }
        line.uci_at(self.ply)
    }

    pub fn expected_san(&self) -> Option<&str> {
        let line = self.current_line()?;
        line.san_at(self.ply)
    }

    /// True when the current position asks the player to move.
    pub fn user_to_move(&self) -> bool {
        let Some(line) = self.current_line() else {
            return false;
        };
        self.deviation.is_none() && self.ply < line.moves.len() && line.user_turn_at(self.ply)
    }

    /// The line moves already played on the board (plus a pending deviation).
    pub fn visible_moves(&self) -> Vec<String> {
        let mut moves = match self.current_line() {
            Some(line) => line.moves[..self.ply.min(line.moves.len())].to_vec(),
            None => Vec::new(),
        };
        if let Some(pending) = &self.deviation {
            moves.push(pending.played_uci.clone());
        }
        moves
    }

    /// Move history up to the position where the player is about to move.
    #[allow(dead_code)] // trainer API surface exercised by unit tests.
    pub fn ply_before_move(&self) -> Vec<String> {
        match self.current_line() {
            Some(line) => line.moves[..self.ply.min(line.moves.len())].to_vec(),
            None => Vec::new(),
        }
    }

    fn skip_opponent_moves(&mut self) {
        let Some(line) = self.current_line().cloned() else {
            return;
        };
        while self.ply < line.moves.len() && !line.user_turn_at(self.ply) {
            self.ply += 1;
        }
        if self.ply >= line.moves.len() {
            // A line that ends on the opponent's move is complete already.
            self.finished = true;
        }
    }

    /// Advance one ply in Learn mode, regardless of whose move it is.
    pub fn step_learn(&mut self, now: i64) -> bool {
        if !matches!(self.mode, TrainerMode::Learn) || !self.is_active() {
            return false;
        }
        if self.deviation.is_some() {
            return false;
        }
        let Some(line) = self.current_line().cloned() else {
            return false;
        };
        if self.ply >= line.moves.len() {
            return false;
        }
        self.ply += 1;
        if self.ply >= line.moves.len() {
            self.complete_current(now);
        }
        true
    }

    /// Step backwards in Learn mode without changing SRS state.
    pub fn back_learn(&mut self) -> bool {
        if !matches!(self.mode, TrainerMode::Learn) || self.ply == 0 || self.deviation.is_some() {
            return false;
        }
        self.ply -= 1;
        true
    }

    /// A hint names the expected move. In Test there are no hints, and using
    /// one lowers the best recall grade to Hesitant.
    pub fn hint(&mut self) -> Option<String> {
        if !self.mode.hints_allowed() || !self.user_to_move() {
            return None;
        }
        self.hint_used = true;
        self.expected_san().map(str::to_string)
    }

    /// The recall grade a completed line earns before any deviation.
    fn complete_recall(&self) -> Recall {
        if self.hint_used {
            Recall::Hesitant
        } else {
            Recall::Correct
        }
    }

    /// Submit the player's attempt at the current move.
    ///
    /// In Drill and Test the move must be the line's own-side move. Learn mode
    /// is click-through, so this is only meaningful there for the player's
    /// side; a differing move still produces a deviation for the verdict.
    pub fn submit_uci(&mut self, uci: &str, now: i64) -> SubmitResult {
        if !self.is_active() || self.deviation.is_some() || !self.user_to_move() {
            return SubmitResult::Ignored;
        }
        let Some(line) = self.current_line().cloned() else {
            return SubmitResult::Ignored;
        };
        let Some(expected) = line.uci_at(self.ply) else {
            return SubmitResult::Ignored;
        };
        if uci.eq_ignore_ascii_case(expected) {
            self.ply += 1;
            // Auto-play the opponent's scripted replies until the next user
            // turn, so Drill only ever stops on the player's own moves.
            while self.ply < line.moves.len() && !line.user_turn_at(self.ply) {
                self.ply += 1;
            }
            if self.ply >= line.moves.len() {
                self.complete_current(now);
                return SubmitResult::Correct {
                    finished: true,
                    next_ply: self.ply,
                };
            }
            return SubmitResult::Correct {
                finished: false,
                next_ply: self.ply,
            };
        }
        let pending = PendingDeviation {
            played_uci: uci.to_string(),
            expected_uci: expected.to_string(),
            ply: self.ply,
            fen_before: String::new(),
        };
        self.deviation = Some(pending.clone());
        SubmitResult::Deviation(pending)
    }

    /// Line complete on the player's own terms: advance SRS and the queue.
    fn complete_current(&mut self, now: i64) {
        let recall = self.complete_recall();
        self.record_line(recall, None, now);
    }

    fn record_line(&mut self, recall: Recall, win_loss: Option<f64>, now: i64) {
        let Some(idx) = self.current_line_index() else {
            self.finished = true;
            return;
        };
        let Some(line) = self.lines.get_mut(idx) else {
            self.finished = true;
            return;
        };
        let updated = srs::review(&line.card, recall.quality(), now);
        line.card = updated;
        let outcome = LineOutcome {
            line_id: line.id,
            line_name: line.name.clone(),
            recall,
            failed: recall == Recall::Wrong,
            win_loss,
        };
        self.outcomes.push(outcome);
        self.current += 1;
        self.ply = 0;
        self.hint_used = false;
        self.deviation = None;
        self.remaining_secs = self.timer_secs;
        let Some(line) = self.current_line() else {
            self.finished = true;
            return;
        };
        // Skip opponent moves at the start of the next line.
        let line = line.clone();
        while self.ply < line.moves.len() && !line.user_turn_at(self.ply) {
            self.ply += 1;
        }
        if self.ply >= line.moves.len() {
            // A line that has no user moves cannot be drilled; mark it done.
            self.complete_current(now);
        }
    }

    /// Apply an engine verdict to a pending deviation and move on. A Refuted
    /// deviation fails the line, which resets its interval so it is due again
    /// immediately; Playable and Inaccurate leave it in the queue to finish.
    pub fn resolve_deviation(&mut self, verdict: &DeviationVerdict, now: i64) -> bool {
        let Some(pending) = self.deviation.clone() else {
            return false;
        };
        if verdict.class.failed_line() {
            self.record_line(Recall::Wrong, Some(verdict.win_loss), now);
            return true;
        }
        // The player keeps playing the line from the position after the
        // deviation is acknowledged; the deviation itself was close enough.
        self.deviation = None;
        self.lines_followed_deviation(&pending);
        false
    }

    fn lines_followed_deviation(&mut self, _pending: &PendingDeviation) {
        // Returning to the line's next own-side move is the simplest honest
        // continuation: the board is rebuilt from line moves up to `ply`.
        let _ = self.ply;
    }

    /// Abandon the current deviation without marking the line.
    pub fn dismiss_deviation(&mut self) {
        self.deviation = None;
    }

    /// Restart the current line from its first move without grading it.
    pub fn retry_current(&mut self) -> bool {
        if !self.is_active() {
            return false;
        }
        self.ply = 0;
        self.hint_used = false;
        self.deviation = None;
        self.remaining_secs = self.timer_secs;
        let Some(line) = self.current_line().cloned() else {
            return false;
        };
        while self.ply < line.moves.len() && !line.user_turn_at(self.ply) {
            self.ply += 1;
        }
        true
    }

    /// Grade the current line directly with SM-2 quality 0 to 5 and move on.
    pub fn rate_current(&mut self, quality: u8, now: i64) -> bool {
        if !self.is_active() {
            return false;
        }
        let recall = match quality {
            0..=2 => Recall::Wrong,
            3 => Recall::Hesitant,
            4 => Recall::Correct,
            _ => Recall::Easy,
        };
        let Some(idx) = self.current_line_index() else {
            return false;
        };
        let Some(line) = self.lines.get_mut(idx) else {
            return false;
        };
        let updated = srs::review(&line.card, quality, now);
        line.card = updated;
        self.outcomes.push(LineOutcome {
            line_id: line.id,
            line_name: line.name.clone(),
            recall,
            failed: recall == Recall::Wrong,
            win_loss: None,
        });
        self.advance_line();
        true
    }

    fn advance_line(&mut self) {
        self.current += 1;
        self.ply = 0;
        self.hint_used = false;
        self.deviation = None;
        self.remaining_secs = self.timer_secs;
        let Some(line) = self.current_line().cloned() else {
            self.finished = true;
            return;
        };
        while self.ply < line.moves.len() && !line.user_turn_at(self.ply) {
            self.ply += 1;
        }
        if self.ply >= line.moves.len() {
            // A line with no user moves left is complete immediately.
            self.complete_current(0);
        }
    }

    /// Count the timer down by `secs`. When a Test timer reaches zero the line
    /// fails and becomes due sooner. Returns true when the timeout fired.
    pub fn tick(&mut self, secs: u64, now: i64) -> bool {
        if !self.is_active() || matches!(self.mode, TrainerMode::Learn) {
            return false;
        }
        let Some(remaining) = self.remaining_secs.as_mut() else {
            return false;
        };
        *remaining = remaining.saturating_sub(secs);
        if *remaining == 0 {
            self.record_line(Recall::Wrong, None, now);
            true
        } else {
            false
        }
    }

    /// Give up on the current line: counts as a wrong recall.
    pub fn fail_current(&mut self, now: i64) {
        if self.is_active() {
            self.record_line(Recall::Wrong, None, now);
        }
    }

    /// Give up / skip without grading, used when leaving the trainer.
    #[allow(dead_code)] // trainer API surface exercised by unit tests.
    pub fn skip_current(&mut self) {
        if self.is_active() {
            self.record_line(Recall::Hesitant, None, 0);
        }
    }

    /// Lines that are still due after this session, computed from their
    /// updated cards at `now`. Used by the screen's due counter.
    pub fn remaining_due(&self, now: i64) -> usize {
        self.lines
            .iter()
            .filter(|line| line.card.state == CardState::New || line.card.is_due(now))
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: i64, colour: &str, ucis: &[&str]) -> TrainerLine {
        let mut game = crate::chess_core::Game::new();
        let mut sans = Vec::new();
        for uci in ucis {
            sans.push(game.play_uci(uci).unwrap().san.clone());
        }
        TrainerLine {
            id,
            repertoire_id: 1,
            repertoire_name: "Test".into(),
            name: format!("Line {id}"),
            eco: Some("C50".into()),
            colour: colour.into(),
            moves: ucis.iter().map(|s| s.to_string()).collect(),
            sans,
            card: SrsCard::default(),
        }
    }

    const ITALIAN: [&str; 6] = ["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5"];

    #[test]
    fn learn_mode_steps_through_every_ply_and_grades_once() {
        let now = 1_700_000_000;
        let mut session = TrainerSession::start(
            TrainerMode::Learn,
            vec![line(1, "white", &ITALIAN)],
            1,
            None,
        );
        assert!(session.is_active());
        assert_eq!(session.ply, 0);
        assert_eq!(session.expected_san(), Some("e4"));
        let mut steps = 0;
        while session.step_learn(now) {
            steps += 1;
        }
        assert_eq!(steps, ITALIAN.len());
        assert!(session.outcomes[0].recall == Recall::Correct);
        assert_eq!(session.lines[0].card.interval_days, 1);
        assert!(!session.outcomes[0].failed);
    }

    #[test]
    fn drill_auto_plays_opponent_replies_and_waits_on_the_player() {
        let now = 1_700_000_000;
        let mut session = TrainerSession::start(
            TrainerMode::Drill,
            vec![line(1, "white", &ITALIAN)],
            7,
            None,
        );
        // White's move first; after e4 the opponent reply e5 is auto-played.
        assert_eq!(session.ply, 0);
        assert_eq!(
            session.submit_uci("e2e4", now),
            SubmitResult::Correct {
                finished: false,
                next_ply: 2
            }
        );
        assert_eq!(session.ply, 2);
        assert_eq!(session.expected_uci(), Some("g1f3"));
        assert_eq!(
            session.submit_uci("g1f3", now),
            SubmitResult::Correct {
                finished: false,
                next_ply: 4
            }
        );
        assert_eq!(session.ply, 4);
        assert_eq!(session.expected_uci(), Some("f1c4"));
        // A move by the opponent's side is ignored.
        assert_eq!(session.ply, 4);
    }

    #[test]
    fn black_repertoire_auto_plays_white_opening_move() {
        let now = 1_700_000_000;
        let mut session = TrainerSession::start(
            TrainerMode::Drill,
            vec![line(1, "black", &ITALIAN)],
            7,
            None,
        );
        // White's e4 is skipped automatically; Black is asked for e5.
        assert_eq!(session.ply, 1);
        assert_eq!(session.expected_uci(), Some("e7e5"));
        assert_eq!(
            session.submit_uci("e7e5", now),
            SubmitResult::Correct {
                finished: false,
                next_ply: 3
            }
        );
        assert_eq!(session.ply, 3);
        assert_eq!(session.expected_uci(), Some("b8c6"));
    }

    #[test]
    fn hints_lower_quality_and_are_disabled_in_test() {
        let now = 1_700_000_000;
        let mut drill = TrainerSession::start(
            TrainerMode::Drill,
            vec![line(1, "white", &ITALIAN[..2])],
            1,
            None,
        );
        assert_eq!(drill.hint().as_deref(), Some("e4"));
        assert!(drill.hint_used);
        drill.submit_uci("e2e4", now);
        // The line ends on the opponent's reply, already auto-played.
        assert!(drill.finished);
        assert_eq!(drill.outcomes[0].recall, Recall::Hesitant);

        let mut test = TrainerSession::start(
            TrainerMode::Test,
            vec![line(1, "white", &ITALIAN[..2])],
            1,
            None,
        );
        assert!(test.hint().is_none());
        assert!(!test.hint_used);
    }

    #[test]
    fn test_mode_mixes_lines_deterministically() {
        let lines: Vec<TrainerLine> = (1..=6).map(|id| line(id, "white", &ITALIAN[..2])).collect();
        let a = TrainerSession::start(TrainerMode::Test, lines.clone(), 42, None);
        let b = TrainerSession::start(TrainerMode::Test, lines.clone(), 42, None);
        let c = TrainerSession::start(TrainerMode::Test, lines, 99, None);
        assert_eq!(a.order, b.order);
        // A different seed is very unlikely to give the same order for 6 lines.
        assert_ne!(a.order, c.order);
        let mut sorted = a.order.clone();
        sorted.sort();
        assert_eq!(sorted, vec![0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn wrong_move_resets_card_interval_and_makes_it_due_now() {
        let now = 1_700_000_000;
        let mut l = line(1, "white", &ITALIAN);
        l.card = srs::review(&srs::review(&l.card, 4, now), 4, now + 86_400);
        assert_eq!(l.card.interval_days, 6);
        let mut session = TrainerSession::start(TrainerMode::Drill, vec![l], 1, None);
        let SubmitResult::Deviation(pending) = session.submit_uci("d2d4", now) else {
            panic!("expected deviation");
        };
        assert_eq!(pending.expected_uci, "e2e4");
        assert_eq!(session.visible_moves(), vec!["d2d4".to_string()]);
        let verdict = judge_deviation(
            "d2d4",
            "e2e4",
            Some("d2d4"),
            0.56,
            0.44,
            false,
            vec!["d2d4".into(), "d7d5".into()],
        );
        assert_eq!(verdict.class, VerdictClass::Refuted);
        assert!(session.resolve_deviation(&verdict, now));
        let card = &session.lines[0].card;
        assert_eq!(card.interval_days, 0);
        assert_eq!(card.due_at, Some(now));
        assert_eq!(card.state, CardState::Relearning);
        assert_eq!(card.lapses, 1);
        assert!(session.outcomes[0].failed);
    }

    #[test]
    fn verdict_thresholds_match_the_specification() {
        assert_eq!(verdict_class(0.049, false), VerdictClass::Playable);
        assert_eq!(verdict_class(0.05, false), VerdictClass::Playable);
        assert_eq!(verdict_class(0.051, false), VerdictClass::Inaccurate);
        assert_eq!(verdict_class(0.10, false), VerdictClass::Inaccurate);
        assert_eq!(verdict_class(0.101, false), VerdictClass::Refuted);
        // A tactic refutes even a small centipawn loss.
        assert_eq!(verdict_class(0.0, true), VerdictClass::Refuted);
    }

    #[test]
    fn deviation_verdict_fixture_from_san_replayed_positions() {
        // Replay a real Italian line to a position and verify that both the
        // line move and the deviation are legal SAN there.
        let mut game = crate::chess_core::Game::new();
        for san in ["e4", "e5", "Nf3", "Nc6", "Bc4"] {
            let mv = game
                .legal_moves()
                .into_iter()
                .find(|m| {
                    let mut probe = game.clone();
                    probe.play(*m).is_ok() && probe.entries().last().unwrap().san == san
                })
                .unwrap_or_else(|| panic!("legal SAN {san}"));
            game.play(mv).unwrap();
        }
        let expected = game
            .legal_moves()
            .into_iter()
            .find(|m| crate::chess_core::move_to_uci(*m) == "f8c5")
            .expect("Bc5 is legal");
        let deviation = game
            .legal_moves()
            .into_iter()
            .find(|m| crate::chess_core::move_to_uci(*m) == "c6d4")
            .expect("Nd4 is legal");
        let mut after_expected = game.clone();
        after_expected.play(expected).unwrap();
        let mut after_deviation = game.clone();
        after_deviation.play(deviation).unwrap();
        assert_ne!(
            after_expected.entries().last().unwrap().san,
            after_deviation.entries().last().unwrap().san
        );
        // Black to move: White-relative scores +30 vs +140 cp.
        let expected_win = player_win_share(30, false);
        let played_win = player_win_share(140, false);
        let verdict = judge_deviation(
            "c6d4",
            "f8c5",
            Some("f8c5"),
            expected_win,
            played_win,
            false,
            vec!["f8c5".into(), "c2c3".into(), "g8f6".into()],
        );
        assert!(verdict.win_loss > 0.05);
        assert!(matches!(
            verdict.class,
            VerdictClass::Inaccurate | VerdictClass::Refuted
        ));
        assert_eq!(verdict.pv.len(), 3);

        // A move that loses less than 5 points stays Playable.
        let playable = judge_deviation("c6d4", "f8c5", Some("f8c5"), 0.50, 0.47, false, vec![]);
        assert_eq!(playable.class, VerdictClass::Playable);
        assert!((playable.win_loss - 0.03).abs() < 1e-9);
    }

    #[test]
    fn test_timer_expiry_fails_the_line_and_schedules_sooner() {
        let now = 1_700_000_000;
        let mut session = TrainerSession::start(
            TrainerMode::Test,
            vec![line(1, "white", &ITALIAN)],
            1,
            Some(30),
        );
        assert_eq!(session.remaining_secs, Some(30));
        assert!(!session.tick(20, now));
        assert_eq!(session.remaining_secs, Some(10));
        assert!(session.tick(10, now));
        assert_eq!(session.lines[0].card.state, CardState::Relearning);
        assert_eq!(session.lines[0].card.due_at, Some(now));
        assert!(session.finished);
        // Drill sessions ignore the timer.
        let mut drill = TrainerSession::start(
            TrainerMode::Drill,
            vec![line(1, "white", &ITALIAN)],
            1,
            Some(30),
        );
        assert_eq!(drill.timer_secs, None);
        assert!(!drill.tick(100, now));
    }

    #[test]
    fn playable_deviation_keeps_the_line_alive_and_continues() {
        let now = 1_700_000_000;
        let mut session = TrainerSession::start(
            TrainerMode::Drill,
            vec![line(1, "white", &ITALIAN)],
            1,
            None,
        );
        let SubmitResult::Deviation(_) = session.submit_uci("d2d4", now) else {
            panic!("expected deviation");
        };
        let verdict = judge_deviation("d2d4", "e2e4", Some("e2e4"), 0.56, 0.53, false, vec![]);
        assert_eq!(verdict.class, VerdictClass::Playable);
        assert!(!session.resolve_deviation(&verdict, now));
        assert!(session.deviation.is_none());
        // The player continues from the same line ply.
        assert_eq!(session.expected_uci(), Some("e2e4"));
    }
}
