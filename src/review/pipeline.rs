//! The full game review: analyse every position once, grade every move, and
//! store a pass that can be reopened without recalculating anything.
//!
//! The live coach grades moves as they are played, inside a one-second frame
//! budget. A review has no such constraint: it walks the whole game, one search
//! per position, and only then classifies. Because the position after move *n*
//! is the position before move *n + 1*, one evaluation serves both sides of a
//! move, which is why the run needs `plies + 1` searches and not `plies * 2`.
//!
//! Every number behind a classification is kept: both engine scores, the loss
//! of expected score, the accuracy it produced, the engine's preferred move,
//! the thresholds and the accuracy constants. Reopening a stored pass reads
//! those rows; it never asks the engine again.

use crate::data::{Db, ReviewInput, ReviewMoveInput};
use crate::engine::{AnalyzeRequest, EngineInfo, Score, SearchInfo};
use shakmaty::Position;

use super::accuracy::{AccuracyConfig, GameAccuracy};
use super::commentary::{self, Note};
use super::{
    Classification, ClassificationInput, Line, PositionEval, Rules, Thresholds, classify_move,
    is_capture, played_pv_from_eval,
};

/// The score of a position the rules have already settled, or `None` when
/// there is still a game to play. Needed because the engine returns no
/// principal variation for a mate or stalemate, which a review cannot grade.
fn decided_score(fen: &str) -> Option<Score> {
    let game = crate::chess_core::Game::from_fen(fen).ok()?;
    if game.is_checkmate() {
        // The side to move is mated, so its expectation is zero.
        Some(Score::Mate(0))
    } else if game.is_stalemate() {
        Some(Score::Cp(0))
    } else {
        None
    }
}

/// MultiPV width for a review. Three lines is enough to tell "best" from "the
/// only good move" while keeping each search short.
pub const DEFAULT_MULTIPV: u32 = 3;

/// Search budget per position, matching the live coach so both passes judge a
/// move from comparable analysis.
pub const DEFAULT_MOVETIME_MS: u64 = 700;

/// How long the engine may think about one position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SearchBudget {
    Movetime(u64),
    Depth(u32),
}

impl SearchBudget {
    pub fn label(self) -> String {
        match self {
            SearchBudget::Movetime(ms) => format!("{ms} ms per position"),
            SearchBudget::Depth(d) => format!("depth {d} per position"),
        }
    }

    /// The identity fragment that distinguishes passes with different budgets.
    pub fn key(self) -> String {
        match self {
            SearchBudget::Movetime(ms) => format!("movetime={ms}"),
            SearchBudget::Depth(d) => format!("depth={d}"),
        }
    }

    pub fn apply(self, request: &mut AnalyzeRequest) {
        match self {
            SearchBudget::Movetime(ms) => request.movetime_ms = Some(ms.max(50)),
            SearchBudget::Depth(d) => request.depth = Some(d.max(1)),
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let (name, value) = text.split_once('=')?;
        let number: u64 = value.parse().ok()?;
        match name {
            "movetime" => Some(SearchBudget::Movetime(number)),
            "depth" => Some(SearchBudget::Depth(number as u32)),
            _ => None,
        }
    }
}

/// Everything a pass needs to be reproducible.
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewConfig {
    pub thresholds: Thresholds,
    pub accuracy: AccuracyConfig,
    pub multipv: u32,
    pub budget: SearchBudget,
}

impl Default for ReviewConfig {
    fn default() -> Self {
        Self {
            thresholds: Thresholds::default(),
            accuracy: AccuracyConfig::default(),
            multipv: DEFAULT_MULTIPV,
            budget: SearchBudget::Movetime(DEFAULT_MOVETIME_MS),
        }
    }
}

impl ReviewConfig {
    pub const THRESHOLDS_KEY: &'static str = "review.thresholds";
    pub const ACCURACY_KEY: &'static str = "review.accuracy";
    pub const MULTIPV_KEY: &'static str = "review.multipv";
    pub const BUDGET_KEY: &'static str = "review.budget";

    /// Load the profile's analysis settings, falling back to the defaults for
    /// anything unset or unreadable.
    pub fn load(db: &Db, profile: i64) -> Self {
        let mut config = Self::default();
        if let Ok(Some(text)) = db.get_setting(profile, Self::THRESHOLDS_KEY) {
            config.thresholds = Thresholds::from_json(&text);
        }
        if let Ok(Some(text)) = db.get_setting(profile, Self::ACCURACY_KEY) {
            config.accuracy = AccuracyConfig::from_json(&text);
        }
        if let Ok(Some(text)) = db.get_setting(profile, Self::MULTIPV_KEY) {
            config.multipv = text.parse::<u32>().unwrap_or(DEFAULT_MULTIPV).clamp(1, 5);
        }
        if let Ok(Some(text)) = db.get_setting(profile, Self::BUDGET_KEY) {
            config.budget = SearchBudget::parse(&text).unwrap_or(config.budget);
        }
        config
    }

    pub fn save(&self, db: &Db, profile: i64) {
        let _ = db.set_setting(profile, Self::THRESHOLDS_KEY, &self.thresholds.to_json());
        let _ = db.set_setting(profile, Self::ACCURACY_KEY, &self.accuracy.to_json());
        let _ = db.set_setting(profile, Self::MULTIPV_KEY, &self.multipv.to_string());
        let _ = db.set_setting(profile, Self::BUDGET_KEY, &self.budget.key());
    }

    /// The stored identity of a pass: engine plus search settings.
    ///
    /// Re-reviewing the same game with the same engine and budget replaces its
    /// row; changing either produces a distinct pass, as it should.
    pub fn identity(&self, info: &EngineInfo) -> String {
        format!(
            "review|{}|multipv={}|{}",
            info.name,
            self.multipv,
            self.budget.key()
        )
    }
}

/// The move as it was played, before any grading.
#[derive(Clone, Debug)]
pub struct ReviewMove {
    pub ply: usize,
    pub uci: String,
    pub san: String,
    /// FEN of the position the move was played from.
    pub fen_before: String,
    pub in_book: bool,
}

/// One move after the pass: the category, the evidence and the explanation.
#[derive(Clone, Debug)]
pub struct GradedMove {
    pub ply: usize,
    pub uci: String,
    pub san: String,
    pub class: Classification,
    /// Centipawns before the move, from the mover's point of view.
    pub cp_before: i32,
    /// Centipawns after the move, from the new side to move's point of view.
    pub cp_after: i32,
    /// Share of the expected score the move cost, 0.0–1.0.
    pub win_loss: f64,
    /// The accuracy formula's output, 0–100.
    pub accuracy: f64,
    /// The engine's preferred move, in UCI.
    pub best_uci: Option<String>,
    /// The same move in SAN, for display.
    pub best_san: Option<String>,
    /// Principal variation the engine gave the played move (MultiPV line or
    /// the separate `searchmoves` search): used by classification diagnostics.
    #[allow(dead_code)] // classification diagnostic carried on every graded move.
    pub played_pv: Vec<String>,
    /// Whether the played move was judged a true sacrifice.
    #[allow(dead_code)] // classification diagnostic carried on every graded move.
    pub sacrifice: bool,
    /// MultiPV lines the engine reported for this position, best first.
    pub alternatives: Vec<crate::review::Line>,
    // Written on every graded move; Move detail shows `comment`, which is this
    // note's paragraphs joined, so only the tests read the structured form.
    #[allow(dead_code)] // structured note kept alongside the joined comment.
    pub note: Option<Note>,
    pub comment: String,
}

// The read-side helpers below are this module's tested view of a pass. The
// review screen re-derives the same numbers from stored rows so it can render a
// pass without the engine; the tests keep these agreed with it.
#[allow(dead_code)] // read-side helpers for review tooling; screens derive them from stored rows.
impl GradedMove {
    /// "12." or "12..." for the side that played it.
    pub fn move_label(&self) -> String {
        let number = self.ply / 2 + 1;
        if self.ply.is_multiple_of(2) {
            format!("{number}.")
        } else {
            format!("{number}...")
        }
    }

