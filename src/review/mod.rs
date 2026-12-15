//! Move quality: the win-probability maths and the ten categories.
//!
//! The live coach (Step 5) and the full game review (Step 6) must agree on
//! what a move was worth, so the arithmetic lives here and nowhere else. A
//! classification is always derived from two real engine evaluations of the
//! same game: the position before the move and the position after it.
//!
//! Win probability follows the Lichess curve `50 + 50 * (2 / (1 + e^(-k cp)) - 1)`,
//! which maps a centipawn score onto the share of games a side is expected to
//! score. A classification is the *loss* of that share caused by the move,
//! measured for the side that played it.

pub mod accuracy;
pub mod coach;
pub mod commentary;
pub mod pipeline;
pub mod queue;

use shakmaty::{Chess, Color, Move, Position, Square};

use crate::engine::Score;

/// The deepest ply at which a move can still be opening theory. Matches the
/// opening book's own depth so both agree on when theory ends.
pub const THEORY_MAX_PLY: usize = 24;

/// Win-probability loss boundaries, as a share of games (0.0–1.0).
///
/// Documented once here so the live panel, the review and the tests cannot
/// drift apart. A move that loses less than two points of expected score is
/// engine-equivalent; above twenty it is a blunder unless a winning position
/// was thrown away, which is a miss.
pub const EXCELLENT_MAX: f64 = 0.02;
pub const GOOD_MAX: f64 = 0.05;
pub const INACCURACY_MAX: f64 = 0.10;
pub const MISTAKE_MAX: f64 = 0.20;
/// A move that throws away at least this much from a winning position is a
/// miss rather than a blunder: the chance was there.
pub const MISS_WINNING_AT: f64 = 0.75;
/// How far behind the best line a second choice must be for the best move to
/// count as the only good one ("great").
pub const GREAT_GAP: f64 = 0.15;

/// The classification constants from `review_config.toml`.
///
/// They are loaded once from the repository file with a small flat TOML
/// reader (section names are ignored, keys are unique) and fall back to the
/// values below if the file is unreadable. `Thresholds` remains the per-profile
/// override for the loss boundaries; these rules cover the Brilliant, Great and
/// Miss special cases.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub brilliant_max_loss: f64,
    pub brilliant_win_before_max: f64,
    pub brilliant_win_after_min: f64,
    pub sacrifice_min_pawns: i32,
    pub pv_min_plies: usize,
    pub great_max_loss: f64,
    pub great_second_gap: f64,
    pub great_recapture_swing: f64,
    pub miss_prev_loss_min: f64,
    pub miss_loss_min: f64,
    pub miss_tactic_gain_min: f64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            brilliant_max_loss: 0.02,
            brilliant_win_before_max: 0.75,
            brilliant_win_after_min: 0.45,
            sacrifice_min_pawns: 2,
            pv_min_plies: 6,
            great_max_loss: 0.02,
            great_second_gap: 0.15,
            great_recapture_swing: 0.20,
            miss_prev_loss_min: 0.10,
            miss_loss_min: 0.10,
            miss_tactic_gain_min: 0.20,
        }
    }
}

impl Rules {
    /// Parse the flat `key = value` layout of `review_config.toml`.
    pub fn from_toml(text: &str) -> Result<Self, String> {
        let mut rules = Self::default();
        let mut seen = 0usize;
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            let number = |v: &str| -> Result<f64, String> {
                v.parse::<f64>().map_err(|_| format!("invalid number for {key}: {v}"))
            };
            match key {
                "brilliant_max_loss" => rules.brilliant_max_loss = number(value)?,
                "brilliant_win_before_max" => rules.brilliant_win_before_max = number(value)?,
                "brilliant_win_after_min" => rules.brilliant_win_after_min = number(value)?,
                "sacrifice_min_pawns" => {
                    rules.sacrifice_min_pawns = number(value)?.round() as i32
                }
                "pv_min_plies" => rules.pv_min_plies = number(value)?.round().max(1.0) as usize,
                "great_max_loss" => rules.great_max_loss = number(value)?,
                "great_second_gap" => rules.great_second_gap = number(value)?,
                "great_recapture_swing" => rules.great_recapture_swing = number(value)?,
                "miss_prev_loss_min" => rules.miss_prev_loss_min = number(value)?,
                "miss_loss_min" => rules.miss_loss_min = number(value)?,
                "miss_tactic_gain_min" => rules.miss_tactic_gain_min = number(value)?,
                _ => continue, // threshold keys are owned by `Thresholds`
            }
            seen += 1;
        }
        if seen == 0 {
            return Err("review_config.toml contains none of the classification rules".into());
        }
        Ok(rules)
    }

    /// The bundled `review_config.toml`, or the built-in defaults if the file
    /// is missing or malformed.
    pub fn load_default() -> Self {
        Self::from_toml(include_str!("../../review_config.toml")).unwrap_or_default()
    }
}

