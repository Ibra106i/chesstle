//! Pure puzzle trainer engine (F32, F54).
//!
//! The Lichess puzzle format stores a FEN for the position *before* the
//! opponent's setup move. `Moves[0]` is that opponent move; the solver then
//! plays `Moves[1]`, the opponent answers `Moves[2]`, and so on. Keeping that
//! convention in one tested place means the interface, the importer and the
//! mistake builder cannot disagree about whose turn it is.
//!
//! Nothing here touches the database or the interface thread. Ratings, the
//! band mastery rule and puzzle selection scoring are pure functions so the
//! behaviour can be tested with fixed inputs.

use std::collections::BTreeMap;

use crate::chess_core::Game;
use crate::data::puzzles::PuzzleRecord;

/// Personal puzzle rating for a new profile.
pub const START_RATING: f64 = 1500.0;
/// K factor while the profile has fewer than [`K_SWITCH_ATTEMPTS`] attempts.
pub const K_YOUNG: f64 = 32.0;
/// K factor once the profile is past its provisional period.
pub const K_OLD: f64 = 16.0;
/// Attempts after which the K factor halves.
pub const K_SWITCH_ATTEMPTS: u32 = 30;
/// Lowest and highest personal rating.
pub const MIN_RATING: f64 = 400.0;
/// Highest personal puzzle rating.
pub const MAX_RATING: f64 = 4000.0;

/// Selection radius around the personal rating, in rating points.
pub const SELECT_RADIUS: u32 = 100;
/// A theme below this accuracy is weighted twice in selection.
pub const WEAK_THEME_ACCURACY: f64 = 60.0;
/// Weight applied to puzzles carrying a weak theme.
pub const WEAK_THEME_WEIGHT: f64 = 2.0;
/// Attempts of a puzzle are not repeated inside this window.
pub const REPEAT_WINDOW_DAYS: i64 = 30;
/// Seconds in a day, used for the repeat window.
pub const DAY_SECS: i64 = 86_400;

/// Mastery defaults: 80% accuracy over the last 20 attempts in a band.
pub const MASTERY_ACCURACY: f64 = 0.8;
/// Default mastery window.
pub const MASTERY_WINDOW: usize = 20;

/// The four rating bands used by the tactics curriculum (F43).
pub const BAND_LABELS: [&str; 4] = ["Under 1200", "1200 to 1600", "1600 to 2000", "2000 plus"];

/// Lowest rating of each band.
pub const BAND_STARTS: [u32; 4] = [400, 1200, 1600, 2000];
/// Highest rating of each band, inclusive.
pub const BAND_ENDS: [u32; 4] = [1199, 1599, 1999, 4000];

/// Which band a puzzle rating belongs to.
pub fn band_for_rating(rating: u32) -> usize {
    match rating {
        0..=1199 => 0,
        1200..=1599 => 1,
        1600..=1999 => 2,
        _ => 3,
    }
}

/// Inclusive rating bounds of a band. Out of range values clamp to the ends.
pub fn band_bounds(band: usize) -> (u32, u32) {
    let index = band.min(BAND_STARTS.len() - 1);
    (BAND_STARTS[index], BAND_ENDS[index])
}

/// The band label for a band index.
pub fn band_label(band: usize) -> &'static str {
    BAND_LABELS[band.min(BAND_LABELS.len() - 1)]
}

/// A band is mastered when the last `window` results (default 20) exist and at
/// least `accuracy` (default 0.8) of them were solved.
pub fn band_mastered(recent: &[bool], window: usize, accuracy: f64) -> bool {
    let window = window.max(1);
    if recent.len() < window {
        return false;
    }
    let tail = &recent[recent.len() - window..];
    let solved = tail.iter().filter(|s| **s).count();
    (solved as f64 / window as f64) >= accuracy
}