    pub fn is_white(&self) -> bool {
        self.ply.is_multiple_of(2)
    }

    /// White-relative centipawns before the move, for the evaluation graph.
    pub fn white_cp_before(&self) -> i32 {
        if self.is_white() {
            self.cp_before
        } else {
            -self.cp_before
        }
    }

    /// White-relative centipawns after the move.
    ///
    /// `cp_after` is the opponent's view, and the opponent is the other colour,
    /// so flipping back gives White's view of the resulting position.
    pub fn white_cp_after(&self) -> i32 {
        if self.is_white() {
            -self.cp_after
        } else {
            self.cp_after
        }
    }
}

/// A finished pass over one game.
#[derive(Clone, Debug)]
pub struct ReviewOutcome {
    pub game_id: i64,
    pub title: String,
    pub result: String,
    pub start_fen: String,
    pub engine_name: String,
    pub engine_version: String,
    pub nnue: Option<String>,
    pub settings_hash: String,
    pub depth: Option<u32>,
    pub thresholds: Thresholds,
    pub accuracy_config: AccuracyConfig,
    pub accuracy: GameAccuracy,
    /// Position before the game, then after each move.
    pub fens: Vec<String>,
    /// The engine's view of every position the run searched.
    pub evals: Vec<Option<PositionEval>>,
    pub moves: Vec<GradedMove>,
    pub eco: Option<&'static str>,
    pub opening: Option<&'static str>,
}

// The stored rows are what the screen reads back, so these stayed as the
// pipeline's own tested summary of a pass.
#[allow(dead_code)] // summary helpers for review tooling; screens derive them from stored rows.
impl ReviewOutcome {
    /// Counts per classification for one colour.
    pub fn counts(&self, white: bool) -> [usize; 10] {
        let mut counts = [0usize; 10];
        for mv in self.moves.iter().filter(|m| m.is_white() == white) {
            if let Some(index) = Classification::ALL.iter().position(|c| *c == mv.class) {
                counts[index] += 1;
            }
        }
        counts
    }

    pub fn count_of(&self, white: bool, class: Classification) -> usize {
        Classification::ALL
            .iter()
            .position(|c| *c == class)
            .map(|i| self.counts(white)[i])
            .unwrap_or(0)
    }

    pub fn accuracy_for(&self, white: bool) -> Option<f64> {
        if white {
            self.accuracy.white
        } else {
            self.accuracy.black
        }
    }

    /// The plies worth pointing at in the report: the worst classified moves,
    /// biggest expected-score loss first, capped so the list stays a review and
    /// not a second move list.
    pub fn key_moments(&self) -> Vec<usize> {
        let mut problems: Vec<&GradedMove> =
            self.moves.iter().filter(|m| m.class.is_problem()).collect();
        if problems.is_empty() {
            problems = self.moves.iter().collect();
        }
        problems.sort_by(|a, b| {
            b.win_loss
                .partial_cmp(&a.win_loss)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.ply.cmp(&b.ply))
        });
        let mut plies: Vec<usize> = problems.into_iter().take(3).map(|m| m.ply).collect();
        plies.sort_unstable();
        plies
    }

    /// The stored move row for one ply, if the pass graded it.
    pub fn move_at(&self, ply: usize) -> Option<&GradedMove> {
        self.moves.iter().find(|m| m.ply == ply)
    }

    /// Persist the pass: one review row plus one row per graded move, and the
    /// opening the table identified.
    pub fn persist(&self, db: &mut Db, profile: i64) -> anyhow::Result<i64> {
        let thresholds = self.thresholds.to_json();
        let accuracy_config = self.accuracy_config.to_json();
        let theme_keys: Vec<Option<String>> = self
            .moves
            .iter()
            .map(|m| {
                let keys: Vec<&str> = m
                    .note
                    .as_ref()
                    .map(|n| n.observations.iter().map(|o| o.theme.key()).collect())
                    .unwrap_or_default();
                if keys.is_empty() {
                    None
                } else {
                    Some(keys.join(","))
                }
            })
            .collect();
        // Store the top three engine lines with their expected score from the
        // mover's point of view, so mistake puzzles can accept any move within
        // three win percent of the best one without the engine.
        let alternative_json: Vec<Option<String>> = self
            .moves
            .iter()
            .map(|m| {
                let list: Vec<crate::data::ReviewAlternative> = m
                    .alternatives
                    .iter()
                    .take(3)
                    .map(|line| crate::data::ReviewAlternative {
                        uci: line.uci.clone(),
                        win: super::expectation(line.score.centipawns()),
                    })
                    .collect();
                crate::data::encode_alternatives(&list)
            })
            .collect();
        let moves: Vec<ReviewMoveInput<'_>> = self
            .moves
            .iter()
            .zip(theme_keys.iter())
            .zip(alternative_json.iter())
            .map(|((m, themes), alternatives)| ReviewMoveInput {
                ply: m.ply,
                san: &m.san,
                classification: m.class.key(),
                cp_before: Some(m.cp_before),
                cp_after: Some(m.cp_after),
                win_loss: Some(m.win_loss),
                accuracy: Some(m.accuracy),
                best_move: m.best_uci.as_deref(),
                comment: Some(m.comment.as_str()),
                themes: themes.as_deref(),
                alternatives: alternatives.as_deref(),
            })
            .collect();
        let input = ReviewInput {
            engine_name: &self.engine_name,
            engine_version: &self.engine_version,
            nnue: self.nnue.as_deref(),
            settings_hash: &self.settings_hash,
            accuracy_white: self.accuracy.white,
            accuracy_black: self.accuracy.black,
            depth: self.depth,
            thresholds: Some(thresholds.as_str()),
            accuracy_config: Some(accuracy_config.as_str()),
            moves,
        };
        let id = db.save_review(profile, self.game_id, &input)?;
        db.set_game_opening(profile, self.game_id, self.eco, self.opening)?;
        Ok(id)
    }
}

/// Where a run is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RequestKind {
    Main,
    Played,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    /// Built, not started.
    Ready,
    /// A search is outstanding.
    Searching,
    /// Every position has been searched and the pass is graded.
    Done,
    Failed,
    Cancelled,
}

/// One review in flight.
#[derive(Clone, Debug)]
pub struct ReviewRun {
    pub game_id: i64,
    pub title: String,
    pub result: String,
    pub start_fen: String,
    /// Position before the game, then after every move.
    pub fens: Vec<String>,
    pub moves: Vec<ReviewMove>,
    pub evals: Vec<Option<PositionEval>>,
    pub config: ReviewConfig,
    pub engine: Option<EngineInfo>,
    /// Index of the next position to search; `fens.len()` when complete.
    pub next: usize,
    pub state: RunState,
    pub error: Option<String>,
    pub outcome: Option<ReviewOutcome>,
    request: Option<(u64, usize, RequestKind)>,
    pending: Vec<Option<Line>>,
    pending_depth: u32,
    pending_nodes: u64,
    /// PVs of played moves that were absent from the MultiPV result, found
    /// with a separate same-budget `searchmoves` search.
    played_extra: Vec<Option<Vec<String>>>,
    /// Position awaiting that separate search.
    waiting_played: Option<usize>,
    eco: Option<&'static str>,
    opening: Option<&'static str>,
}