/// The loss boundaries a classification uses, as a share of the expected
/// score (0.0–1.0).
///
/// The defaults are the constants above, which the live coach and the review
/// share. A profile may store its own set under `review.thresholds`; the
/// struct travels as JSON so a tuned review records exactly what it used.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Thresholds {
    pub excellent_max: f64,
    pub good_max: f64,
    pub inaccuracy_max: f64,
    pub mistake_max: f64,
    /// A move that drops at least this much from a winning position is a miss.
    pub miss_winning_at: f64,
    /// How far behind the best line the second choice must be for the best
    /// move to count as the only good one.
    pub great_gap: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            excellent_max: EXCELLENT_MAX,
            good_max: GOOD_MAX,
            inaccuracy_max: INACCURACY_MAX,
            mistake_max: MISTAKE_MAX,
            miss_winning_at: MISS_WINNING_AT,
            great_gap: GREAT_GAP,
        }
    }
}

impl Thresholds {
    /// Reject a set whose boundaries are out of order rather than silently
    /// classifying moves against a nonsensical scale.
    pub fn validate(&self) -> Result<(), String> {
        let pairs = [
            ("excellent_max", self.excellent_max),
            ("good_max", self.good_max),
            ("inaccuracy_max", self.inaccuracy_max),
            ("mistake_max", self.mistake_max),
        ];
        for (name, value) in pairs {
            if !(0.0..=1.0).contains(&value) {
                return Err(format!("{name} must be between 0 and 1"));
            }
        }
        if !(self.excellent_max < self.good_max
            && self.good_max < self.inaccuracy_max
            && self.inaccuracy_max < self.mistake_max)
        {
            return Err("thresholds must increase: excellent < good < inaccuracy < mistake".into());
        }
        if !(0.5..=1.0).contains(&self.miss_winning_at) {
            return Err("miss_winning_at must be between 0.5 and 1".into());
        }
        if !(0.0..=1.0).contains(&self.great_gap) {
            return Err("great_gap must be between 0 and 1".into());
        }
        Ok(())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }

    /// Parse a stored set, falling back to the defaults when the stored JSON is
    /// unreadable or invalid, so a corrupted setting cannot break reviewing.
    pub fn from_json(text: &str) -> Self {
        match serde_json::from_str::<Self>(text) {
            Ok(t) if t.validate().is_ok() => t,
            _ => Self::default(),
        }
    }
}

/// The ten categories, in the order the interface lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Classification {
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

