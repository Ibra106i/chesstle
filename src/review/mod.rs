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
            brilliant_max_loss: 0.02,
            brilliant_win_before_max: 0.75,
            brilliant_win_after_min: 0.45,
            sacrifice_min_pawns: 3,
            sacrifice_min_consecutive_plies: 3,
            sacrifice_max_plies: 16,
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
                "brilliant_max_loss" => rules.brilliant_max_loss = number(value)?,
                "brilliant_win_before_max" => rules.brilliant_win_before_max = number(value)?,
                "brilliant_win_after_min" => rules.brilliant_win_after_min = number(value)?,
                "sacrifice_min_pawns" => rules.sacrifice_min_pawns = number(value)?.round() as i32,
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

/// A true sacrifice: along the played move's PV (up to
/// `rules.sacrifice_max_plies`, extended until quiet), the mover's material
/// deficit peaks at `rules.sacrifice_min_pawns` or more AND stays at least that
/// large for `rules.sacrifice_min_consecutive_plies` consecutive plies, OR a
/// deficit of that size appears at any traced ply and the line ends in forced
/// mate for the mover.
///
/// A trade that returns material within two plies never reaches the
/// consecutive-ply duration; a plain recapture is excluded by the review
/// pipeline's `is_recapture` gate and by the Brilliant rule.
pub fn is_true_sacrifice(before: &Chess, mv: Move, played_pv: &[String], rules: &Rules) -> bool {
    let (trace, mate_for_mover) = sacrifice_trace(before, mv, played_pv, rules);
    let min = rules.sacrifice_min_pawns.max(1);
    let any_deficit = trace.iter().any(|point| point.deficit >= min);
    if any_deficit && mate_for_mover {
        return true;
    }
    let required = rules.sacrifice_min_consecutive_plies.max(1);
    let mut run = 0usize;
    for point in &trace {
        if point.deficit >= min {
            run += 1;
            if run >= required {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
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

    #[test]
    fn sacrifice_detection_extends_past_checks_and_captures_until_quiet() {
        // A move that drops material immediately with a truncated PV is
        // extended through the available capture; a single deficit ply is not
        // the required run of three.
        let game = crate::chess_core::Game::from_fen("4k3/8/3p4/8/8/5N2/8/4K3 w - - 0 1").unwrap();
        let mv = crate::chess_core::parse_uci(game.position(), "f3e5").unwrap();
        let rules = Rules::default();
        assert!(!is_true_sacrifice(
            game.position(),
            mv,
            &["f3e5".into()],
            &rules
        ));
        let (trace, _) = sacrifice_trace(game.position(), mv, &["f3e5".into()], &rules);
        assert!(trace.len() >= 2, "PV was not extended through the capture");
        let mut run = 0usize;
        let mut longest = 0usize;
        for point in &trace {
            if point.deficit >= 3 {
                run += 1;
                longest = longest.max(run);
            } else {
                run = 0;
            }
        }
        assert!(longest < rules.sacrifice_min_consecutive_plies);
    }

    #[test]
    fn sacrifice_trace_catches_byrne_be6_and_opera_qb8() {
        let rules = Rules::load_default();
        assert_eq!(rules.sacrifice_min_pawns, 3);
        assert_eq!(rules.sacrifice_min_consecutive_plies, 3);
        assert_eq!(rules.sacrifice_max_plies, 16);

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
        assert!(trace.iter().filter(|p| p.deficit >= 3).count() >= 3);
        assert!(!mate);
        assert!(is_true_sacrifice(&byrne, mv, &pv, &rules));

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
    fn sacrifice_rule_rejects_short_temporary_deficit_and_caps_trace_length() {
        let rules = Rules::load_default();
        // White queen takes e5 and is captured; the truncated two-ply PV
        // shows a big deficit for only one ply, so it is not a sacrifice.
        let board = play_san_line(&["e4", "e5", "Qh5", "Nc6"]);
        let mv = crate::chess_core::parse_uci(&board, "h5e5").expect("Qxe5+");
        let short_pv: Vec<String> = ["h5e5", "c6e5"].iter().map(|s| s.to_string()).collect();
        assert!(!is_true_sacrifice(&board, mv, &short_pv, &rules));
        let long_pv: Vec<String> = ["h5e5", "c6e5", "d2d4", "e5c6", "b1c3", "d7d6"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (trace, _) = sacrifice_trace(&board, mv, &long_pv, &rules);
        assert!(trace.len() <= rules.sacrifice_max_plies);
        assert!(is_true_sacrifice(&board, mv, &long_pv, &rules));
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
                let sacrifice = !is_recapture
                    && !captures_equal_or_lesser(played_mv)
                    && is_true_sacrifice(&position, played_mv, &played_pv, &rules);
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