impl ReviewRun {
    /// Build a run from a stored PGN.
    ///
    /// A game that cannot be replayed in full is rejected with the first move
    /// that failed, rather than reviewed as a truncated game.
    pub fn from_pgn(game_id: i64, pgn: &str, config: ReviewConfig) -> Result<Self, String> {
        crate::ui_thread_guard!("ReviewRun::from_pgn");
        let parsed = crate::chess_core::parse_pgn(pgn).map_err(|e| e.to_string())?;
        let first = parsed.first().ok_or("the PGN contains no game")?;
        let start = match &first.start_fen {
            Some(fen) => crate::chess_core::Game::from_fen(fen).map_err(|e| e.to_string())?,
            None => crate::chess_core::Game::new(),
        };
        let (game, skipped) =
            crate::chess_core::game_from_parsed(first).map_err(|e| e.to_string())?;
        if let Some(bad) = skipped.first() {
            return Err(format!("the game could not be replayed at {bad}"));
        }

        let mut walk = start;
        let mut fens = vec![walk.fen()];
        let mut moves = Vec::new();
        let mut ucis: Vec<String> = Vec::new();
        for i in 0..game.entries().len() {
            let entry = game.entries()[i].clone();
            let fen_before = walk.fen();
            ucis.push(entry.uci.clone());
            moves.push(ReviewMove {
                ply: i,
                uci: entry.uci.clone(),
                san: entry.san.clone(),
                fen_before,
                in_book: crate::learn::options::is_theory(&ucis),
            });
            walk.play(entry.mv).map_err(|e| e.to_string())?;
            fens.push(walk.fen());
        }

        let title = format!(
            "{} vs {}",
            first
                .tags
                .get("White")
                .cloned()
                .unwrap_or_else(|| "?".into()),
            first
                .tags
                .get("Black")
                .cloned()
                .unwrap_or_else(|| "?".into())
        );
        let result = first
            .result
            .clone()
            .unwrap_or_else(|| game.result_token().to_string());
        let opening = crate::learn::options::identify(&ucis);

        let played_extra = vec![None; moves.len()];
        Ok(Self {
            game_id,
            title,
            result,
            start_fen: fens.first().cloned().unwrap_or_default(),
            fens,
            moves,
            evals: vec![None],
            config,
            engine: None,
            next: 0,
            state: RunState::Ready,
            error: None,
            outcome: None,
            request: None,
            pending: Vec::new(),
            pending_depth: 0,
            pending_nodes: 0,
            played_extra,
            waiting_played: None,
            eco: opening.map(|o| o.eco),
            opening: opening.map(|o| o.name),
        })
    }

    /// Record the engine that is about to be used.
    pub fn attach_engine(&mut self, info: EngineInfo) {
        self.engine = Some(info);
    }

    pub fn positions(&self) -> usize {
        self.fens.len()
    }

    /// 0.0–1.0 across the positions searched.
    pub fn progress(&self) -> f32 {
        if self.fens.is_empty() {
            return 1.0;
        }
        (self.next as f32 / self.fens.len() as f32).clamp(0.0, 1.0)
    }

    pub fn is_waiting(&self) -> bool {
        self.request.is_some()
    }

    pub fn request_id(&self) -> Option<u64> {
        self.request.map(|(id, _, _)| id)
    }

    /// Grade the positions the rules have already settled, without a search.
    ///
    /// A game that ends in mate or stalemate leaves a final position with no
    /// legal move. Stockfish answers that with `info depth 0 score mate 0` and
    /// `bestmove (none)` (no principal variation at all), so asking it would
    /// leave the pass waiting on a line that never comes. The position is
    /// decided by the rules instead: a mated side to move has no expectation
    /// left, and a stalemate is a draw.
    ///
    /// Returns true when it advanced, so the caller re-checks for work.
    pub fn settle_decided(&mut self) -> bool {
        let mut advanced = false;
        while self.request.is_none() && self.waiting_played.is_none() && self.next < self.fens.len()
        {
            let Some(score) = decided_score(&self.fens[self.next]) else {
                break;
            };
            let ply = self.next;
            while self.evals.len() <= ply {
                self.evals.push(None);
            }
            self.evals[ply] = Some(PositionEval {
                ply,
                // No move to recommend: the game is over on the board.
                lines: vec![Line {
                    uci: String::new(),
                    score,
                    pv: Vec::new(),
                }],
                depth: 0,
            });
            self.next += 1;
            advanced = true;
        }
        if advanced && self.next >= self.fens.len() && self.request.is_none() {
            self.grade_all();
            self.state = RunState::Done;
        }
        advanced
    }

    /// The next search, or `None` when one is outstanding or the run is done.
    pub fn next_request(&self) -> Option<AnalyzeRequest> {
        if self.request.is_some() {
            return None;
        }
        if let Some(ply) = self.waiting_played {
            let mut request = AnalyzeRequest::new(0, self.fens[ply].clone());
            request.multipv = Some(1);
            self.config.budget.apply(&mut request);
            request.searchmoves = vec![self.moves[ply].uci.clone()];
            return Some(request);
        }
        if self.next >= self.fens.len() {
            return None;
        }
        let mut request = AnalyzeRequest::new(0, self.fens[self.next].clone());
        request.multipv = Some(self.config.multipv);
        self.config.budget.apply(&mut request);
        Some(request)
    }

    /// The manager allocated an id for the request just returned.
    pub fn began(&mut self, id: u64) {
        if let Some(ply) = self.waiting_played {
            self.request = Some((id, ply, RequestKind::Played));
            self.pending = vec![None; 1];
        } else {
            let ply = self.next;
            self.request = Some((id, ply, RequestKind::Main));
            self.pending = vec![None; self.config.multipv.max(1) as usize];
        }
        self.pending_depth = 0;
        self.pending_nodes = 0;
        self.state = RunState::Searching;
        self.error = None;
    }

    pub fn feed(&mut self, id: u64, info: &SearchInfo) -> bool {
        if !matches!(self.request, Some((rid, _, _)) if rid == id) {
            return false;
        }
        // Bound scores at a time cutoff can carry a truncated PV that would
        // make a normal developing move look like a sacrifice. Keep the last
        // complete line instead; the request still counts as active.
        if info.is_bound {
            return true;
        }
        if let Some(score) = info.score {
            let slot = info.multipv.saturating_sub(1) as usize;
            if slot < self.pending.len() && !info.pv.is_empty() {
                self.pending[slot] = Some(Line {
                    uci: info.pv[0].clone(),
                    score,
                    pv: info.pv.clone(),
                });
            }
            self.pending_depth = self.pending_depth.max(info.depth);
            self.pending_nodes = self.pending_nodes.max(info.nodes);
        }
        true
    }

    /// The search finished. Stores the evaluation and either advances or, on
    /// the last position, grades the whole game.
    pub fn finished(&mut self, id: u64) -> bool {
        let Some((rid, ply, kind)) = self.request else {
            return false;
        };
        if rid != id {
            return false;
        }
        self.request = None;
        let lines: Vec<Line> = self.pending.drain(..).flatten().collect();
        if lines.is_empty() {
            self.fail("the engine returned no evaluation for this position");
            return false;
        }
        if kind == RequestKind::Played {
            let Some(target) = self.waiting_played.take() else {
                return false;
            };
            while self.played_extra.len() <= target {
                self.played_extra.push(None);
            }
            let pv = lines
                .first()
                .map(|l| {
                    if l.pv.is_empty() {
                        vec![l.uci.clone()]
                    } else {
                        l.pv.clone()
                    }
                })
                .unwrap_or_else(|| vec![self.moves[target].uci.clone()]);
            self.played_extra[target] = Some(pv);
            self.state = if self.next >= self.fens.len() {
                self.grade_all();
                RunState::Done
            } else {
                RunState::Ready
            };
            return true;
        }
        while self.evals.len() <= ply {
            self.evals.push(None);
        }
        let played_present = ply < self.moves.len()
            && lines
                .iter()
                .any(|l| l.uci.eq_ignore_ascii_case(&self.moves[ply].uci));
        self.evals[ply] = Some(PositionEval {
            ply,
            lines,
            depth: self.pending_depth,
        });
        self.next = ply + 1;
        if ply < self.moves.len() && !played_present {
            while self.played_extra.len() <= ply {
                self.played_extra.push(None);
            }
            self.waiting_played = Some(ply);
            self.state = RunState::Ready;
            return true;
        }
        self.state = if self.next >= self.fens.len() {
            self.grade_all();
            RunState::Done
        } else {
            RunState::Ready
        };
        true
    }

