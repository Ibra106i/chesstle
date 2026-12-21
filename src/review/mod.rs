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

/// The complete tuning surface for the Brilliant rule. Every number the
/// classifier uses to decide "good piece sacrifice" lives here and nowhere
/// else. Win-percentage values are percentage points (0–100) from the mover's
/// point of view; material values use pawns (P=1, N/B=3, R=5, Q=9).
pub const BRILLIANT_MAX_WINPCT_LOSS: f64 = 2.0;
pub const BRILLIANT_MIN_SACRIFICE: i32 = 3;
pub const BRILLIANT_LENIENT_RATING: u32 = 1200;
pub const BRILLIANT_MIN_SACRIFICE_LENIENT: i32 = 2;
pub const BRILLIANT_MAX_WINPCT_BEFORE: f64 = 80.0;
pub const BRILLIANT_MIN_WINPCT_AFTER: f64 = 45.0;

/// Caps for the legacy material-trace diagnostic helper. These do not decide
/// Brilliant, which uses SEE and the `BRILLIANT_*` constants above.
pub const SACRIFICE_TRACE_MIN_CONSECUTIVE_PLIES: usize = 3;
pub const SACRIFICE_TRACE_MAX_PLIES: usize = 16;

/// The sacrifice threshold for a known player rating. The review pipeline does
/// not carry a profile rating today, so callers pass `None` and get the strict
/// default; the lenient branch is ready for a caller that does know it.
pub fn brilliant_min_sacrifice(rating: Option<u32>) -> i32 {
    match rating {
        Some(r) if r < BRILLIANT_LENIENT_RATING => BRILLIANT_MIN_SACRIFICE_LENIENT,
        _ => BRILLIANT_MIN_SACRIFICE,
    }
}

/// The classification constants from `review_config.toml`.
///
/// They are loaded once from the repository file with a small flat TOML
/// reader (section names are ignored, keys are unique) and fall back to the
/// values below if the file is unreadable. `Thresholds` remains the per-profile
/// override for the loss boundaries; these rules cover the Brilliant, Great and
/// Miss special cases.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub sacrifice_min_consecutive_plies: usize,
    pub sacrifice_max_plies: usize,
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
            sacrifice_min_consecutive_plies: SACRIFICE_TRACE_MIN_CONSECUTIVE_PLIES,
            sacrifice_max_plies: SACRIFICE_TRACE_MAX_PLIES,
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
                v.parse::<f64>()
                    .map_err(|_| format!("invalid number for {key}: {v}"))
            };
            match key {
                "sacrifice_min_consecutive_plies" => {
                    rules.sacrifice_min_consecutive_plies = number(value)?.round().max(1.0) as usize
                }
                "sacrifice_max_plies" => {
                    rules.sacrifice_max_plies = number(value)?.round().max(1.0) as usize
                }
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

    pub fn to_json(self) -> String {
        serde_json::to_string(&self).unwrap_or_else(|_| "{}".into())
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
            Classification::Mistake => [0xD1, 0x8F, 0x4C],
            Classification::Miss => [0xE5, 0x69, 0x4F],
            Classification::Blunder => [0xE5, 0x48, 0x4D],
        }
    }

    /// The two-character mark used on the board and in the move list.
    #[allow(dead_code)] // badges use the classification colour; mark text is kept for exports.
    pub fn symbol(self) -> &'static str {
        match self {
            Classification::Brilliant => "!!",
            Classification::Great => "!",
            Classification::Best => "*",
            Classification::Excellent => "+",
            Classification::Good => "",
            Classification::Book => "bk",
            Classification::Inaccuracy => "?!",
            Classification::Mistake => "?",
            Classification::Miss => "x",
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
    // The ±10,000 sentinel used by `Score::Mate` is a proven mate, so its
    // expected score is exact rather than merely very close.
    if cp >= 10_000 {
        return 1.0;
    }
    if cp <= -10_000 {
        return 0.0;
    }
    let cp = cp.clamp(-2_000, 2_000) as f64;
    0.5 + 0.5 * (2.0 / (1.0 + (-0.00368208 * cp).exp()) - 1.0)
}