/// Elo-style rating update. A new profile starts at 1500; K is 32 for the
/// first 30 attempts and 16 afterwards. `attempts_before` is the number of
/// attempts already completed before this one.
pub fn update_rating(
    user_rating: f64,
    puzzle_rating: f64,
    solved: bool,
    attempts_before: u32,
) -> f64 {
    let k = if attempts_before < K_SWITCH_ATTEMPTS {
        K_YOUNG
    } else {
        K_OLD
    };
    let expected = 1.0 / (1.0 + 10f64.powf((puzzle_rating - user_rating) / 400.0));
    let score = if solved { 1.0 } else { 0.0 };
    (user_rating + k * (score - expected)).clamp(MIN_RATING, MAX_RATING)
}

/// Result of one solved/failed attempt on a puzzle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EloResult {
    pub rating_before: i64,
    pub rating_after: i64,
    pub attempts_after: u32,
}

/// Round a float rating to the stored integer.
pub fn round_rating(rating: f64) -> i64 {
    rating.round() as i64
}

/// Selection score for a candidate. Candidates further than twice the radius
/// score zero. A puzzle carrying any weak theme is weighted `2x`; popularity
/// breaks ties without overriding the weakness preference.
pub fn selection_score(
    puzzle_rating: u32,
    target_rating: f64,
    themes: &[String],
    weak_themes: &BTreeMap<String, f64>,
    popularity: u32,
) -> f64 {
    let distance = (puzzle_rating as f64 - target_rating).abs();
    if distance > f64::from(SELECT_RADIUS * 2) {
        return 0.0;
    }
    let closeness = 1.0 / (1.0 + (distance / f64::from(SELECT_RADIUS)).powi(2));
    let weak = themes.iter().any(|theme| {
        weak_themes
            .get(theme)
            .is_some_and(|accuracy| *accuracy < WEAK_THEME_ACCURACY)
    });
    let weight = if weak { WEAK_THEME_WEIGHT } else { 1.0 };
    closeness * weight * (1.0 + f64::from(popularity) / 1000.0)
}

/// Parse the stored theme accuracy map (`theme -> percent`).
pub fn parse_theme_accuracy(raw: &str) -> BTreeMap<String, f64> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return BTreeMap::new();
    };
    value
        .as_object()
        .map(|map| {
            map.iter()
                .filter_map(|(k, v)| v.as_f64().map(|n| (k.clone(), n)))
                .collect()
        })
        .unwrap_or_default()
}

/// Serialize a theme accuracy map deterministically.
pub fn encode_theme_accuracy(map: &BTreeMap<String, f64>) -> String {
    let rounded: BTreeMap<&str, f64> = map
        .iter()
        .map(|(k, v)| (k.as_str(), (*v * 10.0).round() / 10.0))
        .collect();
    serde_json::to_string(&rounded).unwrap_or_else(|_| "{}".into())
}

/// Append one result to a recent-results list and keep the last `window`.
pub fn push_recent(recent: &mut Vec<bool>, solved: bool, window: usize) {
    recent.push(solved);
    let keep = window.max(1);
    if recent.len() > keep {
        let drop = recent.len() - keep;
        recent.drain(0..drop);
    }
}

/// Encode recent results for `puzzle_band_mastery.recent_json`.
pub fn encode_recent(recent: &[bool]) -> String {
    serde_json::to_string(recent).unwrap_or_else(|_| "[]".into())
}

/// Decode recent results from `puzzle_band_mastery.recent_json`.
pub fn parse_recent(raw: &str) -> Vec<bool> {
    serde_json::from_str(raw).unwrap_or_default()
}

/// State of one puzzle in play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayStatus {
    Playing,
    Solved,
    Failed,
}

/// What happened when the solver tried a move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveOutcome {
    /// The move was accepted. `solved` is true when the puzzle is finished.
    Correct { solved: bool },
    /// Legal move, not accepted: the puzzle is failed until retried.
    Wrong,
    /// Not a legal move in the current position.
    Illegal,
    /// The puzzle is already solved or failed; retry first.
    NotPlaying,
}