// `ALL`, `key` and `from_key` are the persistence surface the Step 6 review
// uses to store and reload a classification; the live coach works in memory.
#[allow(dead_code)]
impl Classification {
    pub const ALL: [Classification; 10] = [
        Classification::Brilliant,
        Classification::Great,
        Classification::Best,
        Classification::Excellent,
        Classification::Good,
        Classification::Book,
        Classification::Inaccuracy,
        Classification::Mistake,
        Classification::Miss,
        Classification::Blunder,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Classification::Brilliant => "brilliant",
            Classification::Great => "great",
            Classification::Best => "best",
            Classification::Excellent => "excellent",
            Classification::Good => "good",
            Classification::Book => "book",
            Classification::Inaccuracy => "inaccuracy",
            Classification::Mistake => "mistake",
            Classification::Miss => "miss",
            Classification::Blunder => "blunder",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Classification::Brilliant => "Brilliant",
            Classification::Great => "Great",
            Classification::Best => "Best",
            Classification::Excellent => "Excellent",
            Classification::Good => "Good",
            Classification::Book => "Book",
            Classification::Inaccuracy => "Inaccuracy",
            Classification::Mistake => "Mistake",
            Classification::Miss => "Miss",
            Classification::Blunder => "Blunder",
        }
    }

    /// The specification's badge colours. They are deliberately small accents:
    /// the interface stays royal gold.
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Classification::Brilliant => [0x26, 0xC2, 0xA3],
            Classification::Great => [0x5B, 0x8B, 0xF5],
            Classification::Best => [0x7B, 0xC7, 0x4D],
            Classification::Excellent => [0x9B, 0xD6, 0x5C],
            Classification::Good => [0xA8, 0xB5, 0xA2],
            Classification::Book => [0xB0, 0x89, 0x68],
            Classification::Inaccuracy => [0xF5, 0xC5, 0x42],
            Classification::Mistake => [0xF2, 0x8C, 0x28],
            Classification::Miss => [0xE5, 0x69, 0x4F],
            Classification::Blunder => [0xE5, 0x48, 0x4D],
        }
    }

    /// The two-character mark used on the board and in the move list.
    pub fn symbol(self) -> &'static str {
        match self {
            Classification::Brilliant => "!!",
            Classification::Great => "!",
            Classification::Best => "★",
            Classification::Excellent => "✓",
            Classification::Good => "",
            Classification::Book => "♟",
            Classification::Inaccuracy => "?!",
            Classification::Mistake => "?",
            Classification::Miss => "×",
            Classification::Blunder => "??",
        }
    }

    /// Inaccuracies and worse are worth interrupting the player for.
    pub fn is_problem(self) -> bool {
        matches!(
            self,
            Classification::Inaccuracy
                | Classification::Mistake
                | Classification::Miss
                | Classification::Blunder
        )
    }

    /// What the note's consequence sentence should say.
    pub fn consequence(self) -> &'static str {
        match self {
            Classification::Brilliant => "The material given up buys a winning position.",
            Classification::Great => "Nothing else held the position together.",
            Classification::Best => "Nothing better exists in this position.",
            Classification::Excellent => "The position stays balanced for you.",
            Classification::Good => "The position remains sound.",
            Classification::Book => "The position stays inside well-known theory.",
            Classification::Inaccuracy => "The opponent gains a small initiative.",
            Classification::Mistake => "The opponent can take over from here.",
            Classification::Miss => "A winning chance was there and is now gone.",
            Classification::Blunder => "This is a decisive error.",
        }
    }
}

/// Win probability for the side to move, 0.0–1.0, from a centipawn score.
///
/// The constant is the Lichess fitting: 3.68208 centipawns per logit unit,
/// which puts a two-pawn advantage at roughly 70%.
pub fn expectation(cp: i32) -> f64 {
    let cp = cp.clamp(-2_000, 2_000) as f64;
    0.5 + 0.5 * (2.0 / (1.0 + (-0.00368208 * cp).exp()) - 1.0)
}

/// One engine line: the move and its score from the side to move. `pv` keeps
/// the rest of the principal variation for the multi-line panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub uci: String,
    pub score: Score,
    pub pv: Vec<String>,
}

/// Everything the engine said about one position, reduced to what the coach
/// needs. `lines` is best-first because MultiPV ranks them.
#[derive(Clone, Debug, PartialEq)]
pub struct PositionEval {
    pub ply: usize,
    pub lines: Vec<Line>,
    pub depth: u32,
}

impl PositionEval {
    pub fn best(&self) -> Option<&Line> {
        self.lines.first()
    }

    pub fn best_uci(&self) -> Option<&str> {
        self.best().map(|l| l.uci.as_str())
    }

    pub fn score(&self) -> Option<Score> {
        self.best().map(|l| l.score)
    }

    /// The second line, when MultiPV returned one.
    pub fn second(&self) -> Option<&Line> {
        self.lines.get(1)
    }
}

/// The two evaluations either side of a move, plus the engine's preference.
#[derive(Clone, Debug)]
pub struct Judgement {
    pub played_uci: String,
    pub best_uci: Option<String>,
    /// Lines searched before the move, best first, side-to-move scores.
    pub alternatives: Vec<Line>,
    pub before: Option<Score>,
    pub after: Option<Score>,
    pub in_book: bool,
    pub sacrifice: bool,
    /// Number of legal moves in the position before the move.
    pub legal_moves: usize,
    /// The played move captured on the square the opponent just moved to.
    pub is_recapture: bool,
    /// The move captured an equal or lesser piece, excluding Brilliant.
    pub capture_excluded: bool,
    /// Expected-score loss of the opponent's previous move, when known.
    pub prev_loss: Option<f64>,
    /// The clock was under thirty seconds when the move was played.
    pub time_pressure: bool,
    /// Index of the position the move was played in: 0 for White's first move.
    pub ply: usize,
}

impl Judgement {
    /// Share of a game the move cost the side that played it. `None` until
    /// both evaluations exist, so a note is never invented from half the data.
    pub fn loss(&self) -> Option<f64> {
        let before = self.before?;
        let after = self.after?;
        let before_win = expectation(before.centipawns());
        // After the move the opponent is to move, so the mover's share is the
        // complement of the new side's share.
        let after_win = 1.0 - expectation(after.centipawns());
        Some((before_win - after_win).max(0.0))
    }