/// The centipawn score that produced `win` under [`expectation`]. Stored
/// review rows keep alternatives as expected scores, so the retry helper uses
/// this to rebuild the same line inputs the pipeline had.
pub fn cp_from_expectation(win: f64) -> i32 {
    let p = win.clamp(0.0001, 0.9999);
    let cp = ((p / (1.0 - p)).ln() / 0.00368208).round() as i32;
    cp.clamp(-10_000, 10_000)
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
    /// Diagnostic only: the move captured an equal or lesser piece. Brilliant
    /// now uses SEE rather than this flag.
    #[allow(dead_code)]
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
    #[allow(dead_code)] // default-threshold entry point; screens pass explicit thresholds.
    pub fn is_critical(&self) -> bool {
        self.is_critical_with(&Thresholds::default())
    }

    #[allow(dead_code)] // explicit-threshold form used by the review pipeline.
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
        self.before
            .map(|s| expectation(s.centipawns()))
            .unwrap_or(0.5)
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
        if matches!(
            self.alternatives.first().map(|l| l.score),
            Some(Score::Mate(0))
        ) {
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

        // Brilliant: a best/near-best, genuine piece sacrifice from a position
        // that was not already winning, keeping the mover's chances alive.
        // `sacrifice` is the SEE-qualified flag from `is_true_sacrifice`; the
        // remaining checks here are the cheap gates and the mate edge cases.
        let loss_pct = loss * 100.0;
        let before_pct = before_win * 100.0;
        let after_pct = after_win * 100.0;
        let mated_by_opponent = matches!(self.after, Some(Score::Mate(n)) if n > 0);
        let brilliant = loss_pct <= BRILLIANT_MAX_WINPCT_LOSS
            && self.sacrifice
            && self.legal_moves > 1
            && !self.is_recapture
            && !self.in_book
            && !mated_by_opponent
            && before_pct <= BRILLIANT_MAX_WINPCT_BEFORE
            && after_pct >= BRILLIANT_MIN_WINPCT_AFTER;
        if brilliant {
            return Some(Classification::Brilliant);
        }

        // Great: near-best, and either the only move or a result-class jump.
        if loss <= rules.great_max_loss && self.legal_moves > 1 {
            let gap = self.second_gap().unwrap_or(0.0);
            let recapture_block = self.is_recapture && gap < rules.great_recapture_swing;
            let result_jump = (Self::result_class(before_win) == 0
                && Self::result_class(after_win) == 1)
                || (Self::result_class(before_win) == 1 && Self::result_class(after_win) == 2);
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
        if let Some(piece) = board.piece_at(sq)
            && piece.color == colour
            && piece.role != shakmaty::Role::King
        {
            total += value(piece.role);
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

/// Material balance for `mover` after playing through a candidate line.
///
/// Quiescence extension for the sacrifice trace: when the engine PV stops in a
/// check or with captures still on the board, continue with the material-best
/// legal continuation until the position is quiet or `depth` runs out. Both
/// sides stop voluntarily when taking would be worse; in check there is no
/// stop option. The returned line is the moves played from `pos`.
fn quiescence_line(pos: &Chess, mover: Color, depth: usize) -> (Vec<Move>, i32) {
    let mut cache = std::collections::HashMap::new();
    quiescence_ab(pos, mover, depth, i32::MIN / 4, i32::MAX / 4, &mut cache)
}

/// Alpha-beta search behind [`quiescence_line`]. Values are material for
/// `mover`: nodes where `mover` is to move maximise, replies minimise. A
/// transposition table keyed on `(zobrist, remaining depth)` keeps capture
/// chains that converge on the same position cheap, which matters because
/// this runs for every candidate move of every reviewed game.
fn quiescence_ab(
    pos: &Chess,
    mover: Color,
    depth: usize,
    mut alpha: i32,
    mut beta: i32,
    cache: &mut std::collections::HashMap<(u64, usize), (Vec<Move>, i32)>,
) -> (Vec<Move>, i32) {
    use shakmaty::zobrist::Zobrist64;
    let current = balance_for(pos.board(), mover);
    if depth == 0 {
        return (Vec::new(), current);
    }
    let key = (
        pos.zobrist_hash::<Zobrist64>(shakmaty::EnPassantMode::Legal)
            .0,
        depth,
    );
    if let Some(hit) = cache.get(&key) {
        return hit.clone();
    }
    let in_check = pos.is_check();
    let maximizing = pos.turn() == mover;
    let mut candidates: Vec<Move> = Vec::new();
    for mv in pos.legal_moves() {
        if in_check || captured_role(mv).is_some() {
            candidates.push(mv);
        }
    }
    if !in_check && candidates.is_empty() {
        let result = (Vec::new(), current);
        cache.insert(key, result.clone());
        return result;
    }
    // Biggest captures first: alpha-beta prunes most of the rest.
    candidates.sort_by_key(|mv| {
        let gain = captured_role(*mv).map(value).unwrap_or(0);
        let cost = moved_role(*mv).map(value).unwrap_or(0);
        std::cmp::Reverse(gain * 16 - cost)
    });

    // Standing pat is an option unless in check.
    let mut best_value = current;
    let mut best_line: Vec<Move> = Vec::new();
    let mut have_candidate = !in_check;
    if maximizing {
        alpha = alpha.max(current);
    } else {
        beta = beta.min(current);
    }
    if alpha >= beta {
        return (best_line, best_value);
    }

    let mut cutoff = false;
    for mv in candidates {
        let Ok(next) = pos.clone().play(mv) else {
            continue;
        };
        let (mut line, value) = quiescence_ab(&next, mover, depth - 1, alpha, beta, cache);
        line.insert(0, mv);
        let better = if !have_candidate {
            true
        } else if maximizing {
            value > best_value
        } else {
            value < best_value
        };
        if better {
            have_candidate = true;
            best_value = value;
            best_line = line;
        }
        if maximizing {
            alpha = alpha.max(best_value);
        } else {
            beta = beta.min(best_value);
        }
        if alpha >= beta {
            cutoff = true;
            break;
        }
    }
    let result = (best_line, best_value);
    if !cutoff {
        cache.insert(key, result.clone());
    }
    result
}

/// One position along the material trace used to detect a sacrifice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SacrificeTracePoint {
    /// 1 for the played move, 2 for the next ply, and so on.
    pub ply: usize,
    pub uci: String,
    /// Mover's material balance in pawns, relative to the mover.
    pub balance: i32,
    /// How far below the mover's balance before the move this point is.
    pub deficit: i32,
}

/// Material trace along the played move's PV (capped at
/// `rules.sacrifice_max_plies`), extended past a check or capture at the PV
/// endpoint until the position is quiet. `mate_for_mover` is true when the
/// trace ends with the opponent checkmated.
pub fn sacrifice_trace(
    before: &Chess,
    mv: Move,
    played_pv: &[String],
    rules: &Rules,
) -> (Vec<SacrificeTracePoint>, bool) {
    let mover = before.turn();
    let material_before = balance_for(before.board(), mover);
    let max_plies = rules.sacrifice_max_plies.max(1);
    let Ok(mut pos) = before.clone().play(mv) else {
        return (Vec::new(), false);
    };
    let mut trace = Vec::new();
    let push = |ply: usize, uci: String, position: &Chess, trace: &mut Vec<SacrificeTracePoint>| {
        let balance = balance_for(position.board(), mover);
        trace.push(SacrificeTracePoint {
            ply,
            uci,
            balance,
            deficit: material_before - balance,
        });
    };
    push(1, crate::chess_core::move_to_uci(mv), &pos, &mut trace);
    let played_uci = crate::chess_core::move_to_uci(mv);
    let rest: &[String] = match played_pv.first() {
        Some(first) if first.eq_ignore_ascii_case(&played_uci) => &played_pv[1..],
        _ => played_pv,
    };
    for uci in rest {
        if trace.len() >= max_plies {
            break;
        }
        let Some(next) = crate::chess_core::parse_uci(&pos, uci) else {
            break;
        };
        let Ok(next_pos) = pos.clone().play(next) else {
            break;
        };
        pos = next_pos;
        push(trace.len() + 1, uci.clone(), &pos, &mut trace);
    }
    // Extend past the PV endpoint when it is not quiet (check or captures).
    while trace.len() < max_plies && (pos.is_check() || has_capture(&pos)) {
        let remaining = max_plies - trace.len();
        let (line, _) = quiescence_line(&pos, mover, remaining);
        if line.is_empty() {
            break;
        }
        for next in line {
            if trace.len() >= max_plies {
                break;
            }
            let uci = crate::chess_core::move_to_uci(next);
            let Ok(next_pos) = pos.clone().play(next) else {
                break;
            };
            pos = next_pos;
            push(trace.len() + 1, uci, &pos, &mut trace);
        }
    }
    let mate_for_mover = pos.is_checkmate() && pos.turn() != mover;
    (trace, mate_for_mover)
}

/// Static exchange gain for `side` if it starts capturing on `sq`.
fn see_capture_gain(board: &shakmaty::Board, sq: Square, side: Color) -> i32 {
    let Some(target) = board.piece_at(sq) else {
        return 0;
    };
    if target.color == side {
        return 0;
    }
    see_recapture(board, sq, side, value(target.role))
}

fn least_valuable_attacker(
    board: &shakmaty::Board,
    sq: Square,
    side: Color,
) -> Option<(Square, shakmaty::Piece)> {
    let mut best: Option<(Square, shakmaty::Piece)> = None;
    for from in board.attacks_to(sq, side, board.occupied()) {
        let Some(piece) = board.piece_at(from) else {
            continue;
        };
        if best.is_none_or(|(_, b)| value(piece.role) < value(b.role)) {
            best = Some((from, piece));
        }
    }
    best
}

/// Net material gain for `side` from the capture sequence on `sq`, where the
/// piece currently on `sq` is worth `target`. Standard SEE: each side may
/// decline a capture that would lose material, and the least valuable attacker
/// is used first.
fn see_recapture(board: &shakmaty::Board, sq: Square, side: Color, target: i32) -> i32 {
    let Some((from, piece)) = least_valuable_attacker(board, sq, side) else {
        return 0;
    };
    let attacker_value = value(piece.role);
    if piece.role == shakmaty::Role::King {
        // A king can only take if the square is not defended; no piece can
        // legally recapture a king.
        let defended = !board
            .attacks_to(sq, side.other(), board.occupied())
            .is_empty();
        return if defended { 0 } else { target };
    }
    let mut next = board.clone();
    let _ = next.remove_piece_at(sq);
    let _ = next.remove_piece_at(from);
    next.set_piece_at(sq, piece);
    let reply = see_recapture(&next, sq, side.other(), attacker_value);
    (target - reply.max(0)).max(0)
}

/// True when the engine PV shows the initial material loss being restored
/// within the next two plies (an even trade or a recapture).
fn recapture_restores_within_two_plies(
    before: &Chess,
    mv: Move,
    played_pv: &[String],
    mover: Color,
    min_sacrifice: i32,
) -> bool {
    let material_before = balance_for(before.board(), mover);
    let Ok(mut pos) = before.clone().play(mv) else {
        return false;
    };
    let played_uci = crate::chess_core::move_to_uci(mv);
    let rest: &[String] = match played_pv.first() {
        Some(first) if first.eq_ignore_ascii_case(&played_uci) => &played_pv[1..],
        _ => played_pv,
    };
    let mut reached = false;
    for uci in rest.iter().take(2) {
        let Some(next) = crate::chess_core::parse_uci(&pos, uci) else {
            break;
        };
        let Ok(next_pos) = pos.clone().play(next) else {
            break;
        };
        pos = next_pos;
        let deficit = material_before - balance_for(pos.board(), mover);
        if deficit >= min_sacrifice {
            reached = true;
        } else if reached {
            return true;
        }
    }
    false
}

/// A genuine piece sacrifice, measured with static exchange evaluation:
///
/// - the moved piece lands on a square where the exchange loses at least
///   `min_sacrifice` pawns after crediting any piece it captured, or
/// - the move leaves an already-present friendly piece newly en prise for at
///   least that much.
///
/// Exclusions: a move that only answers a check, rescues a hanging piece,
/// captures an undefended piece, or whose PV restores the material within the
/// next two plies is never a sacrifice.
pub fn is_true_sacrifice_with_min(
    before: &Chess,
    mv: Move,
    played_pv: &[String],
    min_sacrifice: i32,
) -> bool {
    is_true_sacrifice_with_min_pv(before, mv, Some(played_pv), min_sacrifice)
}

/// The shared sacrifice test. Pass `None` for `played_pv` only when the caller
/// could not obtain a principal variation; that skips exactly the PV-dependent
/// `recapture_restores_within_two_plies` exclusion. Every SEE-based exclusion
/// still applies.
pub fn is_true_sacrifice_with_min_pv(
    before: &Chess,
    mv: Move,
    played_pv: Option<&[String]>,
    min_sacrifice: i32,
) -> bool {
    let min_sacrifice = min_sacrifice.max(1);
    let mover = before.turn();
    let opponent = !mover;

    // Only answering a check is excluded.
    if before.is_check() {
        return false;
    }
    let Ok(after) = before.clone().play(mv) else {
        return false;
    };
    let before_board = before.board();
    let after_board = after.board();
    let from = mv.from();
    let to = mv.to();

    // Capturing an undefended piece is excluded.
    if captured_role(mv).is_some() {
        let defenders = before_board.attacks_to(to, opponent, before_board.occupied());
        if defenders.is_empty() {
            return false;
        }
    }

    // Rescuing a hanging piece is excluded: a friendly piece that could be won
    // before the move and is safe afterwards.
    for sq in Square::ALL {
        let Some(piece) = before_board.piece_at(sq) else {
            continue;
        };
        if piece.color != mover || piece.role == shakmaty::Role::King {
            continue;
        }
        if see_capture_gain(before_board, sq, opponent) <= 0 {
            continue;
        }
        let now_sq = if Some(sq) == from { to } else { sq };
        let Some(still) = after_board.piece_at(now_sq) else {
            continue;
        };
        if still.color != mover {
            continue;
        }
        if see_capture_gain(after_board, now_sq, opponent) <= 0 {
            return false;
        }
    }

    let captured_value = captured_role(mv).map(value).unwrap_or(0);

    // (a) The moved piece lands on an attacked square and loses material.
    let moved_on_board = after_board
        .piece_at(to)
        .is_some_and(|p| p.color == mover && p.role != shakmaty::Role::King);
    let case_a = if moved_on_board {
        see_capture_gain(after_board, to, opponent) - captured_value
    } else {
        0
    };

    // (b) An existing friendly piece becomes newly en prise.
    let mut case_b = 0;
    for sq in Square::ALL {
        if sq == to {
            continue;
        }
        let Some(piece) = after_board.piece_at(sq) else {
            continue;
        };
        if piece.color != mover || piece.role == shakmaty::Role::King {
            continue;
        }
        let Some(before_piece) = before_board.piece_at(sq) else {
            continue;
        };
        if before_piece.color != mover {
            continue;
        }
        if see_capture_gain(before_board, sq, opponent) > 0 {
            continue; // already hanging, not newly en prise
        }
        let gain = see_capture_gain(after_board, sq, opponent);
        if gain > 0 {
            case_b = case_b.max(gain - captured_value);
        }
    }

    if case_a.max(case_b) < min_sacrifice {
        return false;
    }
    if let Some(played_pv) = played_pv
        && recapture_restores_within_two_plies(before, mv, played_pv, mover, min_sacrifice)
    {
        return false;
    }
    true
}

/// A true sacrifice: the SEE-qualified piece sacrifice under the Brilliant
/// constants. The legacy `rules` argument is kept for callers and diagnostics;
/// Brilliant tuning lives in the `BRILLIANT_*` constants.
pub fn is_true_sacrifice(before: &Chess, mv: Move, played_pv: &[String], _rules: &Rules) -> bool {
    is_true_sacrifice_with_min(before, mv, played_pv, brilliant_min_sacrifice(None))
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

/// Every input to a move classification. The post-game pipeline, the live
/// coach and the retry helper all build this and call [`classify_move`], so a
/// category cannot drift between the paths.
pub struct ClassificationInput<'a> {
    pub position: &'a Chess,
    pub mv: Move,
    pub played_uci: &'a str,
    pub best_uci: Option<String>,
    /// Lines searched before the move, best first, side-to-move scores.
    pub alternatives: Vec<Line>,
    pub before: Option<Score>,
    pub after: Option<Score>,
    pub in_book: bool,
    pub legal_moves: usize,
    pub is_recapture: bool,
    pub prev_loss: Option<f64>,
    pub time_pressure: bool,
    pub ply: usize,
    /// The principal variation starting with the played move. `None` explicitly
    /// skips only the PV-dependent recapture-restoration exclusion.
    pub played_pv: Option<&'a [String]>,
}

/// The single classification path for every caller: build the sacrifice flag
/// from the shared SEE test, assemble the `Judgement`, and apply the shared
/// thresholds and rules.
pub fn classify_move(
    input: ClassificationInput<'_>,
    thresholds: &Thresholds,
    rules: &Rules,
) -> Option<(Judgement, Classification)> {
    let sacrifice = !input.is_recapture
        && is_true_sacrifice_with_min_pv(
            input.position,
            input.mv,
            input.played_pv,
            brilliant_min_sacrifice(None),
        );
    let judgement = Judgement {
        played_uci: input.played_uci.to_string(),
        best_uci: input.best_uci,
        alternatives: input.alternatives,
        before: input.before,
        after: input.after,
        in_book: input.in_book,
        sacrifice,
        legal_moves: input.legal_moves,
        is_recapture: input.is_recapture,
        capture_excluded: captures_equal_or_lesser(input.mv),
        prev_loss: input.prev_loss,
        time_pressure: input.time_pressure,
        ply: input.ply,
    };
    let class = judgement.classification_with_rules(thresholds, rules)?;
    Some((judgement, class))
}

/// The played move's principal variation from a `PositionEval`, when the move
/// was one of the search's lines. `None` means the caller has no PV for it.
pub fn played_pv_from_eval(before_eval: &PositionEval, played_uci: &str) -> Option<Vec<String>> {
    before_eval
        .lines
        .iter()
        .find(|l| l.uci.eq_ignore_ascii_case(played_uci))
        .map(|l| l.pv.clone())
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

    fn judgement(
        before: Option<Score>,
        after: Option<Score>,
        played: &str,
        best: &str,
    ) -> Judgement {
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
        /// Optional SAN moves from the standard start position to reach the
        /// fixture position. When present, the position is built by replaying
        /// these SAN moves through shakmaty; an illegal SAN invalidates it.
        #[serde(default)]
        moves: Vec<String>,
        /// Optional SAN of the played move, checked against `mv`.
        #[serde(default)]
        san: Option<String>,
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
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/classification/cases.json"
        );
        let text = std::fs::read_to_string(path).expect("classification fixtures");
        let cases: Vec<Fixture> = serde_json::from_str(&text).expect("valid fixture JSON");
        assert!(
            cases.len() >= 14,
            "expected at least 14 positions, got {}",
            cases.len()
        );
        let rules = Rules::load_default();
        let thresholds = Thresholds::default();
        for case in &cases {
            let game = if case.moves.is_empty() {
                crate::chess_core::Game::from_fen(&case.fen)
                    .unwrap_or_else(|e| panic!("{}: bad FEN: {e}", case.name))
            } else {
                let mut board = Chess::default();
                for san_text in &case.moves {
                    let parsed = shakmaty::san::SanPlus::from_ascii(san_text.as_bytes())
                        .unwrap_or_else(|e| panic!("{}: invalid SAN {san_text}: {e}", case.name));
                    let played = parsed
                        .san
                        .to_move(&board)
                        .unwrap_or_else(|_| panic!("{}: illegal SAN {san_text}", case.name));
                    board = board.clone().play(played).unwrap_or_else(|e| {
                        panic!("{}: unplayable SAN {san_text}: {e}", case.name)
                    });
                }
                let fen = shakmaty::fen::Fen::from_position(&board, shakmaty::EnPassantMode::Legal)
                    .to_string();
                if !case.fen.is_empty() {
                    assert_eq!(fen, case.fen, "{}: SAN replay FEN differs", case.name);
                }
                crate::chess_core::Game::from_fen(&fen)
                    .unwrap_or_else(|e| panic!("{}: bad replayed FEN: {e}", case.name))
            };
            let position = game.position();
            let mv = crate::chess_core::parse_uci(position, &case.mv)
                .unwrap_or_else(|| panic!("{}: illegal move {}", case.name, case.mv));
            if let Some(expected_san) = &case.san {
                let got_san = shakmaty::san::SanPlus::from_move(position.clone(), mv).to_string();
                assert_eq!(&got_san, expected_san, "{}: SAN of played move", case.name);
            }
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

    fn play_san_line(sans: &[&str]) -> Chess {
        let mut board = Chess::default();
        for san_text in sans {
            let parsed = shakmaty::san::SanPlus::from_ascii(san_text.as_bytes())
                .unwrap_or_else(|e| panic!("invalid SAN {san_text}: {e}"));
            let played = parsed
                .san
                .to_move(&board)
                .unwrap_or_else(|_| panic!("illegal SAN {san_text}"));
            board = board.play(played).expect("playable SAN");
        }
        board
    }

    fn classify_position(
        fen: &str,
        mv_uci: &str,
        pv: &[&str],
        before: Score,
        after: Score,
    ) -> (bool, Option<Classification>) {
        let game = crate::chess_core::Game::from_fen(fen).expect("fixture FEN");
        let position = game.position();
        let mv = crate::chess_core::parse_uci(position, mv_uci).expect("fixture move");
        let pv_vec: Vec<String> = pv.iter().map(|s| s.to_string()).collect();
        let sacrifice = is_true_sacrifice(position, mv, &pv_vec, &Rules::default());
        let mut j = judgement(Some(before), Some(after), mv_uci, mv_uci);
        j.sacrifice = sacrifice;
        j.legal_moves = position.legal_moves().len();
        j.alternatives[0].pv = pv_vec;
        (sacrifice, j.classification())
    }

    #[test]
    fn quiet_equal_move_is_not_brilliant() {
        // Game 40, ply 6: White plays the quiet central push 4.e4 in a level
        // position (Stockfish 1s: cp 58 before, cp -65 after, i.e. a tiny gain).
        let (sacrifice, class) = classify_position(
            "rnb1kbnr/ppq1pppp/2p5/3p4/3P4/2P5/PP1NPPPP/R1BQKBNR w KQkq - 0 4",
            "e2e4",
            &["e2e4", "d5e4", "d2e4"],
            cp(58),
            cp(-65),
        );
        assert!(!sacrifice);
        assert_eq!(class, Some(Classification::Best));
    }

    #[test]
    fn even_trade_and_recapture_are_not_sacrifices() {
        let rules = Rules::default();
        let knight_trade =
            crate::chess_core::Game::from_fen("r3k3/8/4n3/8/3N4/8/8/4K3 w - - 0 1").unwrap();
        let mv = crate::chess_core::parse_uci(knight_trade.position(), "d4e6").unwrap();
        assert!(!is_true_sacrifice(knight_trade.position(), mv, &[], &rules));

        let recapture =
            crate::chess_core::Game::from_fen("4k3/8/8/8/3p4/2P5/8/4K3 w - - 0 1").unwrap();
        let mv = crate::chess_core::parse_uci(recapture.position(), "c3d4").unwrap();
        assert!(!is_true_sacrifice(recapture.position(), mv, &[], &rules));
    }

    #[test]
    fn knight_attacked_by_bishop_but_defended_by_pawn_is_not_a_sacrifice() {
        // 1.Nc3?? puts the knight on c3, attacked by the a5 bishop but
        // defended by the b2 pawn: SEE sees an even 3-for-3 exchange, not a
        // sacrifice. Stockfish 1s: cp 0 before and after.
        let (sacrifice, class) = classify_position(
            "4k3/8/8/b7/8/8/1P6/1N2K3 w - - 0 1",
            "b1c3",
            &["b1c3", "a5d8"],
            cp(0),
            cp(0),
        );
        assert!(!sacrifice);
        assert_ne!(class, Some(Classification::Brilliant));
    }

    #[test]
    fn answering_check_only_is_not_a_sacrifice() {
        // White is in check from the e8 rook; 1.Ne3 interposes and loses the
        // knight to Rxe3+, but a move that only answers check is excluded.
        // Stockfish 1s: cp -24 before, cp 494 after from Black's view.
        let (sacrifice, class) = classify_position(
            "4r1k1/8/8/8/8/8/6N1/4K3 w - - 0 1",
            "g2e3",
            &["g2e3", "e8e3"],
            cp(-24),
            cp(494),
        );
        assert!(!sacrifice);
        assert_ne!(class, Some(Classification::Brilliant));
    }

    #[test]
    fn genuine_sound_piece_sacrifice_from_roughly_equal_position_is_brilliant() {
        // Lichess puzzle 2IgFZ: 27.Rxc8! is a rook sacrifice for a perpetual/
        // active attack. Stockfish 1s: cp 39 before, cp -25 after from Black's
        // view (mover still about 53.5%).
        let pv = [
            "c1c8", "d7c8", "e1e8", "b4f8", "e8f8", "g8f8", "b3d5", "f8e7", "d5c6", "e7d6",
        ];
        let (sacrifice, class) = classify_position(
            "2r3k1/p2b1ppp/1p6/1P1n4/Pq3PP1/1B1P3P/1K6/2Q1R3 w - - 1 27",
            "c1c8",
            &pv,
            cp(39),
            cp(-25),
        );
        assert!(sacrifice);
        assert_eq!(class, Some(Classification::Brilliant));
    }

    #[test]
    fn second_genuine_sound_piece_sacrifice_from_equal_position_is_brilliant() {
        // Lichess puzzle HoIaT: 27.Rxh5!! sacrifices the rook on an open king.
        // Stockfish 1s: cp 0 before, cp -458 after from Black's view (White
        // has about 84.4%).
        let pv = [
            "h2h5", "g6h5", "e5h5", "h7g7", "h5g4", "g7h6", "g4g5", "h6h7",
        ];
        let (sacrifice, class) = classify_position(
            "3r1r2/1pp2p1k/1n2p1p1/p3Q2p/q1PP1P2/8/1P3P1R/2R2K2 w - - 4 27",
            "h2h5",
            &pv,
            cp(0),
            cp(-458),
        );
        assert!(sacrifice);
        assert_eq!(class, Some(Classification::Brilliant));
    }

    #[test]
    fn legals_mate_queen_sacrifice_is_brilliant() {
        // Legal's Mate: 5.Nxe5!! dxe5 6.Bxf7+ Ke7 7.Qd6#. Stockfish 1s:
        // cp 192 before, cp -182 after from Black's view.
        let pv = ["f3e5", "d6e5", "d1g4", "f8h6", "g4f3", "g8f6"];
        let (sacrifice, class) = classify_position(
            "rn1qkbnr/ppp2p1p/3p2p1/4p3/2B1P1b1/2N2N2/PPPP1PPP/R1BQK2R w KQkq - 0 5",
            "f3e5",
            &pv,
            cp(192),
            cp(-182),
        );
        assert!(sacrifice);
        assert_eq!(class, Some(Classification::Brilliant));
    }

    #[test]
    fn bad_sacrifice_that_loses_is_never_brilliant() {
        // Scholar's-mate country: 3.Qxe5+?? Nxe5 drops the queen for a pawn.
        // Stockfish 1s: cp -37 before, cp 660 after from Black's view.
        let game = crate::chess_core::Game::from_fen(
            "r1bqkbnr/pppp1ppp/2n5/4p2Q/4P3/8/PPPP1PPP/RNB1KBNR w KQkq - 2 3",
        )
        .unwrap();
        let position = game.position();
        let mv = crate::chess_core::parse_uci(position, "h5e5").unwrap();
        let pv: Vec<String> = ["h5e5", "c6e5"].iter().map(|s| s.to_string()).collect();
        assert!(is_true_sacrifice(position, mv, &pv, &Rules::default()));
        let mut j = judgement(Some(cp(-37)), Some(cp(660)), "h5e5", "f1c4");
        j.sacrifice = true;
        let class = j.classification();
        assert_ne!(class, Some(Classification::Brilliant));
        assert!(matches!(
            class,
            Some(Classification::Mistake | Classification::Blunder | Classification::Miss)
        ));
    }

    #[test]
    fn sacrifice_in_already_winning_position_is_not_brilliant() {
        // Opera Game 16.Qb8+!! is mate in 2; the position was already forced
        // mate before the sacrifice, so it is not Brilliant.
        let game = crate::chess_core::Game::from_fen(
            "4kb1r/p2n1ppp/4q3/4p1B1/4P3/1Q6/PPP2PPP/2KR4 w k - 0 16",
        )
        .unwrap();
        let position = game.position();
        let mv = crate::chess_core::parse_uci(position, "b3b8").unwrap();
        let pv: Vec<String> = ["b3b8", "d7b8", "d1d8"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(is_true_sacrifice(position, mv, &pv, &Rules::default()));
        let mut j = judgement(Some(Score::Mate(2)), Some(Score::Mate(-1)), "b3b8", "b3b8");
        j.sacrifice = true;
        j.alternatives = vec![
            Line {
                uci: "b3b8".into(),
                score: Score::Mate(2),
                pv: pv.clone(),
            },
            Line {
                uci: "b3b7".into(),
                score: cp(316),
                pv: Vec::new(),
            },
        ];
        let class = j.classification();
        assert_ne!(class, Some(Classification::Brilliant));
    }

    #[test]
    fn book_and_single_legal_move_and_mated_mover_never_brilliant() {
        // A sacrifice that the opening book covers is Book, not Brilliant.
        let mut j = judgement(Some(cp(20)), Some(cp(-20)), "d2d4", "d2d4");
        j.sacrifice = true;
        j.in_book = true;
        assert_eq!(j.classification(), Some(Classification::Book));

        // Only one legal move: the move cannot be a chosen sacrifice.
        let mut j = judgement(Some(cp(20)), Some(cp(-20)), "d2d4", "d2d4");
        j.sacrifice = true;
        j.legal_moves = 1;
        assert_ne!(j.classification(), Some(Classification::Brilliant));

        // Forced mate against the mover is never Brilliant.
        let mut j = judgement(Some(cp(20)), Some(Score::Mate(2)), "d2d4", "d2d4");
        j.sacrifice = true;
        assert_ne!(j.classification(), Some(Classification::Brilliant));
    }

    #[test]
    fn sacrifice_detection_uses_see_and_trace_still_extends() {
        // 1.Ne5?? drops the knight to the d6 pawn. SEE correctly calls the
        // knight a sacrifice (3 pawns) even on a one-ply PV, while the trace
        // helper still extends through the capture.
        let game = crate::chess_core::Game::from_fen("4k3/8/3p4/8/8/5N2/8/4K3 w - - 0 1").unwrap();
        let mv = crate::chess_core::parse_uci(game.position(), "f3e5").unwrap();
        let rules = Rules::default();
        assert!(is_true_sacrifice(
            game.position(),
            mv,
            &["f3e5".into()],
            &rules
        ));
        let (trace, _) = sacrifice_trace(game.position(), mv, &["f3e5".into()], &rules);
        assert!(trace.len() >= 2, "PV was not extended through the capture");
    }

    #[test]
    fn short_pv_queen_sacrifice_is_detected_and_trace_is_capped() {
        // White queen takes e5 and is captured; a truncated two-ply PV still
        // shows a real SEE sacrifice, and the trace never exceeds the cap.
        let rules = Rules::load_default();
        let board = play_san_line(&["e4", "e5", "Qh5", "Nc6"]);
        let mv = crate::chess_core::parse_uci(&board, "h5e5").expect("Qxe5+");
        let short_pv: Vec<String> = ["h5e5", "c6e5"].iter().map(|s| s.to_string()).collect();
        assert!(is_true_sacrifice(&board, mv, &short_pv, &rules));
        let long_pv: Vec<String> = ["h5e5", "c6e5", "d2d4", "e5c6", "b1c3", "d7d6"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (trace, _) = sacrifice_trace(&board, mv, &long_pv, &rules);
        assert!(trace.len() <= rules.sacrifice_max_plies);
        assert!(is_true_sacrifice(&board, mv, &long_pv, &rules));
    }

    #[test]
    fn see_rejects_byrne_be6_exchange_and_accepts_opera_qb8_sacrifice() {
        let rules = Rules::load_default();
        assert_eq!(BRILLIANT_MIN_SACRIFICE, 3);
        assert_eq!(rules.sacrifice_min_consecutive_plies, 3);
        assert_eq!(rules.sacrifice_max_plies, 16);

        // Byrne-Fischer 17...Be6: the bishop is defended by f7, so Bxe6 fxe6
        // is an even exchange under SEE, not a sacrifice. The material trace
        // still records the tactical sequence.
        let byrne = play_san_line(&[
            "Nf3", "Nf6", "c4", "g6", "Nc3", "Bg7", "d4", "O-O", "Bf4", "d5", "Qb3", "dxc4",
            "Qxc4", "c6", "e4", "Nbd7", "Rd1", "Nb6", "Qc5", "Bg4", "Bg5", "Na4", "Qa3", "Nxc3",
            "bxc3", "Nxe4", "Bxe7", "Qb6", "Bc4", "Nxc3", "Bc5", "Rfe8+", "Kf1",
        ]);
        let mv = crate::chess_core::parse_uci(&byrne, "g4e6").expect("Be6");
        let pv: Vec<String> = [
            "g4e6", "c5b6", "e6c4", "f1g1", "c3e2", "g1f1", "e2d4", "f1g1",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let (trace, mate) = sacrifice_trace(&byrne, mv, &pv, &rules);
        assert!(trace.len() <= rules.sacrifice_max_plies);
        let peak = trace.iter().map(|p| p.deficit).max().unwrap_or(0);
        assert!(peak >= 9, "Be6 deficit trace: {trace:?}");
        assert!(!mate);
        assert!(!is_true_sacrifice(&byrne, mv, &pv, &rules));

        // Opera Game 16.Qb8+!! is a genuine queen sacrifice.
        let opera = play_san_line(&[
            "e4", "e5", "Nf3", "d6", "d4", "Bg4", "dxe5", "Bxf3", "Qxf3", "dxe5", "Bc4", "Nf6",
            "Qb3", "Qe7", "Nc3", "c6", "Bg5", "b5", "Nxb5", "cxb5", "Bxb5+", "Nbd7", "O-O-O",
            "Rd8", "Rxd7", "Rxd7", "Rd1", "Qe6", "Bxd7+", "Nxd7",
        ]);
        let mv = crate::chess_core::parse_uci(&opera, "b3b8").expect("Qb8+");
        let pv: Vec<String> = ["b3b8", "d7b8", "d1d8"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (trace, mate) = sacrifice_trace(&opera, mv, &pv, &rules);
        let peak = trace.iter().map(|p| p.deficit).max().unwrap_or(0);
        assert!(peak >= 9, "Qb8+ deficit trace: {trace:?}");
        assert!(mate, "Qb8+ line must end in mate for the mover");
        assert!(is_true_sacrifice(&opera, mv, &pv, &rules));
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

    /// Re-run the current classification rules over every stored review in a
    /// copy of the audit database and print each move whose old or new class
    /// is Brilliant. Skips itself unless `CT_NEW_DB` points at that database:
    /// `CT_NEW_DB=/path/to/chess-trainer.sqlite cargo test --bin
    /// chess-trainer review::tests::new_classifier_over_stored_reviews --
    /// --nocapture`.
    #[test]
    fn new_classifier_over_stored_reviews() {
        let Ok(path) = std::env::var("CT_NEW_DB") else {
            eprintln!("CT_NEW_DB not set; skipping the stored-review reclassification");
            return;
        };
        let conn = rusqlite::Connection::open(&path).expect("db");
        let mut reviews: Vec<(i64, i64)> = Vec::new();
        {
            let mut stmt = conn
                .prepare("SELECT id, game_id FROM reviews ORDER BY game_id, id")
                .unwrap();
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
            for row in rows {
                reviews.push(row.unwrap());
            }
        }
        let thresholds = Thresholds::default();
        let rules = Rules::load_default();
        for (review_id, game_id) in reviews {
            let pgn: String = conn
                .query_row("SELECT pgn FROM games WHERE id = ?1", [game_id], |r| {
                    r.get(0)
                })
                .unwrap();
            let parsed = crate::chess_core::parse_pgn(&pgn).unwrap();
            let first = parsed.first().expect("game");
            let (game, skipped) = crate::chess_core::game_from_parsed(first).unwrap();
            assert!(skipped.is_empty(), "skipped moves: {skipped:?}");
            type StoredRow = (
                usize,
                String,
                Option<String>,
                Option<i32>,
                Option<i32>,
                Option<String>,
                Option<String>,
            );
            let mut stored: Vec<StoredRow> = Vec::new();
            {
                let mut stmt = conn
                    .prepare("SELECT ply, san, classification, cp_before, cp_after, best_move, comment FROM review_moves WHERE review_id = ?1 ORDER BY ply")
                    .unwrap();
                let rows = stmt
                    .query_map([review_id], |r| {
                        Ok((
                            r.get::<_, i64>(0)? as usize,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                        ))
                    })
                    .unwrap();
                for row in rows {
                    stored.push(row.unwrap());
                }
            }
            let mut walk = crate::chess_core::Game::new();
            let mut ucis: Vec<String> = Vec::new();
            let mut prev_to: Option<shakmaty::Square> = None;
            let mut prev_captured = false;
            let mut prev_loss: Option<f64> = None;
            for (ply, san, stored_class, cp_before, cp_after, best_move, comment) in stored {
                let entry = game.entries()[ply].clone();
                ucis.push(entry.uci.clone());
                let position = walk.position().clone();
                let played_mv = crate::chess_core::parse_uci(&position, &entry.uci).unwrap();
                let legal_moves = position.legal_moves().len();
                let is_cap = is_capture(played_mv);
                let to_sq = crate::chess_core::move_to(played_mv);
                let is_recapture = is_cap && to_sq.is_some() && to_sq == prev_to && prev_captured;
                let played_pv = vec![entry.uci.clone()];
                let sacrifice =
                    !is_recapture && is_true_sacrifice(&position, played_mv, &played_pv, &rules);
                let in_book = crate::learn::options::is_theory(&ucis);
                let alternatives = match &best_move {
                    Some(best) => vec![Line {
                        uci: best.clone(),
                        score: Score::Cp(cp_before.unwrap_or(0)),
                        pv: vec![best.clone()],
                    }],
                    None => Vec::new(),
                };
                let j = Judgement {
                    played_uci: entry.uci.clone(),
                    best_uci: best_move.clone(),
                    alternatives,
                    before: cp_before.map(Score::Cp),
                    after: cp_after.map(Score::Cp),
                    in_book,
                    sacrifice,
                    legal_moves,
                    is_recapture,
                    capture_excluded: captures_equal_or_lesser(played_mv),
                    prev_loss,
                    time_pressure: false,
                    ply,
                };
                let class = j.classification_with_rules(&thresholds, &rules);
                let key = class.map(|c| c.key().to_string()).unwrap_or_default();
                let loss = j.loss().unwrap_or(0.0);
                if key == "brilliant" || stored_class.as_deref() == Some("brilliant") {
                    let note = commentary::note(&position, played_mv, &j, class.unwrap());
                    let reason = note
                        .as_ref()
                        .map(|n| n.paragraphs().join("\n\n"))
                        .unwrap_or_else(|| comment.clone().unwrap_or_default());
                    println!(
                        "NEWBRILLIANT\tgame={game_id}\tply={ply}\tSAN={san}\told_class={}\tnew_class={key}\tsacrifice={sacrifice}\tcp_before={:?}\tcp_after={:?}\twin_before={:.3}\twin_after={:.3}\tloss={loss:.4}\treason={}",
                        stored_class.as_deref().unwrap_or("-"),
                        cp_before,
                        cp_after,
                        j.before_win(),
                        j.after_win(),
                        reason.replace(['\t', '\n'], " "),
                    );
                }
                prev_loss = Some(loss);
                prev_to = to_sq;
                prev_captured = is_cap;
                walk.play(entry.mv).unwrap();
            }
        }
    }
}