/// One puzzle being solved on a board.
#[derive(Clone, Debug)]
pub struct PuzzlePlay {
    pub record: PuzzleRecord,
    /// Position after the opponent's setup move, where a retry restarts.
    pub start: Game,
    /// Current position on the board.
    pub game: Game,
    /// Full stored solution line (solver move first).
    solution: Vec<String>,
    /// Index in `solution` of the next solver move (always even in standard
    /// mode).
    next_index: usize,
    /// Accepted moves for the first solver move. For a standard puzzle this is
    /// the stored first move; for a mistake puzzle it also lists the engine's
    /// near-best alternatives.
    accepted_first: Vec<String>,
    /// Single-move puzzles (mistake puzzles) finish after one accepted move.
    single_move: bool,
    pub status: PlayStatus,
    pub last_move: Option<(shakmaty::Square, shakmaty::Square)>,
    pub attempted_move: Option<String>,
    pub failed_attempts: u32,
    pub hint_used: bool,
    pub solution_used: bool,
}

impl PuzzlePlay {
    /// Start a stored Lichess-format puzzle. The FEN is the position before
    /// the opponent's first move, so `moves[0]` is played automatically before
    /// the solver is given control.
    pub fn start(record: PuzzleRecord) -> Result<Self, String> {
        crate::ui_thread_guard!("PuzzlePlay::start (FEN and move replay)");
        if record.moves.len() < 2 {
            return Err("puzzle has no solution".into());
        }
        let mut game = Game::from_fen(&record.fen).map_err(|e| format!("bad FEN: {e}"))?;
        game.play_uci(&record.moves[0])
            .map_err(|e| format!("opponent setup move {} is illegal: {e}", record.moves[0]))?;
        let solution: Vec<String> = record.moves[1..]
            .iter()
            .map(|m| m.to_ascii_lowercase())
            .collect();
        if solution.is_empty() {
            return Err("puzzle has no solution".into());
        }
        let start = game.clone();
        let accepted_first = vec![solution[0].clone()];
        Ok(Self {
            record,
            start,
            game,
            solution,
            next_index: 0,
            accepted_first,
            single_move: false,
            status: PlayStatus::Playing,
            last_move: None,
            attempted_move: None,
            failed_attempts: 0,
            hint_used: false,
            solution_used: false,
        })
    }

    /// Start a single-move puzzle from a position before the user's move.
    /// `accepted` lists every accepted first move (the engine's best move and
    /// any move within the win-percent margin). Any checkmate is still
    /// accepted by [`PuzzlePlay::submit`].
    pub fn start_single(
        fen: &str,
        best_move: &str,
        accepted: Vec<String>,
        themes: Vec<String>,
        rating: u32,
        id: &str,
    ) -> Result<Self, String> {
        crate::ui_thread_guard!("PuzzlePlay::start_single (FEN)");
        let game = Game::from_fen(fen).map_err(|e| format!("bad FEN: {e}"))?;
        let best = best_move.trim().to_ascii_lowercase();
        if best.is_empty() {
            return Err("solution move is empty".into());
        }
        let mut accepted = accepted;
        if !accepted.iter().any(|m| m.eq_ignore_ascii_case(&best)) {
            accepted.insert(0, best.clone());
        }
        let record = PuzzleRecord {
            id: id.to_string(),
            fen: fen.to_string(),
            moves: vec![best.clone()],
            rating,
            rating_deviation: 0,
            popularity: 0,
            themes,
            opening_tags: Vec::new(),
            game_url: None,
        };
        Ok(Self {
            record,
            start: game.clone(),
            game,
            solution: vec![best],
            next_index: 0,
            accepted_first: accepted,
            single_move: true,
            status: PlayStatus::Playing,
            last_move: None,
            attempted_move: None,
            failed_attempts: 0,
            hint_used: false,
            solution_used: false,
        })
    }

    /// Restart the puzzle from the position after the setup move.
    pub fn retry(&mut self) {
        self.game = self.start.clone();
        self.next_index = 0;
        self.status = PlayStatus::Playing;
        self.last_move = None;
        self.attempted_move = None;
    }

    /// The solver move expected next, when the puzzle is in play.
    pub fn expected_uci(&self) -> Option<&str> {
        if self.status != PlayStatus::Playing {
            return None;
        }
        self.solution.get(self.next_index).map(String::as_str)
    }