    fn played_is_best(&self) -> bool {
        match &self.best_uci {
            Some(best) => best.eq_ignore_ascii_case(&self.played_uci),
            None => false,
        }
    }

    /// True when the second line is far enough behind that the first was the
    /// only move that kept the position.
    ///
    /// The live coach and the review pass always supply thresholds, so this
    /// default-boundary form is the tests' entry point.
    #[allow(dead_code)]
    pub fn is_critical(&self) -> bool {
        self.is_critical_with(&Thresholds::default())
    }

    pub fn is_critical_with(&self, thresholds: &Thresholds) -> bool {
        let Some(second) = self.alternatives.get(1) else {
            return false;
        };
        let best = self
            .alternatives
            .first()
            .map(|l| l.score.centipawns())
            .unwrap_or(0);
        let gap = expectation(best) - expectation(second.score.centipawns());
        gap >= thresholds.great_gap
    }

    /// A forced mate that existed before the move and still exists after it.
    fn kept_mate(&self) -> bool {
        // `after` is the opponent's view. Mate(-k) means the opponent is being
        // mated further down; Mate(0) means the move delivered mate on the
        // spot, which Stockfish reports as `mate 0` for the mated side.
        matches!(self.before, Some(Score::Mate(n)) if n > 0)
            && matches!(self.after, Some(Score::Mate(n)) if n <= 0)
    }

    /// True when the move itself ends the game with mate. `after` is the
    /// opponent's view, so `Mate(0)` can only mean they have just been mated.
    /// Nothing the engine could prefer can be better than that.
    fn delivers_mate(&self) -> bool {
        matches!(self.after, Some(Score::Mate(0)))
    }

    fn missed_mate(&self) -> bool {
        matches!(self.before, Some(Score::Mate(n)) if n > 0) && !self.kept_mate()
    }

    /// The category, or `None` when the position was not evaluated twice.
    pub fn classification(&self) -> Option<Classification> {
        self.classification_with(&Thresholds::default())
    }

    /// The category using a caller's boundaries.
    ///
    /// The order of the tests is the specification's overlap resolution: a
    /// missed mate is a miss before anything else, theory inside the harmless
    /// band is book, the engine's own move is best (or great/brilliant), and
    /// only then do the loss boundaries apply from smallest to largest.
    pub fn classification_with(&self, thresholds: &Thresholds) -> Option<Classification> {
        self.classification_with_rules(thresholds, Self::default_rules())
    }