    pub fn fail(&mut self, message: impl Into<String>) {
        self.request = None;
        self.pending.clear();
        self.state = RunState::Failed;
        self.error = Some(message.into());
    }

    pub fn cancel(&mut self) {
        if self.state != RunState::Done {
            self.request = None;
            self.pending.clear();
            self.waiting_played = None;
            self.state = RunState::Cancelled;
        }
    }

    /// Abandon the outstanding search without grading it.
    ///
    /// The position stays where it was, so resuming asks the same question
    /// again. Used by the queue's Pause, where dropping the game would throw
    /// away the work already done on it.
    pub fn pause(&mut self) {
        if self.state == RunState::Searching {
            self.request = None;
            self.pending.clear();
            self.state = RunState::Ready;
        }
    }

    /// The search budget this pass will use, for the interface's summary.
    pub fn budget(&self) -> SearchBudget {
        self.config.budget
    }

    /// Grade every move from the stored evaluations.
    ///
    /// This is the only place a category is decided for a review, so the
    /// thresholds and the overlap order are applied uniformly and the numbers
    /// behind each category travel with it.
    fn grade_all(&mut self) {
        let Some(engine) = self.engine.clone() else {
            self.state = RunState::Failed;
            self.error = Some("no engine was attached to the review".into());
            return;
        };
        let (engine_name, engine_version) = engine.name_and_version();
        let nnue = engine
            .option("EvalFile")
            .and_then(|o| o.default.clone())
            .filter(|s| !s.is_empty());
        let settings_hash = self.config.identity(&engine);

        let rules = Rules::load_default();
        let mut graded = Vec::with_capacity(self.moves.len());
        let mut losses: Vec<Option<f64>> = Vec::with_capacity(self.moves.len());
        let mut prev_loss: Option<f64> = None;
        let mut prev_to: Option<shakmaty::Square> = None;
        let mut prev_captured = false;
        for mv in &self.moves {
            let before_eval = self.evals.get(mv.ply).and_then(Option::as_ref);
            let after_eval = self.evals.get(mv.ply + 1).and_then(Option::as_ref);
            let (Some(before_eval), Some(after_eval)) = (before_eval, after_eval) else {
                losses.push(None);
                continue;
            };
            let (Some(before), Some(after)) = (before_eval.score(), after_eval.score()) else {
                losses.push(None);
                continue;
            };
            let Ok(game) = crate::chess_core::Game::from_fen(&mv.fen_before) else {
                losses.push(None);
                continue;
            };
            let position = game.position();
            let Some(mv_played) = crate::chess_core::parse_uci(position, &mv.uci) else {
                losses.push(None);
                continue;
            };
            let best_uci = before_eval.best_uci().map(str::to_string);
            let best_san = best_uci.as_deref().and_then(|uci| {
                crate::chess_core::parse_uci(position, uci).map(|best| {
                    shakmaty::san::SanPlus::from_move(position.clone(), best).to_string()
                })
            });
            let played_pv = self
                .played_extra
                .get(mv.ply)
                .and_then(|p| p.clone())
                .or_else(|| played_pv_from_eval(before_eval, &mv.uci));
            let legal_moves = position.legal_moves().len();
            let is_cap = is_capture(mv_played);
            let to_sq = crate::chess_core::move_to(mv_played);
            let is_recapture = is_cap && to_sq.is_some() && to_sq == prev_to && prev_captured;
            let Some((judgement, class)) = classify_move(
                ClassificationInput {
                    position,
                    mv: mv_played,
                    played_uci: &mv.uci,
                    best_uci: best_uci.clone(),
                    alternatives: before_eval.lines.clone(),
                    before: Some(before),
                    after: Some(after),
                    in_book: mv.in_book,
                    legal_moves,
                    is_recapture,
                    prev_loss,
                    time_pressure: false,
                    ply: mv.ply,
                    played_pv: played_pv.as_deref(),
                },
                &self.config.thresholds,
                &rules,
            ) else {
                losses.push(None);
                continue;
            };
            let sacrifice = judgement.sacrifice;
            let played_pv = played_pv.unwrap_or_default();
            let loss = judgement.loss().unwrap_or(0.0);
            losses.push(Some(loss));
            prev_loss = Some(loss);
            prev_to = to_sq;
            prev_captured = is_cap;
            let note = commentary::note(position, mv_played, &judgement, class);
            let comment = note
                .as_ref()
                .map(|n| n.paragraphs().join("\n\n"))
                .unwrap_or_default();
            graded.push(GradedMove {
                ply: mv.ply,
                uci: mv.uci.clone(),
                san: mv.san.clone(),
                class,
                cp_before: before.centipawns(),
                cp_after: after.centipawns(),
                win_loss: loss,
                accuracy: self.config.accuracy.move_accuracy(loss),
                best_uci,
                best_san,
                played_pv,
                sacrifice,
                alternatives: before_eval.lines.clone(),
                note,
                comment,
            });
        }

        let accuracy = super::accuracy::game_accuracy(&losses, &self.config.accuracy);
        let depth = self
            .evals
            .iter()
            .flatten()
            .map(|e| e.depth)
            .filter(|d| *d > 0)
            .min();
        self.outcome = Some(ReviewOutcome {
            game_id: self.game_id,
            title: self.title.clone(),
            result: self.result.clone(),
            start_fen: self.start_fen.clone(),
            engine_name,
            engine_version,
            nnue,
            settings_hash,
            depth,
            thresholds: self.config.thresholds,
            accuracy_config: self.config.accuracy,
            accuracy,
            fens: self.fens.clone(),
            evals: self.evals.clone(),
            moves: graded,
            eco: self.eco,
            opening: self.opening,
        });
    }
}

/// A queue of games reviewed one after another, with the progress the pill
/// shows.
#[derive(Clone, Debug, Default)]
pub struct BatchReview {
    pub queue: Vec<i64>,
    pub index: usize,
    pub completed: usize,
    pub errors: Vec<String>,
    pub cancelled: bool,
}

impl BatchReview {
    pub fn new(queue: Vec<i64>) -> Self {
        Self {
            queue,
            ..Self::default()
        }
    }

    pub fn total(&self) -> usize {
        self.queue.len()
    }

    pub fn current_game(&self) -> Option<i64> {
        self.queue.get(self.index).copied()
    }

    /// 0.0–1.0 across the whole queue, counting the current game's own
    /// progress.
    pub fn progress(&self, current: Option<f32>) -> f32 {
        if self.queue.is_empty() {
            return 1.0;
        }
        let done = self.index as f32
            + match current {
                Some(p) if self.index < self.queue.len() => p.clamp(0.0, 1.0),
                _ => 0.0,
            };
        (done / self.queue.len() as f32).clamp(0.0, 1.0)
    }

    /// The pill's text: which game of how many, and the percentage.
    pub fn label(&self, current: Option<f32>) -> String {
        if self.queue.is_empty() {
            return "No games to review".into();
        }
        let percent = (self.progress(current) * 100.0).round() as u32;
        if self.index >= self.queue.len() {
            format!(
                "Reviewed {} of {} · {percent}%",
                self.completed,
                self.total()
            )
        } else {
            format!(
                "Reviewing game {} of {} · {percent}%",
                self.index + 1,
                self.total()
            )
        }
    }

    pub fn is_finished(&self) -> bool {
        self.index >= self.queue.len() || self.cancelled
    }