    /// Hint text: the expected next move in UCI.
    pub fn hint_uci(&mut self) -> Option<String> {
        let uci = self.expected_uci().map(str::to_string)?;
        self.hint_used = true;
        Some(uci)
    }

    /// The remaining stored solution from the next solver move.
    pub fn solution_line(&self) -> &[String] {
        self.solution.get(self.next_index..).unwrap_or(&[])
    }

    /// Reveal the rest of the solution and mark the puzzle as failed.
    pub fn reveal(&mut self) -> Vec<String> {
        self.solution_used = true;
        let line = self.solution_line().to_vec();
        if self.status == PlayStatus::Playing {
            self.status = PlayStatus::Failed;
            self.failed_attempts += 1;
        }
        line
    }

    /// Apply one solver move in UCI.
    ///
    /// A move is accepted when it matches the stored move at this step, when
    /// it is one of the accepted first moves of a mistake puzzle, or when the
    /// move delivers checkmate. An accepted move that does not end the puzzle
    /// is followed automatically by the stored opponent reply.
    pub fn submit(&mut self, uci: &str) -> MoveOutcome {
        if self.status != PlayStatus::Playing {
            return MoveOutcome::NotPlaying;
        }
        let uci = uci.trim().to_ascii_lowercase();
        self.attempted_move = Some(uci.clone());
        let Some(mv) = crate::chess_core::parse_uci(self.game.position(), &uci) else {
            return MoveOutcome::Illegal;
        };
        let mut after = self.game.clone();
        if after.play(mv).is_err() {
            return MoveOutcome::Illegal;
        }
        let mate = after.is_checkmate();
        // Checkmate is always accepted, even when it differs from the stored
        // move or the engine's best line.
        let stored_match = if self.next_index == 0 {
            self.accepted_first
                .iter()
                .any(|m| m.eq_ignore_ascii_case(&uci))
        } else {
            self.solution
                .get(self.next_index)
                .is_some_and(|m| m.eq_ignore_ascii_case(&uci))
        };
        if !stored_match && !mate {
            self.status = PlayStatus::Failed;
            self.failed_attempts += 1;
            return MoveOutcome::Wrong;
        }
        let from = crate::chess_core::move_from(mv);
        let to = crate::chess_core::move_to(mv);
        self.game = after;
        if let (Some(from), Some(to)) = (from, to) {
            self.last_move = Some((from, to));
        }
        if self.single_move || mate {
            self.status = PlayStatus::Solved;
            return MoveOutcome::Correct { solved: true };
        }
        // Advance past the solver move and play the opponent's reply.
        self.next_index += 1;
        if let Some(reply) = self.solution.get(self.next_index).cloned() {
            if self.game.play_uci(&reply).is_err() {
                // A corrupt stored line fails closed rather than showing an
                // impossible position.
                self.status = PlayStatus::Failed;
                return MoveOutcome::Wrong;
            }
            if let Some(entry) = self.game.last_entry() {
                let from = crate::chess_core::move_from(entry.mv);
                let to = crate::chess_core::move_to(entry.mv);
                if let (Some(from), Some(to)) = (from, to) {
                    self.last_move = Some((from, to));
                }
            }
        }
        self.next_index += 1;
        if self.next_index >= self.solution.len() {
            self.status = PlayStatus::Solved;
            MoveOutcome::Correct { solved: true }
        } else {
            MoveOutcome::Correct { solved: false }
        }
    }
}

// ---- F33 Rush and Daily ------------------------------------------------

/// Rush time controls in seconds.
pub const RUSH_SECONDS: [u32; 2] = [180, 300];
/// Rush starts this far below the user's puzzle rating.
pub const RUSH_START_OFFSET: f64 = 300.0;
/// Difficulty climbs this many rating points per solved puzzle.
pub const RUSH_RAMP_PER_SOLVE: f64 = 25.0;
/// Three wrong moves end a Rush run.
pub const RUSH_STRIKES: u8 = 3;