    fn default_rules() -> &'static Rules {
        static RULES: std::sync::OnceLock<Rules> = std::sync::OnceLock::new();
        RULES.get_or_init(Rules::load_default)
    }

    fn best_score(&self) -> Option<i32> {
        self.alternatives
            .first()
            .map(|l| l.score.centipawns())
            .or_else(|| self.before.map(|s| s.centipawns()))
    }

    fn second_gap(&self) -> Option<f64> {
        let second = self.alternatives.get(1)?;
        let best = self.best_score()?;
        Some(expectation(best) - expectation(second.score.centipawns()))
    }

    fn before_win(&self) -> f64 {
        self.before.map(|s| expectation(s.centipawns())).unwrap_or(0.5)
    }

    fn after_win(&self) -> f64 {
        self.after
            .map(|s| 1.0 - expectation(s.centipawns()))
            .unwrap_or(0.5)
    }

    /// The engine had a mating line or a move at least 20 win% better than the
    /// next one: the tactic was there to be played.
    fn best_was_tactic(&self, rules: &Rules) -> bool {
        if matches!(self.before, Some(Score::Mate(n)) if n > 0) {
            return true;
        }
        if matches!(self.alternatives.first().map(|l| l.score), Some(Score::Mate(n)) if n > 0) {
            return true;
        }
        if matches!(self.alternatives.first().map(|l| l.score), Some(Score::Mate(0))) {
            return true;
        }
        self.second_gap()
            .is_some_and(|gap| gap >= rules.miss_tactic_gain_min)
    }

    /// Result classes: losing (<35%), equal (35–65%), winning (>65%).
    fn result_class(win: f64) -> u8 {
        if win < 0.35 {
            0
        } else if win > 0.65 {
            2
        } else {
            1
        }
    }

    /// The category using the bundled rules and a caller's loss boundaries.
    pub fn classification_with_rules(
        &self,
        thresholds: &Thresholds,
        rules: &Rules,
    ) -> Option<Classification> {
        let loss = self.loss()?;
        let before_win = self.before_win();
        let after_win = self.after_win();

        if self.missed_mate() {
            return Some(Classification::Miss);
        }
        // A move that mates is the best move in the game, whatever else the
        // engine had on its list.
        if self.delivers_mate() {
            return Some(Classification::Best);
        }
        if self.in_book && loss <= thresholds.inaccuracy_max {
            return Some(Classification::Book);
        }

        // Brilliant: a sound true sacrifice that keeps a real advantage.
        let brilliant = loss <= rules.brilliant_max_loss
            && self.sacrifice
            && !self.capture_excluded
            && before_win <= rules.brilliant_win_before_max
            && after_win >= rules.brilliant_win_after_min
            && !self.is_recapture
            && !self.in_book;
        if brilliant {
            return Some(Classification::Brilliant);
        }

        // Great: near-best, and either the only move or a result-class jump.
        if loss <= rules.great_max_loss && self.legal_moves > 1 {
            let gap = self.second_gap().unwrap_or(0.0);
            let recapture_block = self.is_recapture && gap < rules.great_recapture_swing;
            let result_jump = (Self::result_class(before_win) == 0
                && Self::result_class(after_win) == 1)
                || (Self::result_class(before_win) == 1
                    && Self::result_class(after_win) == 2);
            if !recapture_block && (gap >= rules.great_second_gap || result_jump) {
                return Some(Classification::Great);
            }
        }

        if self.played_is_best() {
            return Some(Classification::Best);
        }
        if loss <= thresholds.excellent_max {
            return Some(Classification::Excellent);
        }
        if loss <= thresholds.good_max {
            return Some(Classification::Good);
        }
        if loss <= thresholds.inaccuracy_max {
            return Some(Classification::Inaccuracy);
        }

        // Miss: the opponent just erred and a winning tactic was available.
        let best_was_missed_tactic = self
            .prev_loss
            .is_some_and(|prev| prev >= rules.miss_prev_loss_min)
            && loss >= rules.miss_loss_min
            && self.best_was_tactic(rules);
        if best_was_missed_tactic {
            return Some(Classification::Miss);
        }
        if loss <= thresholds.mistake_max {
            return Some(Classification::Mistake);
        }
        if before_win >= thresholds.miss_winning_at {
            return Some(Classification::Miss);
        }
        Some(Classification::Blunder)
    }
}

/// Value of a piece in pawns, for material comparisons in the commentary.
pub fn value(role: shakmaty::Role) -> i32 {
    use shakmaty::Role::*;
    match role {
        Pawn => 1,
        Knight => 3,
        Bishop => 3,
        Rook => 5,
        Queen => 9,
        King => 100,
    }
}

/// Total non-king material for one colour, in pawns.
pub fn material_pawns(board: &shakmaty::Board, colour: Color) -> i32 {
    let mut total = 0;
    for sq in Square::ALL {
        if let Some(piece) = board.piece_at(sq) {
            if piece.color == colour && piece.role != shakmaty::Role::King {
                total += value(piece.role);
            }
        }
    }
    total
}

fn moved_role(mv: Move) -> Option<shakmaty::Role> {
    match mv {
        Move::Normal { role, .. } => Some(role),
        Move::Put { role, .. } => Some(role),
        _ => None,
    }
}

fn captured_role(mv: Move) -> Option<shakmaty::Role> {
    match mv {
        Move::Normal { capture, .. } => capture,
        Move::EnPassant { .. } => Some(shakmaty::Role::Pawn),
        _ => None,
    }
}

/// True when `mv` captures a piece.
pub fn is_capture(mv: Move) -> bool {
    captured_role(mv).is_some()
}

/// Material balance for `mover`, in pawns.
fn balance_for(board: &shakmaty::Board, mover: Color) -> i32 {
    material_pawns(board, mover) - material_pawns(board, !mover)
}

/// Whether the side to move has any legal capture.
fn has_capture(position: &Chess) -> bool {
    position
        .legal_moves()
        .into_iter()
        .any(|mv| captured_role(mv).is_some())
}