    /// Move past a finished game. Returns the id that was just completed.
    pub fn advance(&mut self) -> Option<i64> {
        let done = self.current_game();
        if done.is_some() {
            self.completed += 1;
            self.index += 1;
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{EngineInfo, Score, SearchInfo};
    use std::path::PathBuf;

    fn engine() -> EngineInfo {
        EngineInfo {
            name: "Stockfish 19".into(),
            author: "the Stockfish developers".into(),
            options: vec![crate::engine::UciOption {
                name: "EvalFile".into(),
                kind: "string".into(),
                default: Some("nn-abcdef.nnue".into()),
                min: None,
                max: None,
            }],
            path: PathBuf::from("/engine"),
            bundled: true,
        }
    }

    /// Play a scripted game into the run, one evaluation per position.
    fn drive(run: &mut ReviewRun, scores: &[Score], depth: u32) {
        let mut next_id = 1u64;
        for (i, score) in scores.iter().enumerate() {
            let id = next_id;
            next_id += 1;
            run.began(id);
            for slot in 0..run.config.multipv {
                let mut info = SearchInfo {
                    depth,
                    multipv: slot + 1,
                    score: Some(*score),
                    ..SearchInfo::default()
                };
                // Give each slot a legal first move so `feed` accepts it; the
                // pipeline only reads pv[0] of the best line.
                info.pv = vec![if slot == 0 {
                    "e2e4".into()
                } else {
                    "d2d4".into()
                }];
                run.feed(id, &info);
            }
            assert!(run.finished(id), "search {i} finished");
            // A played move outside the MultiPV set triggers a separate
            // same-budget searchmoves request; answer it like the engine.
            while let Some(request) = run.next_request() {
                if request.searchmoves.is_empty() {
                    break;
                }
                let extra = next_id;
                next_id += 1;
                run.began(extra);
                let mut info = SearchInfo {
                    depth,
                    multipv: 1,
                    score: Some(*score),
                    ..SearchInfo::default()
                };
                info.pv = request.searchmoves.clone();
                run.feed(extra, &info);
                assert!(run.finished(extra), "extra search finished");
            }
        }
    }

    fn pgn() -> &'static str {
        "[Event \"Review\"]\n[White \"Player\"]\n[Black \"Stockfish 19\"]\n[Result \"0-1\"]\n\n1. e4 e5 0-1\n"
    }

    #[test]
    fn post_game_pipeline_and_live_coach_classify_the_same_position_identically() {
        use crate::review::coach::{CoachState, MoveRecord};

        // Legal's Mate before 5.Nxe5, with the same MultiPV lines and PV in
        // both paths. The live coach gets the PV from the before-position
        // search, exactly as the post-game pass does.
        let start_fen = "rn1qkbnr/ppp2p1p/3p2p1/4p3/2B1P1b1/2N2N2/PPPP1PPP/R1BQK2R w KQkq - 0 5";
        let pgn = "[SetUp \"1\"]\n[FEN \"rn1qkbnr/ppp2p1p/3p2p1/4p3/2B1P1b1/2N2N2/PPPP1PPP/R1BQK2R w KQkq - 0 5\"]\n[Result \"*\"]\n\n5. Nxe5 dxe5 *\n";
        let before_lines = vec![
            SearchInfo {
                depth: 18,
                multipv: 1,
                score: Some(Score::Cp(192)),
                pv: vec![
                    "f3e5".into(),
                    "d6e5".into(),
                    "d1g4".into(),
                    "f8h6".into(),
                    "g4f3".into(),
                    "g8f6".into(),
                ],
                ..SearchInfo::default()
            },
            SearchInfo {
                depth: 18,
                multipv: 2,
                score: Some(Score::Cp(119)),
                pv: vec![
                    "d2d4".into(),
                    "b8c6".into(),
                    "d4e5".into(),
                    "g4f3".into(),
                    "d1f3".into(),
                    "c6e5".into(),
                ],
                ..SearchInfo::default()
            },
        ];
        let after_lines = vec![SearchInfo {
            depth: 18,
            multipv: 1,
            score: Some(Score::Cp(-182)),
            pv: vec!["d6e5".into(), "d1g4".into(), "f8h6".into()],
            ..SearchInfo::default()
        }];
        let final_lines = vec![SearchInfo {
            depth: 18,
            multipv: 1,
            score: Some(Score::Cp(182)),
            pv: vec!["d1g4".into(), "g8f6".into()],
            ..SearchInfo::default()
        }];

        // Path 1: post-game pipeline, driven through the same search replies.
        let mut run = ReviewRun::from_pgn(7, pgn, ReviewConfig::default()).unwrap();
        assert_eq!(run.fens[0], start_fen);
        run.attach_engine(engine());
        let mut next_id = 1u64;
        for lines in [&before_lines, &after_lines, &final_lines] {
            let id = next_id;
            next_id += 1;
            run.began(id);
            for info in lines.iter() {
                run.feed(id, info);
            }
            assert!(run.finished(id));
        }
        assert_eq!(run.state, RunState::Done);
        let outcome = run.outcome.as_ref().expect("graded game");
        let pipeline_class = outcome.moves[0].class;
        assert_eq!(pipeline_class, Classification::Brilliant);
        assert!(outcome.moves[0].sacrifice);

        // Path 2: live coach, same before/after evaluations and played record.
        let mut coach = CoachState::new();
        coach.begin(0, 1);
        for info in before_lines.iter() {
            coach.feed(info);
        }
        assert!(coach.finish(1));
        coach.record(MoveRecord {
            ply: 0,
            fen_before: start_fen.into(),
            uci: "f3e5".into(),
            san: "Nxe5".into(),
            to: Some(shakmaty::Square::E5),
            in_book: false,
            time_pressure: false,
            captured: true,
        });
        coach.cover(1);
        coach.begin(1, 2);
        for info in after_lines.iter() {
            coach.feed(info);
        }
        assert!(coach.finish(2));
        let live = coach.report_at(0).expect("live report");
        assert_eq!(live.class, pipeline_class);
        assert_eq!(live.class, Classification::Brilliant);
    }

    #[test]
    fn a_bound_info_line_cannot_replace_a_complete_pv() {
        let mut run = ReviewRun::from_pgn(7, pgn(), ReviewConfig::default()).unwrap();
        run.attach_engine(engine());
        let request = run.next_request().expect("first search");
        assert!(request.searchmoves.is_empty());
        run.began(1);
        let complete = SearchInfo {
            depth: 18,
            multipv: 1,
            score: Some(Score::Cp(20)),
            pv: vec!["e2e4".into(), "e7e5".into(), "g1f3".into(), "b8c6".into()],
            ..SearchInfo::default()
        };
        assert!(run.feed(1, &complete));
        // Stockfish's cutoff line is a bound with a two-ply stub PV. It must
        // not overwrite the last full line or the sacrifice check sees a
        // truncated game.
        let bound = SearchInfo {
            depth: 19,
            multipv: 1,
            score: Some(Score::Cp(31)),
            pv: vec!["e2e4".into(), "e7e5".into()],
            is_bound: true,
            ..SearchInfo::default()
        };
        assert!(run.feed(1, &bound));
        assert!(run.finished(1));
        let stored = run.evals[0].as_ref().expect("stored eval");
        assert_eq!(stored.lines[0].score, Score::Cp(20));
        assert_eq!(
            stored.lines[0].pv,
            vec!["e2e4", "e7e5", "g1f3", "b8c6"],
            "complete PV survives the bound info"
        );
        assert_eq!(stored.depth, 18);
    }

    #[test]
    fn a_run_needs_one_search_per_position_and_no_more() {
        let mut run = ReviewRun::from_pgn(7, pgn(), ReviewConfig::default()).unwrap();
        assert_eq!(run.positions(), 3, "start, after e4, after e5");
        assert_eq!(run.fens[0], crate::chess_core::Game::new().fen());

        // Until an engine is attached the run can be built but not graded.
        run.attach_engine(engine());
        drive(&mut run, &[Score::Cp(20), Score::Cp(15), Score::Cp(18)], 18);
        assert_eq!(run.next, 3);
        assert_eq!(run.state, RunState::Done);
        assert!(run.next_request().is_none(), "nothing left to search");
        assert!((run.progress() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_game_ending_in_mate_grades_its_last_position_from_the_rules() {
        // Fool's mate: the final position has no legal move, so Stockfish
        // would answer `bestmove (none)` with no line and the pass would wait
        // forever. The rules settle it instead.
        let pgn = "[White \"Player\"]\n[Black \"Opponent\"]\n[Result \"0-1\"]\n\n\
             1. f3 e5 2. g4 Qh4# 0-1";
        let mut run = ReviewRun::from_pgn(9, pgn, ReviewConfig::default()).unwrap();
        run.attach_engine(engine());
        assert_eq!(run.positions(), 5, "start plus four plies");
        drive(
            &mut run,
            &[Score::Cp(15), Score::Cp(20), Score::Cp(10), Score::Cp(25)],
            17,
        );
        // The screen settles decided positions once the last search returns.
        assert_eq!(run.next, 4, "the mate position was not searched");
        assert!(run.settle_decided());
        // Four searches ran; the fifth position was never sent to the engine.
        assert_eq!(run.next, 5);
        assert_eq!(run.state, RunState::Done);
        assert!(run.next_request().is_none());

        // The mate is stored as a decided position with no move to suggest.
        let last = run.evals[4].as_ref().expect("the final position is graded");
        assert_eq!(last.lines.len(), 1);
        assert!(last.lines[0].uci.is_empty(), "no move to recommend");
        assert_eq!(last.lines[0].score, Score::Mate(0));
        // Black delivered mate, so Black's last move cost nothing.
        let outcome = run.outcome.as_ref().expect("graded");
        let mated = &outcome.moves[3];
        assert_eq!(mated.san, "Qh4#");
        assert!((mated.win_loss - 0.0).abs() < 1e-9);
    }

    #[test]
    fn every_move_is_graded_from_the_two_evaluations_around_it() {
        let mut run = ReviewRun::from_pgn(7, pgn(), ReviewConfig::default()).unwrap();
        run.attach_engine(engine());
        drive(
            &mut run,
            &[Score::Cp(20), Score::Cp(15), Score::Cp(300)],
            18,
        );
        let outcome = run.outcome.as_ref().expect("graded");

        assert_eq!(outcome.moves.len(), 2);
        let e4 = &outcome.moves[0];
        assert_eq!(e4.san, "e4");
        assert_eq!(e4.cp_before, 20);
        assert_eq!(e4.cp_after, 15, "the engine's score after the move");
        assert!(e4.best_uci.is_some());
        assert!(e4.best_san.is_some());
        assert!(e4.note.is_some());
        assert!(!e4.comment.is_empty());
        // White's view of the graph.
        assert_eq!(e4.white_cp_before(), 20);
        assert_eq!(e4.white_cp_after(), -15);

        // The identity records the engine and the search settings.
        assert_eq!(outcome.engine_name, "Stockfish");
        assert_eq!(outcome.engine_version, "19");
        assert_eq!(outcome.nnue.as_deref(), Some("nn-abcdef.nnue"));
        assert!(outcome.settings_hash.contains("multipv=3"));
        assert!(outcome.settings_hash.contains("movetime=700"));
        assert_eq!(outcome.depth, Some(18));
    }

    #[test]
    fn accuracy_comes_from_the_per_move_losses() {
        let mut run = ReviewRun::from_pgn(7, pgn(), ReviewConfig::default()).unwrap();
        run.attach_engine(engine());
        drive(&mut run, &[Score::Cp(0), Score::Cp(0), Score::Cp(0)], 18);
        let outcome = run.outcome.as_ref().unwrap();
        // Equal evaluations on both sides of each move: no loss, full accuracy.
        assert!((outcome.accuracy_for(true).unwrap() - 100.0).abs() < 0.01);
        assert!((outcome.accuracy_for(false).unwrap() - 100.0).abs() < 0.01);

        let mut swung = ReviewRun::from_pgn(7, pgn(), ReviewConfig::default()).unwrap();
        swung.attach_engine(engine());
        drive(
            &mut swung,
            &[Score::Cp(0), Score::Cp(0), Score::Cp(900)],
            18,
        );
        let outcome = swung.outcome.as_ref().unwrap();
        // Black's e5 walked into a lost position; White played no losing move.
        assert!((outcome.accuracy_for(true).unwrap() - 100.0).abs() < 0.01);
        assert!(outcome.accuracy_for(false).unwrap() < 50.0);
        assert_eq!(
            outcome.counts(false)[Classification::ALL
                .iter()
                .position(|c| *c == Classification::Blunder)
                .unwrap()],
            1
        );
    }

    #[test]
    fn a_mate_score_becomes_a_won_position_not_a_number() {
        let mut run = ReviewRun::from_pgn(7, pgn(), ReviewConfig::default()).unwrap();
        run.attach_engine(engine());
        // White had mate in one and played e4 instead, after which Black is
        // simply winning: the forced mate is gone, which is a miss whatever the
        // exact number says.
        drive(
            &mut run,
            &[Score::Mate(1), Score::Cp(300), Score::Cp(300)],
            18,
        );
        let outcome = run.outcome.as_ref().unwrap();
        assert_eq!(outcome.moves.len(), 2);
        // The eval after the first move no longer sees White's mate.
        assert!(
            outcome.moves[0].win_loss > 0.4,
            "losing a forced mate is a decisive loss"
        );
        assert_eq!(outcome.moves[0].class, Classification::Miss);
    }

    #[test]
    fn the_identity_changes_with_the_budget_and_not_with_the_thresholds() {
        let info = engine();
        let base = ReviewConfig::default();
        let mut deeper = base.clone();
        deeper.budget = SearchBudget::Depth(22);
        assert_ne!(base.identity(&info), deeper.identity(&info));

        let mut tuned = base.clone();
        tuned.thresholds.mistake_max = 0.25;
        assert_eq!(base.identity(&info), tuned.identity(&info));
    }

    #[test]
    fn settings_round_trip_through_the_profile() {
        let db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("Player", "").unwrap();
        let mut config = ReviewConfig::default();
        config.thresholds.inaccuracy_max = 0.08;
        config.accuracy.harmonic_weight = 0.5;
        config.accuracy.arithmetic_weight = 0.5;
        config.multipv = 4;
        config.budget = SearchBudget::Depth(20);
        config.save(&db, profile);

        let back = ReviewConfig::load(&db, profile);
        assert_eq!(back, config);
    }

    #[test]
    fn a_corrupt_stored_setting_falls_back_to_the_defaults() {
        let db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("Player", "").unwrap();
        db.set_setting(profile, ReviewConfig::THRESHOLDS_KEY, "{not json")
            .unwrap();
        db.set_setting(profile, ReviewConfig::MULTIPV_KEY, "99")
            .unwrap();
        let config = ReviewConfig::load(&db, profile);
        assert_eq!(config.thresholds, Thresholds::default());
        assert_eq!(config.multipv, 5, "clamped to the engine's sensible width");
    }

    #[test]
    fn a_pass_persists_and_reopens_without_recalculation() {
        let mut db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("Player", "").unwrap();
        let game_id = db
            .save_game(
                profile,
                &crate::data::NewGame {
                    white: "Player",
                    black: "Stockfish 19",
                    white_elo: None,
                    black_elo: None,
                    result: "0-1",
                    time_control: None,
                    eco: None,
                    opening: None,
                    played_at: 1_700_000_000,
                    pgn: pgn(),
                    time_class: None,
                    player_colour: None,
                },
            )
            .unwrap();

        let mut run = ReviewRun::from_pgn(game_id, pgn(), ReviewConfig::default()).unwrap();
        run.attach_engine(engine());
        drive(&mut run, &[Score::Cp(0), Score::Cp(0), Score::Cp(500)], 18);
        let outcome = run.outcome.clone().unwrap();
        let review_id = outcome.persist(&mut db, profile).unwrap();

        // The stored rows carry the classification and every number behind it.
        let moves = db.review_moves(profile, review_id).unwrap();
        assert_eq!(moves.len(), 2);
        assert_eq!(moves[0].san, "e4");
        assert_eq!(moves[0].cp_before, Some(0));
        assert_eq!(moves[0].cp_after, Some(0));
        assert!(moves[0].win_loss.is_some());
        assert!(moves[0].accuracy.is_some());

        // The review header says exactly what was used.
        let stored = db
            .latest_review(profile, game_id)
            .unwrap()
            .expect("a stored pass");
        assert_eq!(stored.engine_label(), "Stockfish 19");
        assert!(stored.accuracy_white.is_some_and(|a| a > 99.0));
        assert!(stored.accuracy_black.is_some_and(|a| a < 50.0));
        let thresholds = Thresholds::from_json(stored.thresholds.as_deref().unwrap());
        assert_eq!(thresholds, Thresholds::default());
        assert!(stored.accuracy_config.is_some());

        // The accepted accuracy closes the review queue for this game.
        assert_eq!(db.unreviewed_count(profile).unwrap(), 0);

        // And the same identity replaces its own pass.
        let again = outcome.persist(&mut db, profile).unwrap();
        assert_eq!(again, review_id);
    }

    #[test]
    fn the_batch_pill_counts_games_and_positions() {
        let batch = BatchReview::new(vec![1, 2]);
        assert_eq!(batch.total(), 2);
        assert_eq!(batch.current_game(), Some(1));
        assert!((batch.progress(None) - 0.0).abs() < 1e-6);
        assert!(batch.label(Some(0.5)).contains("game 1 of 2"));
        assert!(batch.label(Some(0.5)).contains("25%"));

        let mut batch = batch;
        assert_eq!(batch.advance(), Some(1));
        assert_eq!(batch.current_game(), Some(2));
        assert_eq!(batch.advance(), Some(2));
        assert!(batch.is_finished());
        assert!((batch.progress(None) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_game_that_cannot_be_replayed_is_rejected_at_the_failing_move() {
        let broken = "[Event \"x\"]\n\n1. e4 e5 2. Qxf7 0-1\n";
        // Qxf7 is illegal with the queen on d1, so the file must be refused.
        let error = ReviewRun::from_pgn(1, broken, ReviewConfig::default()).unwrap_err();
        assert!(error.contains("Qxf7"), "got {error}");
    }

    /// Real-engine audit harness over the Byrne-Fischer and Opera games, plus
    /// any games listed in `CT_DUMP_DB`/`CT_DUMP_GAMES`. Skips itself when no
    /// Stockfish is installed so CI can run it where the binary is present.
    ///
    /// ```text
    /// CT_DUMP_DB=/tmp/ct-audit/chess-trainer.sqlite \
    ///   cargo test review::pipeline::tests::live_review_dump -- --nocapture
    /// ```
    #[test]
    fn live_review_dump() {
        use crate::engine::{EngineEvent, EngineManager, EngineMode, EngineOptions, EngineRole};
        use crate::review::{expectation, material_pawns};
        use std::time::{Duration, Instant};

        fn material_for(position: &shakmaty::Chess, mover: shakmaty::Color) -> i32 {
            let white = material_pawns(position.board(), shakmaty::Color::White);
            let black = material_pawns(position.board(), shakmaty::Color::Black);
            match mover {
                shakmaty::Color::White => white - black,
                shakmaty::Color::Black => black - white,
            }
        }

        fn run_game(
            manager: &mut EngineManager,
            info: &EngineInfo,
            game_id: i64,
            pgn: &str,
            config: ReviewConfig,
        ) -> ReviewOutcome {
            let mut run = ReviewRun::from_pgn(game_id, pgn, config).unwrap();
            run.attach_engine(info.clone());
            let deadline = Instant::now() + Duration::from_secs(900);
            while Instant::now() < deadline {
                run.settle_decided();
                if matches!(
                    run.state,
                    RunState::Done | RunState::Failed | RunState::Cancelled
                ) {
                    break;
                }
                if let Some(request) = run.next_request() {
                    let id = manager
                        .analyze(EngineRole::Coach, request)
                        .expect("submit review search");
                    run.began(id);
                }
                let mut progressed = false;
                for event in manager.poll() {
                    match event {
                        EngineEvent::Info { id, info, .. } => {
                            progressed |= run.feed(id, &info);
                        }
                        EngineEvent::BestMove { id, .. } => {
                            progressed |= run.finished(id);
                        }
                        _ => {}
                    }
                }
                if !progressed {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            assert_eq!(run.state, RunState::Done, "run failed: {:?}", run.error);
            run.outcome.clone().expect("outcome")
        }

        fn dump(outcome: &ReviewOutcome, label: &str, dist: &mut [usize; 10]) {
            println!("\n=== {label} (game {}) ===", outcome.game_id);
            println!(
                "ply\tmove\tcp_before\tcp_after\twin_before\twin_after\tloss\tbest\tgap2\tmat_before\tmat_pv_end\tclass\treason"
            );
            for mv in &outcome.moves {
                if let Some(index) = Classification::ALL.iter().position(|c| *c == mv.class) {
                    dist[index] += 1;
                }
                let before_win = expectation(mv.cp_before);
                let after_win = 1.0 - expectation(mv.cp_after);
                let cp_after_mover = -mv.cp_after;
                let before_eval = outcome.evals.get(mv.ply).and_then(Option::as_ref);
                let gap = before_eval.and_then(|e| {
                    let first = e.lines.first()?.score.centipawns();
                    let second = e.lines.get(1)?.score.centipawns();
                    Some(expectation(first) - expectation(second))
                });
                let game = crate::chess_core::Game::from_fen(&outcome.fens[mv.ply]).ok();
                let (mat_before, mat_pv_end) = match game {
                    Some(mut game) => {
                        let mover = game.turn();
                        let before = material_for(game.position(), mover);
                        for uci in &mv.played_pv {
                            if game.play_uci(uci).is_err() {
                                break;
                            }
                        }
                        (before, material_for(game.position(), mover))
                    }
                    None => (0, 0),
                };
                let reason = mv
                    .comment
                    .split("\n\n")
                    .next()
                    .unwrap_or("")
                    .replace(['\t', '\n'], " ");
                if mv.class == Classification::Brilliant {
                    let trace = crate::chess_core::Game::from_fen(&outcome.fens[mv.ply])
                        .ok()
                        .and_then(|g| {
                            let mv_played = crate::chess_core::parse_uci(g.position(), &mv.uci)?;
                            Some(crate::review::sacrifice_trace(
                                g.position(),
                                mv_played,
                                &mv.played_pv,
                                &crate::review::Rules::load_default(),
                            ))
                        });
                    println!(
                        "BRILLIANT_TRACE ply={} san={} fen={} trace={:?}",
                        mv.ply, mv.san, outcome.fens[mv.ply], trace
                    );
                }
                println!(
                    "{}\t{}\t{}\t{}\t{:.3}\t{:.3}\t{:.3}\t{}\t{}\t{}\t{}\t{}\t{}",
                    mv.ply,
                    mv.san,
                    mv.cp_before,
                    cp_after_mover,
                    before_win,
                    after_win,
                    mv.win_loss,
                    mv.best_san.as_deref().unwrap_or("-"),
                    gap.map(|g| format!("{g:.3}")).unwrap_or_else(|| "-".into()),
                    mat_before,
                    mat_pv_end,
                    mv.class.label(),
                    reason,
                );
            }
            let games = 1usize;
            println!(
                "-- {label}: {} moves, accuracy white {:.1} black {:.1} ({games} game)",
                outcome.moves.len(),
                outcome.accuracy.white.unwrap_or(0.0),
                outcome.accuracy.black.unwrap_or(0.0),
            );
        }

        let Some(binary) = crate::engine::discover() else {
            eprintln!("no Stockfish installed; skipping the live review dump");
            return;
        };
        let mut manager = EngineManager::start(
            Some(binary),
            EngineMode::Single,
            EngineOptions::coach(64, 1),
        );
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline && !manager.is_ready(EngineRole::Coach) {
            let _ = manager.poll();
            std::thread::sleep(Duration::from_millis(20));
        }
        let info = manager.engine_info().cloned().expect("engine handshake");
        println!("engine: {}", info.name);

        let budget_ms: u64 = std::env::var("CT_DUMP_BUDGET_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_MOVETIME_MS);
        let config = ReviewConfig {
            budget: SearchBudget::Movetime(budget_ms),
            ..ReviewConfig::default()
        };

        // The famous games the brief asks to verify with the real engine.
        let byrne = "[Event \"Byrne-Fischer\"]\n[White \"Byrne\"]\n[Black \"Fischer\"]\n[Result \"0-1\"]\n\n1. Nf3 Nf6 2. c4 g6 3. Nc3 Bg7 4. d4 O-O 5. Bf4 d5 6. Qb3 dxc4 7. Qxc4 c6 8. e4 Nbd7 9. Rd1 Nb6 10. Qc5 Bg4 11. Bg5 Na4 12. Qa3 Nxc3 13. bxc3 Nxe4 14. Bxe7 Qb6 15. Bc4 Nxc3 16. Bc5 Rfe8+ 17. Kf1 Be6 18. Bxb6 Bxc4+ 19. Kg1 Ne2+ 20. Kf1 Nxd4+ 21. Kg1 Ne2+ 22. Kf1 Nc3+ 23. Kg1 axb6 24. Qb4 Ra4 25. Qxb6 Nxd1 26. h3 Rxa2 27. Kh2 Nxf2 28. Re1 Rxe1 29. Qd8+ Bf8 30. Nxe1 Bd5 31. Nf3 Ne4 32. Qb8 b5 33. h4 h5 34. Ne5 Kg7 35. Kg1 Bc5+ 36. Kf1 Ng3+ 37. Ke1 Bb4+ 38. Kd1 Bb3+ 39. Kc1 Ne2+ 40. Kb1 Nc3+ 41. Kc1 Rc2# 0-1\n";
        let opera = "[Event \"Opera Game\"]\n[White \"Morphy\"]\n[Black \"Duke\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 d6 3. d4 Bg4 4. dxe5 Bxf3 5. Qxf3 dxe5 6. Bc4 Nf6 7. Qb3 Qe7 8. Nc3 c6 9. Bg5 b5 10. Nxb5 cxb5 11. Bxb5+ Nbd7 12. O-O-O Rd8 13. Rxd7 Rxd7 14. Rd1 Qe6 15. Bxd7+ Nxd7 16. Qb8+ Nxb8 17. Rd8# 1-0\n";

        let mut dist = [0usize; 10];
        let mut games = 0usize;
        let mut moves = 0usize;

        // Database games (all stored reviewed passes by default).
        if let Ok(path) = std::env::var("CT_DUMP_DB") {
            let db = Db::open(std::path::Path::new(&path)).expect("audit database");
            let profile = db
                .profiles()
                .unwrap()
                .first()
                .map(|p| p.id)
                .expect("profile");
            let ids: Vec<i64> = std::env::var("CT_DUMP_GAMES")
                .unwrap_or_else(|_| "1,592".into())
                .split(',')
                .filter_map(|s| s.trim().parse().ok())
                .collect();
            for id in ids {
                let pgn = db
                    .game_pgn(profile, id)
                    .unwrap()
                    .unwrap_or_else(|| panic!("game {id} missing"));
                let started = Instant::now();
                let outcome = run_game(&mut manager, &info, id, &pgn, config.clone());
                dump(&outcome, &format!("db game {id}"), &mut dist);
                eprintln!(
                    "game {id}: {} moves in {:?}",
                    outcome.moves.len(),
                    started.elapsed()
                );
                games += 1;
                moves += outcome.moves.len();
            }
        }

        let started = Instant::now();
        let outcome = run_game(&mut manager, &info, 9001, byrne, config.clone());
        dump(&outcome, "Byrne-Fischer 1956", &mut dist);
        eprintln!("Byrne-Fischer: {:?}", started.elapsed());
        games += 1;
        moves += outcome.moves.len();
        if let Some(m) = outcome.moves.iter().find(|m| m.san == "Be6" && m.ply == 33) {
            let game = crate::chess_core::Game::from_fen(&outcome.fens[m.ply]).ok();
            let trace = game.and_then(|g| {
                let mv = crate::chess_core::parse_uci(g.position(), &m.uci)?;
                Some(crate::review::sacrifice_trace(
                    g.position(),
                    mv,
                    &m.played_pv,
                    &crate::review::Rules::load_default(),
                ))
            });
            println!(
                "CHECK Byrne-Fischer 17...Be6: class={} sacrifice={} cp_before={} win_before={:.3} win_after={:.3} loss={:.4} trace={:?}",
                m.class.label(),
                m.sacrifice,
                m.cp_before,
                crate::review::expectation(m.cp_before),
                1.0 - crate::review::expectation(m.cp_after),
                m.win_loss,
                trace
            );
        } else {
            println!("CHECK Byrne-Fischer 17...Be6: move not found at ply 33");
        }
        if let Some(m) = outcome.moves.iter().find(|m| m.san == "d5" && m.ply == 9) {
            println!(
                "CHECK Byrne-Fischer 5...d5: class={} sacrifice={} (was false Brilliant before the capture-extension fix)",
                m.class.label(),
                m.sacrifice
            );
        } else {
            println!("CHECK Byrne-Fischer 5...d5: move not found at ply 9");
        }

        let started = Instant::now();
        let outcome = run_game(&mut manager, &info, 9002, opera, config.clone());
        dump(&outcome, "Morphy Opera Game 1858", &mut dist);
        eprintln!("Opera: {:?}", started.elapsed());
        games += 1;
        moves += outcome.moves.len();
        if let Some(m) = outcome
            .moves
            .iter()
            .find(|m| m.san == "Qb8+" && m.ply == 30)
        {
            let game = crate::chess_core::Game::from_fen(&outcome.fens[m.ply]).ok();
            let trace = game.and_then(|g| {
                let mv = crate::chess_core::parse_uci(g.position(), &m.uci)?;
                Some(crate::review::sacrifice_trace(
                    g.position(),
                    mv,
                    &m.played_pv,
                    &crate::review::Rules::load_default(),
                ))
            });
            println!(
                "CHECK Opera 16.Qb8+: class={} sacrifice={} cp_before={} win_before={:.3} win_after={:.3} loss={:.4} trace={:?}",
                m.class.label(),
                m.sacrifice,
                m.cp_before,
                crate::review::expectation(m.cp_before),
                1.0 - crate::review::expectation(m.cp_after),
                m.win_loss,
                trace
            );
        } else {
            println!("CHECK Opera 16.Qb8+: move not found at ply 30");
        }

        println!("\n=== distribution over {moves} moves across {games} games ===");
        for (i, class) in Classification::ALL.iter().enumerate() {
            let per_k = dist[i] as f64 * 1000.0 / moves.max(1) as f64;
            println!(
                "{:<12} count={:<5} per1000={:.1}",
                class.label(),
                dist[i],
                per_k
            );
        }
        manager.shutdown();
    }
}