/// Target puzzle rating for a Rush run after `solved` puzzles.
///
/// Starts at `user_rating - 300` and climbs by [`RUSH_RAMP_PER_SOLVE`] per
/// solved puzzle, clamped to the accepted rating range.
pub fn rush_target_rating(user_rating: f64, solved: u32) -> f64 {
    (user_rating - RUSH_START_OFFSET + f64::from(solved) * RUSH_RAMP_PER_SOLVE)
        .clamp(MIN_RATING, MAX_RATING)
}

/// Pure state machine for one Rush run. The UI feeds elapsed milliseconds and
/// puzzle outcomes; the same rules are testable without a clock.
#[derive(Clone, Debug, PartialEq)]
pub struct RushState {
    pub total_ms: i64,
    pub remaining_ms: i64,
    pub score: u32,
    pub puzzles: u32,
    pub strikes: u8,
    pub user_rating: f64,
    pub finished: bool,
}

impl RushState {
    pub fn new(seconds: u32, user_rating: f64) -> Self {
        let total = i64::from(seconds) * 1000;
        Self {
            total_ms: total,
            remaining_ms: total,
            score: 0,
            puzzles: 0,
            strikes: 0,
            user_rating,
            finished: false,
        }
    }

    pub fn target_rating(&self) -> f64 {
        rush_target_rating(self.user_rating, self.score)
    }

    /// Advance the clock by `elapsed_ms`. Finishes the run at zero.
    pub fn tick(&mut self, elapsed_ms: i64) {
        if self.finished {
            return;
        }
        self.remaining_ms = (self.remaining_ms - elapsed_ms.max(0)).max(0);
        if self.remaining_ms == 0 {
            self.finished = true;
        }
    }

    /// Apply one puzzle outcome. A solve adds a point; a wrong move adds a
    /// strike and the third strike ends the run.
    pub fn answer(&mut self, solved: bool) {
        if self.finished {
            return;
        }
        self.puzzles = self.puzzles.saturating_add(1);
        if solved {
            self.score = self.score.saturating_add(1);
        } else {
            self.strikes = self.strikes.saturating_add(1);
            if self.strikes >= RUSH_STRIKES {
                self.finished = true;
            }
        }
    }
}

/// One stored Rush high score.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RushScore {
    pub seconds: u32,
    pub score: u32,
    pub puzzles: u32,
    pub strikes: u8,
    pub created_at: i64,
}

/// One stored Daily completion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DailyResult {
    pub day: String,
    pub band: usize,
    pub puzzle_id: String,
    pub solved: bool,
    pub duration_ms: u32,
    pub completed_at: i64,
}