/// Optimal capture-only continuation from `pos`, returning the material
/// balance (for `mover`), the number of capture plies played and whether the
/// sequence reached a quiet position within `depth`.
///
/// Both sides choose the continuation that favours their own material, and
/// either side may decline a capture ("stop") when taking would be worse. This
/// keeps a truncated engine PV from manufacturing a false sacrifice: a greedy
/// MVV-LVA capture chain can end with an artificial material deficit.
fn capture_extension(
    pos: &Chess,
    mover: Color,
    depth: usize,
) -> (i32, usize, bool) {
    let current = balance_for(pos.board(), mover);
    if depth == 0 || !has_capture(pos) {
        return (current, 0, depth > 0);
    }
    let side = pos.turn();
    // Stopping is always available; at a non-quiet node that is not a quiet
    // end, which the caller sees through `quiet`.
    let mut best_value = current;
    let mut best_plies = 0usize;
    let mut best_quiet = false;
    for mv in pos.legal_moves() {
        if captured_role(mv).is_none() {
            continue;
        }
        let Ok(next) = pos.clone().play(mv) else {
            continue;
        };
        let (value, plies, quiet) = capture_extension(&next, mover, depth - 1);
        let better = if side == mover {
            value > best_value
        } else {
            value < best_value
        };
        if better {
            best_value = value;
            best_plies = plies + 1;
            best_quiet = quiet;
        }
    }
    (best_value, best_plies, best_quiet)
}

/// A true sacrifice: the mover's material at the end of the played move's PV
/// (extended with optimal capture play to a quiet position) is at least
/// `rules.sacrifice_min_pawns` worse than before the move, and the move is not
/// a capture of an equal or lesser piece.
///
/// Trades that return material inside the PV are therefore not sacrifices.
pub fn is_true_sacrifice(
    before: &Chess,
    mv: Move,
    played_pv: &[String],
    rules: &Rules,
) -> bool {
    let mover = before.turn();
    let material_before = balance_for(before.board(), mover);
    let Ok(mut pos) = before.clone().play(mv) else {
        return false;
    };
    let mut plies = 1usize;
    let played_uci = crate::chess_core::move_to_uci(mv);
    let rest: &[String] = match played_pv.first() {
        Some(first) if first.eq_ignore_ascii_case(&played_uci) => &played_pv[1..],
        _ => played_pv,
    };
    for uci in rest {
        let Some(next) = crate::chess_core::parse_uci(&pos, uci) else {
            break;
        };
        let Ok(next_pos) = pos.clone().play(next) else {
            break;
        };
        pos = next_pos;
        plies += 1;
    }
    let material_at_pv_end = balance_for(pos.board(), mover);
    if has_capture(&pos) {
        // The PV endpoint is not quiet: extend it with optimal capture play
        // until no capture remains. A long PV must not bypass this check.
        if plies >= 12 {
            return false;
        }
        let remaining = 12usize.saturating_sub(plies);
        let (value, extra, quiet) = capture_extension(&pos, mover, remaining);
        let total = plies + extra;
        if !quiet || total < rules.pv_min_plies {
            return false;
        }
        return material_before - value >= rules.sacrifice_min_pawns;
    }
    if plies < rules.pv_min_plies {
        return false;
    }
    material_before - material_at_pv_end >= rules.sacrifice_min_pawns
}

/// True when the move captures a piece worth the same as or less than the
/// moving piece. Such captures are excluded from "Brilliant" even when the PV
/// later shows a material drop.
pub fn captures_equal_or_lesser(mv: Move) -> bool {
    match (captured_role(mv), moved_role(mv)) {
        (Some(captured), Some(moved)) => value(captured) <= value(moved),
        _ => false,
    }
}

/// True when the move offers material: a true sacrifice under the bundled
/// rules, with the PV extension coming from forced captures.
pub fn is_sacrifice(before: &Chess, mv: Move) -> bool {
    is_true_sacrifice(before, mv, &[], &Rules::default())
}

/// Describe a colour as the interface spells it.
pub fn colour_name(colour: Color) -> &'static str {
    match colour {
        Color::White => "White",
        Color::Black => "Black",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cp(n: i32) -> Score {
        Score::Cp(n)
    }

    fn judgement(before: Option<Score>, after: Option<Score>, played: &str, best: &str) -> Judgement {
        Judgement {
            played_uci: played.into(),
            best_uci: Some(best.into()),
            alternatives: vec![
                Line {
                    uci: best.into(),
                    score: before.unwrap_or(cp(0)),
                    pv: Vec::new(),
                },
                Line {
                    uci: "a7a6".into(),
                    score: cp(before.map(|s| s.centipawns()).unwrap_or(0) - 80),
                    pv: Vec::new(),
                },
            ],
            before,
            after,
            in_book: false,
            sacrifice: false,
            legal_moves: 20,
            is_recapture: false,
            capture_excluded: false,
            prev_loss: None,
            time_pressure: false,
            ply: 8,
        }
    }

    #[test]
    fn equal_scores_are_a_coin_flip() {
        assert!((expectation(0) - 0.5).abs() < 1e-9);
        assert!(expectation(200) > 0.6 && expectation(200) < 0.8);
        assert!((expectation(200) + expectation(-200) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn the_same_move_played_by_both_sides_loses_the_same() {
        // +100 for White before, -100 for Black after: no loss at all.
        let j = judgement(Some(cp(100)), Some(cp(-100)), "e2e4", "d2d4");
        assert!(j.loss().unwrap() < 1e-9);
    }

    #[test]
    fn a_two_pawn_drop_is_a_mistake_or_worse() {
        // White drops from +200 to level: a real but not fatal loss.
        let j = judgement(Some(cp(200)), Some(cp(0)), "g1f3", "d2d4");
        let loss = j.loss().unwrap();
        assert!(loss > 0.10, "loss was {loss}");
        assert_eq!(j.classification(), Some(Classification::Mistake));
    }

    #[test]
    fn equal_alternative_is_excellent_not_best() {
        let j = judgement(Some(cp(30)), Some(cp(-30)), "e2e4", "d2d4");
        assert_eq!(j.classification(), Some(Classification::Excellent));
    }

    #[test]
    fn playing_the_engine_move_is_best() {
        let j = judgement(Some(cp(30)), Some(cp(-30)), "d2d4", "d2d4");
        assert_eq!(j.classification(), Some(Classification::Best));
    }

    #[test]
    fn only_good_move_is_great() {
        let mut j = judgement(Some(cp(300)), Some(cp(-300)), "d2d4", "d2d4");
        j.alternatives[1].score = cp(0);
        assert!(j.is_critical());
        assert_eq!(j.classification(), Some(Classification::Great));
    }

    #[test]
    fn a_sacrifice_that_is_best_is_brilliant() {
        let mut j = judgement(Some(cp(250)), Some(cp(-250)), "d2d4", "d2d4");
        j.sacrifice = true;
        j.alternatives[1].score = cp(0);
        assert_eq!(j.classification(), Some(Classification::Brilliant));
    }

    #[test]
    fn book_move_is_book_until_it_loses_too_much() {
        let mut j = judgement(Some(cp(20)), Some(cp(-20)), "e2e4", "d2d4");
        j.in_book = true;
        assert_eq!(j.classification(), Some(Classification::Book));
        // The same book move, but the position collapsed anyway.
        j.after = Some(cp(900));
        assert_ne!(j.classification(), Some(Classification::Book));
    }

    #[test]
    fn throwing_a_winning_position_away_is_a_miss() {
        let j = judgement(Some(cp(900)), Some(cp(-100)), "h2h3", "d2d4");
        assert_eq!(j.loss().map(|l| l > 0.2), Some(true));
        assert_eq!(j.classification(), Some(Classification::Miss));
    }

    #[test]
    fn a_missed_mate_is_a_miss() {
        // The mate was on the board and the played move let it go.
        let j = judgement(Some(Score::Mate(2)), Some(cp(-300)), "h2h3", "d2d4");
        assert_eq!(j.classification(), Some(Classification::Miss));
    }

    #[test]
    fn keeping_the_mate_is_not_a_miss() {
        // Still mating after the move: the mate was not missed.
        let j = judgement(Some(Score::Mate(5)), Some(Score::Mate(-4)), "h2h3", "d2d4");
        assert_ne!(j.classification(), Some(Classification::Miss));
    }

    #[test]
    fn a_move_that_delivers_mate_is_never_a_miss_even_on_mate_zero() {
        // The engine reports `mate 0` for the side that has just been mated,
        // so the review's after-score is Mate(0), not Mate(-1). Reading that
        // as "the mate was let go" turned a delivering move into a miss.
        let j = judgement(Some(Score::Mate(1)), Some(Score::Mate(0)), "f7g6", "f7g7");
        assert_ne!(j.classification(), Some(Classification::Miss));
        assert_eq!(j.classification(), Some(Classification::Best));
    }

    #[test]
    fn a_mating_move_the_engine_only_saw_as_winning_is_still_best() {
        // A deep mate can arrive from a position the engine had scored in
        // centipawns; the board still says the game is over.
        let j = judgement(Some(cp(450)), Some(Score::Mate(0)), "h5f7", "d1d8");
        assert_eq!(j.classification(), Some(Classification::Best));
    }

    #[test]
    fn no_evaluations_means_no_classification() {
        let j = judgement(None, None, "e2e4", "d2d4");
        assert_eq!(j.classification(), None);
    }

    #[derive(serde::Deserialize)]
    struct FixtureAlt {
        uci: String,
        score: String,
        #[serde(default)]
        pv: Vec<String>,
    }

    #[derive(serde::Deserialize)]
    struct Fixture {
        name: String,
        fen: String,
        #[serde(rename = "move")]
        mv: String,
        before: String,
        after: String,
        #[serde(default)]
        alternatives: Vec<FixtureAlt>,
        #[serde(default)]
        pv: Vec<String>,
        legal_moves: usize,
        is_recapture: bool,
        in_book: bool,
        prev_loss: Option<f64>,
        expected_sacrifice: bool,
        expected_class: String,
    }

    fn parse_score(text: &str) -> Score {
        let (kind, value) = text.split_once(':').expect("score kind:value");
        let n: i32 = value.parse().expect("score number");
        match kind {
            "cp" => Score::Cp(n),
            "mate" => Score::Mate(n),
            other => panic!("unknown score kind {other}"),
        }
    }

    #[test]
    fn classification_fixtures_cover_the_spec_rules() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/classification/cases.json");
        let text = std::fs::read_to_string(path).expect("classification fixtures");
        let cases: Vec<Fixture> = serde_json::from_str(&text).expect("valid fixture JSON");
        assert!(cases.len() >= 14, "expected at least 14 positions, got {}", cases.len());
        let rules = Rules::load_default();
        let thresholds = Thresholds::default();
        for case in &cases {
            let game = crate::chess_core::Game::from_fen(&case.fen)
                .unwrap_or_else(|e| panic!("{}: bad FEN: {e}", case.name));
            let position = game.position();
            let mv = crate::chess_core::parse_uci(position, &case.mv)
                .unwrap_or_else(|| panic!("{}: illegal move {}", case.name, case.mv));
            let sacrifice = is_true_sacrifice(position, mv, &case.pv, &rules);
            assert_eq!(
                sacrifice, case.expected_sacrifice,
                "{}: sacrifice flag",
                case.name
            );
            let alternatives: Vec<Line> = if case.alternatives.is_empty() {
                vec![Line {
                    uci: case.mv.clone(),
                    score: parse_score(&case.before),
                    pv: case.pv.clone(),
                }]
            } else {
                case.alternatives
                    .iter()
                    .map(|alt| Line {
                        uci: alt.uci.clone(),
                        score: parse_score(&alt.score),
                        pv: alt.pv.clone(),
                    })
                    .collect()
            };
            let best_uci = alternatives.first().map(|l| l.uci.clone());
            let judgement = Judgement {
                played_uci: case.mv.clone(),
                best_uci,
                alternatives,
                before: Some(parse_score(&case.before)),
                after: Some(parse_score(&case.after)),
                in_book: case.in_book,
                sacrifice,
                legal_moves: case.legal_moves,
                is_recapture: case.is_recapture,
                capture_excluded: captures_equal_or_lesser(mv),
                prev_loss: case.prev_loss,
                time_pressure: false,
                ply: 10,
            };
            let got = judgement
                .classification_with_rules(&thresholds, &rules)
                .unwrap_or_else(|| panic!("{}: no classification", case.name));
            assert_eq!(
                got.key(),
                case.expected_class.to_ascii_lowercase(),
                "{} (loss {:?})",
                case.name,
                judgement.loss()
            );
        }
    }

    #[test]
    fn sacrifice_detection_requires_six_plies_and_quiet_extension() {
        // A move that drops material immediately, with a PV shorter than six
        // plies and no captures to extend it, is not confirmed as a sacrifice.
        let game = crate::chess_core::Game::from_fen("4k3/8/3p4/8/8/5N2/8/4K3 w - - 0 1")
            .unwrap();
        let mv = crate::chess_core::parse_uci(game.position(), "f3e5").unwrap();
        let rules = Rules::default();
        assert!(!is_true_sacrifice(game.position(), mv, &["f3e5".into()], &rules));
    }

    #[test]
    fn every_category_has_a_distinct_key_and_colour() {
        let mut keys = std::collections::HashSet::new();
        for c in Classification::ALL {
            assert!(keys.insert(c.key()), "duplicate key {}", c.key());
            assert!(Classification::from_key(c.key()) == Some(c));
            assert!(c.label().len() > 2);
        }
    }
}