/// FNV-1a seed for a Daily puzzle. The same date and rating band always
/// produce the same seed, independent of profile, device or database order.
pub fn daily_seed(day: &str, band: usize) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in day
        .as_bytes()
        .iter()
        .chain(b":".iter())
        .chain(band.to_string().as_bytes())
    {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Deterministic index into a sorted candidate list for a Daily puzzle.
pub fn daily_index(day: &str, band: usize, count: usize) -> Option<usize> {
    (count > 0).then(|| (daily_seed(day, band) % count as u64) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, fen: &str, moves: &[&str], rating: u32, themes: &[&str]) -> PuzzleRecord {
        PuzzleRecord {
            id: id.into(),
            fen: fen.into(),
            moves: moves.iter().map(|m| m.to_string()).collect(),
            rating,
            rating_deviation: 50,
            popularity: 90,
            themes: themes.iter().map(|t| t.to_string()).collect(),
            opening_tags: Vec::new(),
            game_url: None,
        }
    }

    // Position before Black's setup move e8d8. White then plays e2e4, Black
    // answers d8c7 and White plays e4e5. No mate is involved.
    fn quiet_record() -> PuzzleRecord {
        record(
            "quiet",
            "4k3/8/8/8/8/8/4P3/4K3 b - - 0 1",
            &["e8d8", "e2e4", "d8c7", "e4e5"],
            900,
            &["endgame"],
        )
    }

    #[test]
    fn lichess_format_plays_the_opponent_setup_move_first() {
        let play = PuzzlePlay::start(quiet_record()).expect("valid puzzle");
        // After setup e8d8 it is White's turn and the king has moved.
        assert_eq!(play.game.turn(), shakmaty::Color::White);
        assert_eq!(play.game.ply(), 1);
        assert_eq!(play.game.last_entry().unwrap().uci, "e8d8");
        assert_eq!(play.expected_uci(), Some("e2e4"));
        assert_eq!(play.solution_line().len(), 3);
    }

    #[test]
    fn stored_solution_moves_are_accepted_and_opponent_replies_automatically() {
        let mut play = PuzzlePlay::start(quiet_record()).unwrap();
        assert_eq!(play.submit("e2e4"), MoveOutcome::Correct { solved: false });
        assert_eq!(play.game.turn(), shakmaty::Color::White);
        assert_eq!(play.game.ply(), 3, "setup, solver move, opponent reply");
        assert_eq!(play.expected_uci(), Some("e4e5"));
        assert_eq!(play.submit("e4e5"), MoveOutcome::Correct { solved: true });
        assert_eq!(play.status, PlayStatus::Solved);
    }

    #[test]
    fn a_wrong_move_fails_and_retry_restores_the_start_position() {
        let mut play = PuzzlePlay::start(quiet_record()).unwrap();
        assert_eq!(play.submit("e2e3"), MoveOutcome::Wrong);
        assert_eq!(play.status, PlayStatus::Failed);
        assert_eq!(play.failed_attempts, 1);
        assert_eq!(play.submit("e2e4"), MoveOutcome::NotPlaying);
        play.retry();
        assert_eq!(play.status, PlayStatus::Playing);
        assert_eq!(play.game.ply(), 1);
        assert_eq!(play.expected_uci(), Some("e2e4"));
    }

    #[test]
    fn any_move_delivering_checkmate_is_accepted() {
        // Black Kh8 with g7 and h7 blocked. Qd8# is stored; Ra8# is also mate.
        let mut play = PuzzlePlay::start_single(
            "7k/6pp/8/8/8/3Q4/8/R5K1 w - - 0 1",
            "d3d8",
            vec!["d3d8".into()],
            vec!["mate".into()],
            900,
            "two-mates",
        )
        .unwrap();
        assert_eq!(play.submit("a1a8"), MoveOutcome::Correct { solved: true });
        assert_eq!(play.status, PlayStatus::Solved);
    }

    #[test]
    fn an_illegal_move_does_not_fail_the_puzzle() {
        let mut play = PuzzlePlay::start(quiet_record()).unwrap();
        assert_eq!(play.submit("e2e9"), MoveOutcome::Illegal);
        assert_eq!(play.status, PlayStatus::Playing);
    }

    #[test]
    fn elo_starts_at_1500_and_halves_k_after_30_attempts() {
        assert_eq!(START_RATING, 1500.0);
        let first = update_rating(START_RATING, 1500.0, true, 0);
        assert!((first - 1516.0).abs() < 1e-9);
        let later = update_rating(START_RATING, 1500.0, true, 30);
        assert!((later - 1508.0).abs() < 1e-9);
        assert!(update_rating(1500.0, 1500.0, false, 0) < 1500.0);
        let upset = update_rating(1500.0, 1800.0, true, 0);
        assert!(upset > 1500.0 + 16.0);
    }

    #[test]
    fn selector_prefers_a_puzzle_twice_as_much_when_it_carries_a_weak_theme() {
        let mut weak = BTreeMap::new();
        weak.insert("fork".to_string(), 25.0);
        weak.insert("mate".to_string(), 90.0);
        let target = 1500.0;
        let strong = selection_score(1500, target, &["mate".to_string()], &weak, 0);
        let weak_score = selection_score(1500, target, &["fork".to_string()], &weak, 0);
        assert!((weak_score - 2.0 * strong).abs() < 1e-9);
        let far = selection_score(1600, target, &["mate".to_string()], &weak, 0);
        assert!(far < strong);
        assert_eq!(
            selection_score(1800, target, &["fork".to_string()], &weak, 0),
            0.0
        );
    }

    #[test]
    fn band_mastery_needs_a_full_window_at_the_threshold() {
        let mut recent = vec![true; 19];
        assert!(!band_mastered(&recent, 20, 0.8));
        recent.push(true);
        assert!(band_mastered(&recent, 20, 0.8));
        let fifteen = vec![true; 15]
            .into_iter()
            .chain(vec![false; 5])
            .collect::<Vec<_>>();
        assert!(!band_mastered(&fifteen, 20, 0.8));
        let ten = vec![true; 7]
            .into_iter()
            .chain(vec![false; 3])
            .collect::<Vec<_>>();
        assert!(band_mastered(&ten, 10, 0.7));
        let mut faded = vec![false; 10];
        faded.extend(vec![true; 20]);
        assert!(band_mastered(&faded, 20, 0.8));
    }

    #[test]
    fn bands_cover_every_accepted_rating() {
        for rating in [400, 1199, 1200, 1599, 1600, 1999, 2000, 4000] {
            let band = band_for_rating(rating);
            let (lo, hi) = band_bounds(band);
            assert!(rating >= lo && rating <= hi);
        }
        assert_eq!(band_for_rating(1199), 0);
        assert_eq!(band_for_rating(1200), 1);
        assert_eq!(band_for_rating(2000), 3);
        assert_eq!(band_label(3), "2000 plus");
    }

    #[test]
    fn theme_accuracy_round_trips_and_weak_themes_are_readable() {
        let mut map = BTreeMap::new();
        map.insert("fork".to_string(), 40.0);
        map.insert("pin".to_string(), 82.5);
        let encoded = encode_theme_accuracy(&map);
        let decoded = parse_theme_accuracy(&encoded);
        assert_eq!(decoded.get("fork"), Some(&40.0));
        assert_eq!(decoded.get("pin"), Some(&82.5));
        assert!(parse_theme_accuracy("not json").is_empty());
    }

    #[test]
    fn single_move_puzzles_accept_alternatives_and_mate() {
        let mut play = PuzzlePlay::start_single(
            "7k/6pp/8/8/8/3Q4/8/R5K1 w - - 0 1",
            "d3d8",
            vec!["d3d8".into(), "a1a8".into()],
            vec!["mate".into()],
            1200,
            "mistake-1",
        )
        .unwrap();
        assert_eq!(play.submit("a1a8"), MoveOutcome::Correct { solved: true });
        assert_eq!(play.status, PlayStatus::Solved);

        let mut play = PuzzlePlay::start_single(
            "7k/6pp/8/8/8/3Q4/8/R5K1 w - - 0 1",
            "d3d8",
            vec!["d3d8".into()],
            vec!["mate".into()],
            1200,
            "mistake-2",
        )
        .unwrap();
        assert_eq!(play.submit("a1a7"), MoveOutcome::Wrong);
    }

    #[test]
    fn rush_ramps_from_minus_three_hundred_and_ends_on_three_strikes_or_time() {
        let mut rush = RushState::new(180, 1500.0);
        assert_eq!(rush.target_rating(), 1200.0);
        rush.answer(true);
        assert_eq!(rush.score, 1);
        assert_eq!(rush.target_rating(), 1225.0);
        rush.answer(false);
        rush.answer(false);
        assert!(!rush.finished);
        assert_eq!(rush.strikes, 2);
        rush.answer(false);
        assert!(rush.finished);
        assert_eq!(rush.strikes, 3);

        let mut timed = RushState::new(300, 1500.0);
        timed.tick(299_000);
        assert!(!timed.finished);
        timed.tick(1_000);
        assert!(timed.finished);
        assert_eq!(timed.remaining_ms, 0);
    }

    #[test]
    fn daily_seed_is_stable_for_date_and_band() {
        let a = daily_seed("2026-12-18", 1);
        let b = daily_seed("2026-12-18", 1);
        let c = daily_seed("2026-12-18", 2);
        let d = daily_seed("2026-12-19", 1);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, d);
        assert_eq!(
            daily_index("2026-12-18", 1, 50),
            daily_index("2026-12-18", 1, 50)
        );
        assert_eq!(daily_index("2026-12-18", 1, 0), None);
    }
}
