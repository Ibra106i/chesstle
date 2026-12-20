//! Screen 4: Game Review, plus the free analysis board.
//!
//! The review is a batch job with a face. A pass walks every position in the
//! stored game, asks Stockfish once per position, grades each move from the two
//! evaluations around it, and persists the result. Once a full pass exists the
//! screen reads it back and never asks the engine to grade that game again;
//! reopening a reviewed game is a database read.
//!
//! Nothing here decides what a classification means. The categories, the
//! accuracy formula and the overlap order live in `review`, so the live coach
//! and this screen cannot disagree.

use std::time::Duration;

use egui::{Align2, Color32, FontId, RichText, Sense, Stroke, pos2, vec2};
use shakmaty::Position;

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::assets::pieces::PieceArt;
use crate::chess_core::tree::AnalysisTree;
use crate::chess_core::{self, Game, PgnTags};
use crate::data::{GameSummary, StoredReview};
use crate::engine::{AnalyzeRequest, EngineEvent, EngineRole, Score, SearchInfo};
use crate::jobs::Job;
use crate::review::accuracy::AccuracyConfig;
use crate::review::pipeline::{
    BatchReview, GradedMove, ReviewConfig, ReviewOutcome, ReviewRun, RunState, SearchBudget,
};
use crate::review::{self, Classification, ClassificationInput, PositionEval, Rules, Thresholds};
use crate::ui::{board, widgets};

/// Seconds between autoplay plies on the review board.
pub const AUTOPLAY_PERIOD: f64 = 1.0;

/// Keyboard navigation applied to the free analysis board's tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreeStep {
    Back,
    Forward,
    Start,
    End,
    PrevVariation,
    NextVariation,
    Delete,
}

/// How a game's review is put on screen.
#[derive(Clone, Debug)]
pub struct ReviewView {
    pub title: String,
    pub result: String,
    pub start_fen: String,
    /// Position before the game, then after every replayable move.
    pub fens: Vec<String>,
    pub moves: Vec<ViewMove>,
    /// One entry per searched position on a live pass; empty when reopened.
    pub evals: Vec<Option<PositionEval>>,
    /// White's expected score after every position, 0.0–1.0, computed once.
    pub series: Vec<f32>,
    pub accuracy_white: Option<f64>,
    pub accuracy_black: Option<f64>,
    pub engine_label: String,
    pub nnue: Option<String>,
    pub settings_hash: String,
    pub depth: Option<u32>,
    pub thresholds: Thresholds,
    pub accuracy_config: AccuracyConfig,
    pub eco: Option<String>,
    pub opening: Option<String>,
    /// True when every number came from the database, not from this session.
    pub stored: bool,
    /// Stored move rows that could not be replayed, if any.
    pub truncated: usize,
}

/// One move as the screen needs it.
///
/// It is deliberately not `GradedMove`: a stored row may carry no numbers or a
/// category key this build does not know, and the screen says so instead of
/// inventing a value.
#[derive(Clone, Debug)]
pub struct ViewMove {
    pub ply: usize,
    pub uci: String,
    pub san: String,
    pub class: Option<Classification>,
    /// The stored key when it did not match a known category.
    pub raw_class: Option<String>,
    pub cp_before: Option<i32>,
    pub cp_after: Option<i32>,
    pub win_loss: Option<f64>,
    pub accuracy: Option<f64>,
    pub best_uci: Option<String>,
    pub best_san: Option<String>,
    pub comment: String,
    /// MultiPV lines before the move, when this session or the stored pass
    /// still has them. The retry helper feeds these into the same classifier.
    pub alternatives: Vec<review::Line>,
}

impl ViewMove {
    pub fn is_white(&self) -> bool {
        self.ply.is_multiple_of(2)
    }

    pub fn move_label(&self) -> String {
        let number = self.ply / 2 + 1;
        if self.is_white() {
            format!("{number}.")
        } else {
            format!("{number}...")
        }
    }

    /// White-relative centipawns before the move.
    pub fn white_cp_before(&self) -> Option<i32> {
        self.cp_before
            .map(|cp| if self.is_white() { cp } else { -cp })
    }

    /// White-relative centipawns after the move.
    pub fn white_cp_after(&self) -> Option<i32> {
        self.cp_after
            .map(|cp| if self.is_white() { -cp } else { cp })
    }

    pub fn class_label(&self) -> &str {
        if let Some(class) = self.class {
            class.label()
        } else {
            self.raw_class.as_deref().unwrap_or("Unclassified")
        }
    }

    fn from_graded(m: &GradedMove) -> Self {
        Self {
            ply: m.ply,
            uci: m.uci.clone(),
            san: m.san.clone(),
            class: Some(m.class),
            raw_class: None,
            cp_before: Some(m.cp_before),
            cp_after: Some(m.cp_after),
            win_loss: Some(m.win_loss),
            accuracy: Some(m.accuracy),
            best_uci: m.best_uci.clone(),
            best_san: m.best_san.clone(),
            comment: m.comment.clone(),
            alternatives: m.alternatives.clone(),
        }
    }
}

impl ReviewView {
    pub fn from_outcome(outcome: &ReviewOutcome) -> Self {
        let moves: Vec<ViewMove> = outcome.moves.iter().map(ViewMove::from_graded).collect();
        let series = compute_eval_series(&moves);
        Self {
            title: outcome.title.clone(),
            result: outcome.result.clone(),
            start_fen: outcome.start_fen.clone(),
            fens: outcome.fens.clone(),
            moves,
            evals: outcome.evals.clone(),
            series,
            accuracy_white: outcome.accuracy.white,
            accuracy_black: outcome.accuracy.black,
            engine_label: format!("{} {}", outcome.engine_name, outcome.engine_version)
                .trim()
                .to_string(),
            nnue: outcome.nnue.clone(),
            settings_hash: outcome.settings_hash.clone(),
            depth: outcome.depth,
            thresholds: outcome.thresholds,
            accuracy_config: outcome.accuracy_config,
            eco: outcome.eco.map(str::to_string),
            opening: outcome.opening.map(str::to_string),
            stored: false,
            truncated: 0,
        }
    }

    /// Rebuild the screen from stored rows and the stored PGN.
    ///
    /// The PGN supplies the positions; the review rows supply every number.
    /// A row whose SAN no longer replays is not guessed at: the replay stops
    /// and `truncated` says how many rows were left unshown.
    pub fn from_stored(
        pgn: &str,
        stored: &StoredReview,
        rows: &[crate::data::StoredReviewMove],
    ) -> Result<Self, String> {
        let parsed = chess_core::parse_pgn(pgn).map_err(|e| e.to_string())?;
        let first = parsed.first().ok_or("the PGN contains no game")?;
        let start_fen = first.start_fen.clone().unwrap_or_else(|| Game::new().fen());
        let mut walk = Game::from_fen(&start_fen).map_err(|e| e.to_string())?;
        let config = stored
            .accuracy_config
            .as_deref()
            .map(AccuracyConfig::from_json)
            .unwrap_or_default();
        let thresholds = stored
            .thresholds
            .as_deref()
            .map(Thresholds::from_json)
            .unwrap_or_default();

        let mut fens = vec![walk.fen()];
        let mut moves = Vec::with_capacity(rows.len());
        let mut truncated = 0usize;
        for row in rows {
            let Some(mv) = san_to_move(walk.position(), &row.san) else {
                truncated = rows.len() - moves.len();
                break;
            };
            let fen_before = walk.fen();
            let uci = chess_core::move_to_uci(mv);
            let best_uci = row.best_move.clone();
            let best_san = best_uci.as_deref().and_then(|uci| {
                let position = Game::from_fen(&fen_before).ok()?;
                chess_core::parse_uci(position.position(), uci)
                    .map(|best| san_of(position.position(), best))
            });
            let raw = row.classification.clone();
            let class = raw.as_deref().and_then(Classification::from_key);
            let win_loss = row.win_loss;
            let accuracy = row
                .accuracy
                .or_else(|| win_loss.map(|loss| config.move_accuracy(loss)));
            let alternatives = row
                .alternatives
                .iter()
                .map(|alt| review::Line {
                    uci: alt.uci.clone(),
                    score: Score::Cp(review::cp_from_expectation(alt.win)),
                    pv: vec![alt.uci.clone()],
                })
                .collect();
            moves.push(ViewMove {
                ply: moves.len(),
                uci,
                san: row.san.clone(),
                class,
                raw_class: if class.is_none() { raw } else { None },
                cp_before: row.cp_before,
                cp_after: row.cp_after,
                win_loss,
                accuracy,
                best_uci,
                best_san,
                comment: row.comment.clone().unwrap_or_default(),
                alternatives,
            });
            walk.play(mv).map_err(|e| e.to_string())?;
            fens.push(walk.fen());
        }

        let series = compute_eval_series(&moves);
        Ok(Self {
            title: format!(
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
            ),
            result: first.result.clone().unwrap_or_else(|| "*".to_string()),
            start_fen,
            fens,
            moves,
            evals: Vec::new(),
            series,
            accuracy_white: stored.accuracy_white,
            accuracy_black: stored.accuracy_black,
            engine_label: stored.engine_label(),
            nnue: stored.nnue.clone(),
            settings_hash: stored.settings_hash.clone(),
            depth: stored.depth,
            thresholds,
            accuracy_config: config,
            eco: first.tags.get("ECO").cloned(),
            opening: first
                .tags
                .get("Opening")
                .cloned()
                .or_else(|| first.tags.get("Variation").cloned()),
            stored: true,
            truncated,
        })
    }

    pub fn plies(&self) -> usize {
        self.moves.len()
    }

    pub fn last_ply(&self) -> usize {
        self.fens.len().saturating_sub(1)
    }

    pub fn move_at(&self, ply: usize) -> Option<&ViewMove> {
        self.moves.iter().find(|m| m.ply == ply)
    }

    /// Move-list rows: each row pairs a White entry with the following Black
    /// entry when they belong together. Built once per draw for the
    /// virtualized list so scrolling never lays out the whole game.
    pub fn move_rows(&self) -> Vec<(usize, Option<usize>)> {
        let mut rows = Vec::with_capacity(self.moves.len().div_ceil(2));
        let mut index = 0;
        while index < self.moves.len() {
            let first = &self.moves[index];
            let second = self
                .moves
                .get(index + 1)
                .filter(|m| m.is_white() != first.is_white())
                .map(|_| index + 1);
            rows.push((index, second));
            index += 1 + usize::from(second.is_some());
        }
        rows
    }

    pub fn counts(&self, white: bool) -> [usize; 10] {
        let mut counts = [0usize; 10];
        for mv in self.moves.iter().filter(|m| m.is_white() == white) {
            if let Some(class) = mv.class
                && let Some(i) = Classification::ALL.iter().position(|c| *c == class)
            {
                counts[i] += 1;
            }
        }
        counts
    }

    /// The best move the analysis found for the position at `ply`.
    ///
    /// A live pass has the engine's own line; a stored pass only kept the
    /// preferred move of the move that was played from that position.
    pub fn best_uci_at(&self, ply: usize) -> Option<&str> {
        if let Some(uci) = self
            .evals
            .get(ply)
            .and_then(Option::as_ref)
            .and_then(PositionEval::best_uci)
        {
            return Some(uci);
        }
        self.move_at(ply).and_then(|m| m.best_uci.as_deref())
    }

    /// The plies worth pointing at: the worst classified moves, biggest
    /// expected-score loss first, capped so it stays a shortlist.
    pub fn key_moments(&self) -> Vec<usize> {
        let mut problems: Vec<&ViewMove> = self
            .moves
            .iter()
            .filter(|m| m.class.is_some_and(|c| c.is_problem()))
            .collect();
        if problems.is_empty() {
            return Vec::new();
        }
        problems.sort_by(|a, b| {
            b.win_loss
                .unwrap_or(0.0)
                .partial_cmp(&a.win_loss.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.ply.cmp(&b.ply))
        });
        let mut plies: Vec<usize> = problems.into_iter().take(3).map(|m| m.ply).collect();
        plies.sort_unstable();
        plies
    }

    /// The playable position at `ply`, replayed from the start.
    pub fn position_at(&self, ply: usize) -> Game {
        let mut game = Game::from_fen(&self.start_fen).unwrap_or_else(|_| Game::new());
        for mv in self.moves.iter().take(ply) {
            if game.play_uci(&mv.uci).is_err() {
                break;
            }
        }
        game
    }

    /// The playable position at `ply`, read from the FENs already replayed
    /// when the view was built, so per-frame drawing does not replay the game.
    pub fn game_at(&self, ply: usize) -> Game {
        let fen = self.fens.get(ply).unwrap_or(&self.start_fen);
        Game::from_fen(fen).unwrap_or_else(|_| Game::new())
    }
}

fn san_to_move(position: &shakmaty::Chess, san: &str) -> Option<shakmaty::Move> {
    shakmaty::san::SanPlus::from_ascii(san.trim().as_bytes())
        .ok()?
        .san
        .to_move(position)
        .ok()
}

fn san_of(position: &shakmaty::Chess, mv: shakmaty::Move) -> String {
    shakmaty::san::SanPlus::from_move(position.clone(), mv).to_string()
}

/// One in-flight retry of a mistake.
pub struct RetryState {
    /// Index into `view.moves` of the move being retried.
    pub index: usize,
    /// FEN before the move, so "Try again" resets to the same position.
    pub fen: String,
    pub game: Game,
    pub request: Option<u64>,
    pub last: Option<SearchInfo>,
    pub attempt: Option<String>,
    pub attempt_san: Option<String>,
    pub result: Option<RetryResult>,
    pub error: Option<String>,
}

/// The verdict on an attempted move.
pub struct RetryResult {
    pub class: Classification,
    pub loss: f64,
    pub better_san: Option<String>,
    pub paragraphs: Vec<String>,
}

impl RetryState {
    fn new(view: &ReviewView, index: usize) -> Option<Self> {
        let mv = view.moves.get(index)?;
        let before = view.position_at(mv.ply);
        Some(Self {
            index,
            fen: before.fen(),
            game: before,
            request: None,
            last: None,
            attempt: None,
            attempt_san: None,
            result: None,
            error: None,
        })
    }
}

/// The free board: one tree, one current position, one engine view.
pub struct FreeBoard {
    pub tree: chess_core::tree::AnalysisTree,
    pub board: board::BoardState,
    pub flip: bool,
    pub eval: Option<PositionEval>,
    pub request: Option<u64>,
    pub analysing: bool,
    pub depth: u32,
    pub pending: Vec<Option<review::Line>>,
    pub fen_input: String,
    pub pgn_input: String,
    pub typed_move: String,
    pub notice: Option<String>,
    pub error: Option<String>,
    pub tab: usize,
    /// H toggles the best-move arrow; B toggles the best-line strip.
    pub show_hint: bool,
    pub show_best_line: bool,
    pub tablebase_path: String,
    /// The loaded tables, once a directory has been added.
    pub tables: Option<shakmaty_syzygy::Tablebase<shakmaty::Chess>>,
    pub tablebase: Option<TablebaseReport>,
    pub tablebase_error: Option<String>,
    /// FEN the last report was probed from, so a frame does not re-probe.
    pub probed_fen: Option<String>,
    /// Background FEN/PGN parse from the FEN/PGN tab.
    pub io_job: Option<Job<FreeParseResult>>,
}

impl FreeBoard {
    /// Parse and play a typed SAN or UCI move on the free board. Returns true
    /// when the tree position changed.
    pub fn submit_typed(&mut self, game: &Game, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        let Some(mv) = game.parse_move_input(text) else {
            self.error = Some(format!(
                "Could not read the move '{text}'. Use SAN (Nf3) or UCI (g1f3)."
            ));
            return false;
        };
        let from = chess_core::move_from(mv);
        let to = chess_core::move_to(mv);
        if self.tree.select_or_play(mv).is_none() {
            return false;
        }
        self.board.last_move = from.zip(to);
        self.eval = None;
        self.probed_fen = None;
        self.error = None;
        self.typed_move.clear();
        true
    }
}

impl Default for FreeBoard {
    fn default() -> Self {
        Self {
            tree: chess_core::tree::AnalysisTree {
                start_fen: Game::new().fen(),
                nodes: Vec::new(),
                roots: Vec::new(),
                path: Vec::new(),
            },
            board: board::BoardState::default(),
            flip: false,
            eval: None,
            request: None,
            analysing: false,
            depth: 0,
            pending: Vec::new(),
            fen_input: String::new(),
            pgn_input: String::new(),
            typed_move: String::new(),
            notice: None,
            error: None,
            tab: 0,
            show_hint: true,
            show_best_line: false,
            tablebase_path: String::new(),
            tables: None,
            tablebase: None,
            tablebase_error: None,
            probed_fen: None,
            io_job: None,
        }
    }
}

/// What the endgame tables said, when a probe was possible.
pub struct TablebaseReport {
    pub pieces: usize,
    pub outcome: String,
    pub best: Option<(String, String)>,
    pub metric: Option<String>,
}

/// The profile's own games, mined for what was played from one position.
///
/// The explorer is deliberately local: its numbers are the player's results,
/// not an imported database, and it says so in the interface.
#[derive(Default)]
pub struct ExplorerState {
    /// PGNs loaded once per screen visit; the sample cannot change mid-pass.
    pub sample: Vec<String>,
    pub loaded: bool,
    /// The sample mined into a position index on a worker thread.
    pub index: Option<crate::learn::options::ExplorerIndex>,
    /// Background read of this profile's stored PGNs.
    pub sample_job: Option<Job<Result<Vec<String>, String>>>,
    pub building: Option<std::sync::mpsc::Receiver<crate::learn::options::ExplorerIndex>>,
    pub report: Option<crate::learn::options::ExplorerReport>,
    /// FEN the report belongs to, so a frame never re-walks the sample.
    pub fen: String,
    pub error: Option<String>,
}

/// Everything the review route remembers between frames.
pub struct ReviewScreen {
    pub games: Vec<GameSummary>,
    pub games_loaded: bool,
    pub selected: Option<i64>,
    pub view: Option<ReviewView>,
    pub run: Option<ReviewRun>,
    pub persisted_for: Option<i64>,
    pub pending: Option<i64>,
    pub tab: usize,
    pub ply: usize,
    pub focus: Option<usize>,
    pub flip: bool,
    pub board: board::BoardState,
    pub overlay_best: bool,
    /// B toggles the best-line strip under the board.
    pub show_best_line: bool,
    /// Space starts/stops a ~1 s/ply replay.
    pub autoplay: bool,
    pub autoplay_next: f64,
    pub error: Option<String>,
    pub retry: Option<RetryState>,
    pub batch: Option<BatchReview>,
    pub auto_selected: bool,
    pub explorer: ExplorerState,
    /// The settings panel and the config it edits, loaded on first open.
    pub show_settings: bool,
    pub config: Option<ReviewConfig>,
    pub config_job: Option<Job<Result<(i64, ReviewConfig), String>>>,
    pub config_error: Option<String>,
    pub config_saved: bool,
    pieces: PieceArt,
    pieces_rev: Option<u64>,
    pub free: FreeBoard,
    /// Worker jobs and loading state for every blocking operation.
    pub games_job: Option<Job<Result<GamesLoaded, String>>>,
    /// A reload was requested while `games_job` was still running (for
    /// example an import finished mid-read); once that result lands the list
    /// is marked unloaded again so the next frame reads the newer rows.
    pub games_reload_after_job: bool,
    pub unreviewed: Option<i64>,
    pub open_job: Option<Job<Result<OpenOutcome, String>>>,
    /// A ply requested by a deep link (from Insights). Applied once the stored
    /// view lands, clamped to what the review covers.
    pub jump_to_ply: Option<usize>,
    pub opening: bool,
    pub pending_job: Option<Job<Result<Box<ReviewRun>, String>>>,
    pub persist_job: Option<Job<Result<(), String>>>,
    pub persisting_for: Option<i64>,
    pub batch_job: Option<Job<Result<Vec<i64>, String>>>,
    pub paste_job: Option<Job<crate::shortcuts::PasteOutcome>>,
    /// Latest stored review per game id, loaded with the games page.
    pub game_reviews: std::collections::HashMap<i64, Option<StoredReview>>,
}

/// A page of stored games with each game's latest stored review.
pub struct GamesLoaded {
    pub rows: Vec<(GameSummary, Option<StoredReview>)>,
    pub unreviewed: i64,
}

/// What opening a stored game produced on the worker.
pub enum OpenOutcome {
    Stored(Box<ReviewView>),
    Run(Box<ReviewRun>),
}

/// What parsing FEN/PGN in the free board produced.
pub enum FreeParseResult {
    Pgn {
        tree: AnalysisTree,
        warnings: Vec<String>,
    },
    Fen {
        tree: AnalysisTree,
        fen: String,
    },
    Error(String),
}

impl Default for ReviewScreen {
    fn default() -> Self {
        Self {
            games: Vec::new(),
            games_loaded: false,
            selected: None,
            view: None,
            run: None,
            persisted_for: None,
            pending: None,
            tab: 0,
            ply: 0,
            focus: None,
            flip: false,
            board: board::BoardState::default(),
            overlay_best: false,
            show_best_line: false,
            autoplay: false,
            autoplay_next: 0.0,
            error: None,
            retry: None,
            batch: None,
            auto_selected: false,
            explorer: ExplorerState::default(),
            show_settings: false,
            config: None,
            config_job: None,
            config_error: None,
            config_saved: false,
            pieces: PieceArt::new(),
            pieces_rev: None,
            free: FreeBoard::default(),
            games_job: None,
            games_reload_after_job: false,
            unreviewed: None,
            open_job: None,
            jump_to_ply: None,
            opening: false,
            pending_job: None,
            persist_job: None,
            persisting_for: None,
            batch_job: None,
            paste_job: None,
            game_reviews: std::collections::HashMap::new(),
        }
    }
}

impl ReviewScreen {
    /// Read and parse the profile's review settings on a worker the first time
    /// the settings panel opens.
    fn ensure_config(&mut self, app: &mut App) {
        if self.config.is_some() || self.config_job.is_some() {
            return;
        }
        let profile = app.active_profile;
        let job = app.db_job(move |db| Ok((profile, ReviewConfig::load(db, profile))));
        self.config_job = Some(job);
        app.ctx.request_repaint();
    }

    pub fn refresh_games(&mut self, app: &mut App) {
        if self.games_job.is_some() {
            return;
        }
        let profile = app.active_profile;
        let job = app.db_job(move |db| {
            let games = db
                .all_game_ids(profile)
                .map_err(|e| format!("could not list stored games: {e}"))?;
            let mut rows = Vec::with_capacity(games.len());
            for game in games {
                let stored = db.latest_review(profile, game.id).ok().flatten();
                rows.push((game, stored));
            }
            let unreviewed = db.unreviewed_count(profile).unwrap_or_default();
            Ok(GamesLoaded { rows, unreviewed })
        });
        self.games_job = Some(job);
        app.ctx.request_repaint();
    }

    /// Mark the stored-games list stale (entering the route again, or an
    /// import finishing). An open game stays open; the picker and the explorer
    /// sample read the new rows on the next frame.
    pub fn invalidate_games(&mut self) {
        self.games_loaded = false;
        if self.games_job.is_some() {
            self.games_reload_after_job = true;
        }
        self.explorer.loaded = false;
        if self.selected.is_none() {
            self.auto_selected = false;
        }
    }

    /// Load the explorer's sample once, from this profile's own games.
    fn refresh_explorer(&mut self, app: &mut App) {
        if self.explorer.loaded || self.explorer.sample_job.is_some() {
            return;
        }
        // The sample is read once per screen visit; whether the read succeeds
        // or fails, it is not retried every frame.
        self.explorer.loaded = true;
        let profile = app.active_profile;
        let job = app.db_job(move |db| {
            db.recent_pgns(profile, 500)
                .map_err(|e| format!("could not read the games for the explorer: {e}"))
        });
        self.explorer.sample_job = Some(job);
        app.ctx.request_repaint();
    }

    /// Start building the explorer index from a freshly loaded sample.
    fn apply_explorer_sample(&mut self, result: Result<Vec<String>, String>) {
        match result {
            Ok(pgns) => {
                if pgns.is_empty() {
                    self.explorer.index = Some(crate::learn::options::ExplorerIndex::default());
                } else {
                    let sample = pgns.clone();
                    let (tx, rx) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(crate::learn::options::ExplorerIndex::build(&sample));
                    });
                    self.explorer.building = Some(rx);
                }
                self.explorer.sample = pgns;
            }
            Err(e) => self.explorer.error = Some(e),
        }
    }

    /// What the sample played from the position at `ply`.
    ///
    /// Answered once per position from the background-built index: the sample
    /// is fixed for the screen's life, and a new ply must never re-parse
    /// hundreds of PGNs on the UI thread.
    fn explorer_at(&mut self, ply: usize) {
        if let Some(rx) = &self.explorer.building {
            match rx.try_recv() {
                Ok(index) => {
                    self.explorer.index = Some(index);
                    self.explorer.building = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.explorer.building = None;
                    self.explorer.error =
                        Some("the opening explorer index could not be built".into());
                }
            }
        }
        let Some(fen) = self.view.as_ref().and_then(|v| v.fens.get(ply)).cloned() else {
            self.explorer.report = None;
            return;
        };
        if self.explorer.fen == fen && self.explorer.report.is_some() {
            return;
        }
        let Ok(game) = Game::from_fen(&fen) else {
            self.explorer.report = None;
            return;
        };
        let Some(index) = self.explorer.index.as_ref() else {
            self.explorer.report = None;
            return;
        };
        self.explorer.report = Some(index.report(game.hash()));
        self.explorer.fen = fen;
    }

    /// Stop everything engine-shaped this screen owns.
    pub fn leave(&mut self, app: &mut App) {
        self.autoplay = false;
        app.review_events.clear();
        if self.run.is_some() {
            app.engine.stop(EngineRole::Coach);
            self.run = None;
        }
        if let Some(retry) = self.retry.as_mut()
            && retry.request.take().is_some()
        {
            app.engine.stop(EngineRole::Coach);
        }
        if self.free.request.is_some() {
            app.engine.stop(EngineRole::Coach);
            self.free.request = None;
            self.free.analysing = false;
        }
        self.batch = None;
    }

    pub fn sync_pieces(&mut self, app: &App) {
        board::sync_pieces(&mut self.pieces, &mut self.pieces_rev, app);
    }

    /// Open one stored game off the UI thread: a full pass is read back,
    /// anything else is parsed and prepared as a review run.
    pub fn open_game(&mut self, app: &mut App, id: i64) {
        self.open_inner(app, id, None);
    }

    /// Open a stored game at a specific ply, as an insights link does. The
    /// target is clamped to the game's last ply when the review lands.
    pub fn open_at(&mut self, app: &mut App, id: i64, ply: usize) {
        self.open_inner(app, id, Some(ply));
    }

    fn open_inner(&mut self, app: &mut App, id: i64, target_ply: Option<usize>) {
        app.review_events.clear();
        self.selected = Some(id);
        self.view = None;
        self.run = None;
        self.retry = None;
        self.pending = None;
        self.pending_job = None;
        self.ply = 0;
        self.focus = None;
        self.error = None;
        self.overlay_best = false;
        self.show_best_line = false;
        self.autoplay = false;
        self.autoplay_next = 0.0;
        self.jump_to_ply = target_ply;
        let profile = app.active_profile;
        let job = app.db_job(move |db| {
            let pgn = match db.game_pgn(profile, id) {
                Ok(Some(pgn)) => pgn,
                Ok(None) => return Err("that game is not in this profile".into()),
                Err(e) => return Err(format!("could not read the game: {e}")),
            };
            // A completed pass is a read, not a recalculation.
            match db.latest_review(profile, id) {
                Ok(Some(stored)) if stored.accuracy_white.is_some() => {
                    let rows = db.review_moves(profile, stored.id).unwrap_or_default();
                    return ReviewView::from_stored(&pgn, &stored, &rows)
                        .map(|view| OpenOutcome::Stored(Box::new(view)))
                        .map_err(|e| format!("stored review unreadable: {e}"));
                }
                Ok(_) => {}
                Err(e) => return Err(format!("could not read the stored review: {e}")),
            }
            // Nothing complete yet: parse it and start a full pass.
            let config = ReviewConfig::load(db, profile);
            ReviewRun::from_pgn(id, &pgn, config).map(|run| OpenOutcome::Run(Box::new(run)))
        });
        self.open_job = Some(job);
        self.opening = true;
        app.ctx.request_repaint();
    }

    fn apply_open(&mut self, app: &mut App, result: Result<OpenOutcome, String>) {
        self.opening = false;
        match result {
            Ok(OpenOutcome::Stored(view)) => {
                let last = view.last_ply();
                self.settle_ply(last);
                self.view = Some(*view);
            }
            Ok(OpenOutcome::Run(run)) => match app.engine.engine_info().cloned() {
                Some(info) => {
                    let mut run = *run;
                    run.attach_engine(info);
                    app.engine.stop(EngineRole::Coach);
                    app.engine.new_game(EngineRole::Coach);
                    self.persisted_for = None;
                    self.run = Some(run);
                }
                None => {
                    self.pending = Some(run.game_id);
                    self.error = None;
                }
            },
            Err(e) => {
                tracing::warn!("could not open the review: {e}");
                self.error = Some(e);
            }
        }
    }

    fn start_pending(&mut self, app: &mut App) {
        let Some(id) = self.pending else {
            return;
        };
        if self.pending_job.is_some() {
            return;
        }
        if app.engine.engine_info().is_none() {
            return;
        }
        self.pending = None;
        let profile = app.active_profile;
        let job = app.db_job(move |db| {
            let pgn = match db.game_pgn(profile, id) {
                Ok(Some(pgn)) => pgn,
                Ok(None) => return Err("the queued game disappeared".into()),
                Err(e) => return Err(format!("could not read the game: {e}")),
            };
            let config = ReviewConfig::load(db, profile);
            ReviewRun::from_pgn(id, &pgn, config).map(Box::new)
        });
        self.pending_job = Some(job);
        app.ctx.request_repaint();
    }

    /// Pump every background job once and apply any finished result. Loops so
    /// a chain such as persist -> batch advance -> open finishes in one pass
    /// when the in-memory test fallback returns ready jobs.
    pub fn poll_io(&mut self, app: &mut App) {
        loop {
            let mut progressed = false;
            if let Some(job) = self.config_job.as_mut()
                && let Some(result) = job.poll()
            {
                self.config_job = None;
                match result {
                    Ok((profile, config)) if profile == app.active_profile => {
                        self.config = Some(config);
                        self.config_error = None;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        self.config_error = Some(format!("could not load the settings: {e}"));
                    }
                }
                progressed = true;
            }
            if let Some(job) = self.games_job.as_mut()
                && let Some(result) = job.poll()
            {
                self.games_job = None;
                let reload_again = std::mem::take(&mut self.games_reload_after_job);
                self.games_loaded = !reload_again;
                match result {
                    Ok(loaded) => {
                        self.games = loaded.rows.iter().map(|(g, _)| g.clone()).collect();
                        self.game_reviews =
                            loaded.rows.iter().map(|(g, s)| (g.id, s.clone())).collect();
                        self.unreviewed = Some(loaded.unreviewed);
                        self.error = None;
                    }
                    Err(e) => self.error = Some(e),
                }
                progressed = true;
            }
            if let Some(job) = self.explorer.sample_job.as_mut()
                && let Some(result) = job.poll()
            {
                self.explorer.sample_job = None;
                self.apply_explorer_sample(result);
                progressed = true;
            }
            if let Some(job) = self.open_job.as_mut()
                && let Some(result) = job.poll()
            {
                self.open_job = None;
                self.apply_open(app, result);
                progressed = true;
            }
            if let Some(job) = self.pending_job.as_mut()
                && let Some(result) = job.poll()
            {
                self.pending_job = None;
                match result {
                    Ok(mut run) => {
                        if let Some(info) = app.engine.engine_info().cloned() {
                            run.attach_engine(info);
                            app.engine.stop(EngineRole::Coach);
                            app.engine.new_game(EngineRole::Coach);
                            self.persisted_for = None;
                            self.run = Some(*run);
                        }
                    }
                    Err(e) => self.error = Some(e),
                }
                progressed = true;
            }
            if let Some(job) = self.persist_job.as_mut()
                && let Some(result) = job.poll()
            {
                self.persist_job = None;
                let game_id = self.persisting_for.take();
                match result {
                    Ok(()) => {
                        if let Some(id) = game_id {
                            self.persisted_for = Some(id);
                        }
                        // A new review may change the player profile and path.
                        app.schedule_profile_recompute(false);
                        self.batch_advance(app, true);
                        self.games_loaded = false;
                    }
                    Err(e) => {
                        self.error = Some(format!("could not save the review: {e}"));
                        self.batch_advance(app, true);
                    }
                }
                progressed = true;
            }
            if let Some(job) = self.batch_job.as_mut()
                && let Some(result) = job.poll()
            {
                self.batch_job = None;
                match result {
                    Ok(ids) if !ids.is_empty() => {
                        let batch = BatchReview::new(ids);
                        let first = batch.current_game();
                        self.batch = Some(batch);
                        if let Some(id) = first {
                            self.open_game(app, id);
                        }
                    }
                    Ok(_) => {
                        self.error = Some("every stored game already has a full review".into());
                    }
                    Err(e) => self.error = Some(e),
                }
                progressed = true;
            }
            if let Some(job) = self.free.io_job.as_mut()
                && let Some(result) = job.poll()
            {
                self.free.io_job = None;
                self.apply_free_parse(result);
                progressed = true;
            }
            if let Some(job) = self.paste_job.as_mut()
                && let Some(outcome) = job.poll()
            {
                self.paste_job = None;
                let navigate = self.apply_paste(outcome);
                if navigate {
                    let ctx = app.ctx.clone();
                    app.navigate(Route::GameReview, &ctx);
                }
                progressed = true;
            }
            if !progressed {
                break;
            }
        }
    }

    fn apply_free_parse(&mut self, result: FreeParseResult) {
        match result {
            FreeParseResult::Pgn { tree, warnings } => {
                self.free.tree = tree;
                self.free.eval = None;
                self.free.probed_fen = None;
                self.free.notice = Some(if warnings.is_empty() {
                    "PGN imported.".to_string()
                } else {
                    format!(
                        "PGN imported with {} note(s): {}",
                        warnings.len(),
                        warnings.join(" · ")
                    )
                });
                self.free.error = None;
                self.free.board.clear();
            }
            FreeParseResult::Fen { tree, fen } => {
                self.free.tree = tree;
                self.free.eval = None;
                self.free.probed_fen = None;
                self.free.fen_input = fen;
                self.free.notice = Some("Position loaded from FEN.".into());
                self.free.error = None;
                self.free.board.clear();
            }
            FreeParseResult::Error(message) => self.free.error = Some(message),
        }
    }

    pub(crate) fn apply_paste(&mut self, outcome: crate::shortcuts::PasteOutcome) -> bool {
        match outcome {
            crate::shortcuts::PasteOutcome::Pgn { tree, warnings } => {
                self.free.tree = tree;
                self.free.eval = None;
                self.free.probed_fen = None;
                self.free.notice = Some(if warnings.is_empty() {
                    "PGN pasted and loaded.".to_string()
                } else {
                    format!(
                        "PGN pasted with {} note(s): {}",
                        warnings.len(),
                        warnings.join(" · ")
                    )
                });
                self.free.error = None;
                self.free.board.clear();
                self.tab = 1;
                true
            }
            crate::shortcuts::PasteOutcome::Fen { tree, fen } => {
                self.free.tree = tree;
                self.free.eval = None;
                self.free.probed_fen = None;
                self.free.fen_input = fen;
                self.free.notice = Some("FEN pasted and loaded.".into());
                self.free.error = None;
                self.free.board.clear();
                self.tab = 1;
                true
            }
            crate::shortcuts::PasteOutcome::Error { message, navigate } => {
                self.free.error = Some(message);
                navigate
            }
        }
    }

    /// Drain engine events, advance the pass, persist it and drive retries.
    pub fn pump(&mut self, app: &mut App) {
        let events = std::mem::take(&mut app.review_events);

        if let Some(retry) = self.retry.as_mut() {
            for event in &events {
                match event {
                    EngineEvent::Info {
                        role: EngineRole::Coach,
                        id,
                        info,
                    } if Some(*id) == retry.request => {
                        retry.last = Some(info.clone());
                    }
                    EngineEvent::BestMove {
                        role: EngineRole::Coach,
                        id,
                        ..
                    } if Some(*id) == retry.request => {
                        retry.request = None;
                        if let (Some(view), Some(info)) = (self.view.as_ref(), retry.last.clone())
                            && let Some(result) = judge_attempt(view, retry, &info)
                        {
                            retry.result = Some(result);
                        }
                    }
                    EngineEvent::Crashed {
                        role: EngineRole::Coach,
                        message,
                    }
                    | EngineEvent::Failed {
                        role: EngineRole::Coach,
                        message,
                    } if retry.request.is_some() => {
                        retry.request = None;
                        retry.error = Some(message.clone());
                    }
                    _ => {}
                }
            }
        }

        let mut issue_request = false;
        let mut persist = false;
        let mut failed: Option<String> = None;
        if let Some(run) = self.run.as_mut() {
            for event in &events {
                match event {
                    EngineEvent::Info {
                        role: EngineRole::Coach,
                        id,
                        info,
                    } => {
                        run.feed(*id, info);
                    }
                    EngineEvent::BestMove {
                        role: EngineRole::Coach,
                        id,
                        ..
                    } => {
                        if run.request_id() == Some(*id) {
                            run.finished(*id);
                            issue_request = true;
                        }
                    }
                    EngineEvent::Cancelled {
                        role: EngineRole::Coach,
                        id,
                    } if run.request_id() == Some(*id) => run.cancel(),
                    EngineEvent::Crashed {
                        role: EngineRole::Coach,
                        message,
                    }
                    | EngineEvent::Failed {
                        role: EngineRole::Coach,
                        message,
                    } if run.is_waiting() => failed = Some(message.clone()),
                    _ => {}
                }
            }
            if let Some(message) = failed {
                run.fail(message);
            }
            // A game that ended in mate or stalemate leaves a final position
            // the engine cannot search, so the rules grade it instead.
            run.settle_decided();
            if run.state == RunState::Done && run.outcome.is_some() {
                persist = true;
            }
        }

        if issue_request
            && let Some(run) = self.run.as_mut()
            && let Some(request) = run.next_request()
        {
            match app.engine.analyze(EngineRole::Coach, request) {
                Some(id) => run.began(id),
                None => run.fail("the coach engine is not available"),
            }
        }

        // A run built before the handshake waited; start it now.
        self.start_pending(app);

        // The free board's own search, when no pass owns the coach slot.
        self.pump_free(&events);

        // Kick the first search of a freshly opened pass.
        if let Some(run) = self.run.as_mut() {
            run.settle_decided();
            if run.state == RunState::Ready
                && !run.is_waiting()
                && run.next_request().is_some()
                && let Some(request) = run.next_request()
            {
                match app.engine.analyze(EngineRole::Coach, request) {
                    Some(id) => run.began(id),
                    None => run.fail("the coach engine is not available"),
                }
            }
        }

        if persist {
            self.finish_pass(app);
        }

        // A failed pass still moves a batch on, with the reason recorded.
        if let Some(run) = self.run.as_ref()
            && matches!(run.state, RunState::Failed | RunState::Cancelled)
        {
            if let Some(message) = run.error.clone() {
                self.error = Some(message);
            }
            self.batch_advance(app, false);
        }
    }

    /// Persist a finished pass off the UI thread, then show it and move a
    /// batch on when the write lands.
    fn finish_pass(&mut self, app: &mut App) {
        if self.persist_job.is_some() {
            return;
        }
        let Some(run) = self.run.as_ref() else {
            return;
        };
        let Some(outcome) = run.outcome.clone() else {
            return;
        };
        if self.persisted_for == Some(outcome.game_id) {
            return;
        }
        let view = ReviewView::from_outcome(&outcome);
        let profile = app.active_profile;
        let game_id = outcome.game_id;
        let job = app.db_job(move |db| {
            outcome
                .persist(db, profile)
                .map(|_| ())
                .map_err(|e| e.to_string())
        });
        self.persisting_for = Some(game_id);
        self.persist_job = Some(job);
        let last = view.last_ply();
        self.settle_ply(last);
        self.view = Some(view);
        self.run = None;
        app.ctx.request_repaint();
    }

    /// Put the board on the deep-link ply when one was requested, otherwise on
    /// the pass's last ply. A jump also clears the manual board and autoplay.
    fn settle_ply(&mut self, last: usize) {
        match self.jump_to_ply.take() {
            Some(target) => {
                self.ply = target.min(last);
                self.autoplay = false;
                self.autoplay_next = 0.0;
                self.board.clear();
            }
            None => self.ply = last,
        }
    }

    fn batch_advance(&mut self, app: &mut App, success: bool) {
        let Some(batch) = self.batch.as_mut() else {
            return;
        };
        if !success {
            batch.errors.push(
                self.error
                    .clone()
                    .unwrap_or_else(|| "the pass failed".into()),
            );
        }
        batch.advance();
        if batch.is_finished() {
            self.batch = None;
        } else if let Some(next) = batch.current_game() {
            self.open_game(app, next);
        }
    }

    pub fn batch_start(&mut self, app: &mut App) {
        if self.batch_job.is_some() {
            return;
        }
        let profile = app.active_profile;
        let job = app.db_job(move |db| {
            db.unreviewed_game_ids(profile, 40)
                .map_err(|e| format!("could not read the review queue: {e}"))
        });
        self.batch_job = Some(job);
        app.ctx.request_repaint();
    }

    /// Point the review board at `ply`, clamped to what the pass covers.
    /// Manual navigation stops autoplay.
    pub fn goto(&mut self, ply: usize) {
        let last = self.view.as_ref().map(ReviewView::last_ply).unwrap_or(0);
        self.ply = ply.min(last);
        self.autoplay = false;
        self.board.clear();
    }

    /// Space: start or stop the replay. Starting from the last ply rewinds.
    pub fn toggle_autoplay(&mut self, now: f64) {
        if self.autoplay {
            self.autoplay = false;
            return;
        }
        if self.tab != 0 || self.retry.is_some() {
            return;
        }
        let Some(view) = self.view.as_ref() else {
            return;
        };
        if view.last_ply() == 0 {
            return;
        }
        if self.ply >= view.last_ply() {
            self.ply = 0;
            self.board.clear();
        }
        self.autoplay = true;
        self.autoplay_next = now + AUTOPLAY_PERIOD;
    }

    /// Advance one ply when the ~1 s timer is due. Returns true while running.
    pub fn advance_autoplay(&mut self, now: f64) {
        if !self.autoplay {
            return;
        }
        if self.tab != 0 || self.retry.is_some() {
            self.autoplay = false;
            return;
        }
        let Some(last) = self.view.as_ref().map(ReviewView::last_ply) else {
            self.autoplay = false;
            return;
        };
        if self.ply >= last {
            self.autoplay = false;
            return;
        }
        if now >= self.autoplay_next {
            self.ply = (self.ply + 1).min(last);
            self.board.clear();
            self.autoplay_next = now + AUTOPLAY_PERIOD;
            if self.ply >= last {
                self.autoplay = false;
            }
        }
    }

    /// Shift+Left/Right: step to the previous or next key moment position.
    pub fn key_moment_step(&mut self, dir: isize) {
        let Some(view) = self.view.as_ref() else {
            return;
        };
        let moments = view.key_moments();
        let Some((target_ply, move_ply)) = key_moment_target(&moments, self.ply, dir) else {
            return;
        };
        self.focus = Some(move_ply);
        self.goto(target_ply);
    }

    /// R: restart an active retry, or retry the nearest problem move at or
    /// before the current ply (falling back to the first problem ahead).
    pub fn shortcut_retry(&mut self, app: &mut App) {
        self.autoplay = false;
        if let Some(retry) = self.retry.as_mut() {
            retry.game = Game::from_fen(&retry.fen).unwrap_or_else(|_| Game::new());
            retry.attempt = None;
            retry.attempt_san = None;
            retry.last = None;
            retry.result = None;
            retry.error = None;
            retry.request = None;
            self.board.clear();
            app.engine.stop(EngineRole::Coach);
            return;
        }
        let Some(view) = self.view.as_ref() else {
            return;
        };
        let index = nearest_problem_index(view, self.ply);
        let Some(index) = index else {
            return;
        };
        let Some(retry) = RetryState::new(view, index) else {
            return;
        };
        let ply = view.moves[index].ply;
        self.retry = Some(retry);
        self.goto(ply);
        app.engine.stop(EngineRole::Coach);
        app.engine.new_game(EngineRole::Coach);
    }

    /// A: open the current reviewed position on the analysis board.
    pub fn shortcut_analysis_here(&mut self, app: &mut App) {
        self.autoplay = false;
        let Some(view) = self.view.as_ref() else {
            return;
        };
        let game = view.position_at(self.ply);
        let ply = self.ply;
        self.retry = None;
        self.free.tree = AnalysisTree::from_game(&game);
        self.free.tree.goto_end();
        self.free.eval = None;
        self.free.probed_fen = None;
        self.free.notice = Some(format!(
            "Analysis board at move {ply} of the reviewed game. {} move(s) loaded.",
            game.entries().len()
        ));
        self.free.error = None;
        self.free.board.clear();
        self.tab = 1;
        let _ = app;
    }

    /// Keyboard/tree navigation on the free analysis board.
    pub fn free_step(&mut self, app: &mut App, step: FreeStep) -> bool {
        let changed = match step {
            FreeStep::Back => self.free.tree.back(),
            FreeStep::Forward => self.free.tree.forward(),
            FreeStep::Start => {
                if self.free.tree.is_at_start() {
                    false
                } else {
                    self.free.tree.goto_start();
                    true
                }
            }
            FreeStep::End => {
                let mainline = self.free.tree.mainline_path();
                if self.free.tree.path == mainline {
                    false
                } else {
                    self.free.tree.path = mainline;
                    true
                }
            }
            FreeStep::PrevVariation => self.free.tree.step_sibling(-1),
            FreeStep::NextVariation => self.free.tree.step_sibling(1),
            FreeStep::Delete => self.free.tree.delete_current(),
        };
        if changed {
            self.free.eval = None;
            self.free.probed_fen = None;
            self.free.notice = None;
            self.free.board.clear();
            let busy =
                self.run.is_some() || self.retry.as_ref().is_some_and(|r| r.request.is_some());
            if !busy {
                self.free_analyze(app);
            }
        }
        changed
    }

    fn board_overlay(&self) -> board::BoardOverlay {
        let mut overlay = board::BoardOverlay::default();
        let Some(view) = self.view.as_ref() else {
            return overlay;
        };
        if self.overlay_best
            && let Some(uci) = view.best_uci_at(self.ply)
            && let Ok(position) = Game::from_fen(&view.fens[self.ply.min(view.fens.len() - 1)])
            && let Some(mv) = chess_core::parse_uci(position.position(), uci)
            && let (Some(from), Some(to)) = (chess_core::move_from(mv), chess_core::move_to(mv))
        {
            overlay.arrow = Some((from, to));
        }
        if let Some(index) = self.focus
            && let Some(mv) = view.moves.get(index)
            && let Some(class) = mv.class
            && let Ok(position) = Game::from_fen(&view.fens[mv.ply.min(view.fens.len() - 1)])
            && let Some(m) = chess_core::parse_uci(position.position(), &mv.uci)
            && let Some(to) = chess_core::move_to(m)
        {
            overlay.marks.push(board::BoardMark {
                from: chess_core::move_from(m),
                to,
                class,
            });
        }
        overlay
    }

    /// Drain the free board's search results.
    fn pump_free(&mut self, events: &[EngineEvent]) {
        let Some(id) = self.free.request else {
            return;
        };
        let mut finished = false;
        let mut depth = self.free.depth;
        for event in events {
            match event {
                EngineEvent::Info {
                    role: EngineRole::Coach,
                    id: eid,
                    info,
                } if *eid == id => {
                    if let Some(score) = info.score {
                        let slot = info.multipv.saturating_sub(1) as usize;
                        if slot < 5 && !info.pv.is_empty() {
                            if self.free.pending.len() <= slot {
                                self.free.pending.resize(slot + 1, None);
                            }
                            self.free.pending[slot] = Some(review::Line {
                                uci: info.pv[0].clone(),
                                score,
                                pv: info.pv.clone(),
                            });
                        }
                        depth = depth.max(info.depth);
                    }
                }
                EngineEvent::BestMove {
                    role: EngineRole::Coach,
                    id: eid,
                    ..
                } if *eid == id => finished = true,
                EngineEvent::Cancelled {
                    role: EngineRole::Coach,
                    id: eid,
                } if *eid == id => finished = true,
                EngineEvent::Crashed {
                    role: EngineRole::Coach,
                    message,
                }
                | EngineEvent::Failed {
                    role: EngineRole::Coach,
                    message,
                } => {
                    self.free.request = None;
                    self.free.analysing = false;
                    self.free.error = Some(message.clone());
                }
                _ => {}
            }
        }
        self.free.depth = depth;
        if finished {
            let lines: Vec<review::Line> = self.free.pending.drain(..).flatten().collect();
            if !lines.is_empty() {
                self.free.eval = Some(PositionEval {
                    ply: 0,
                    lines,
                    depth,
                });
            }
            self.free.request = None;
            self.free.analysing = false;
        }
    }

    /// Ask the coach engine about the free board's current position.
    fn free_analyze(&mut self, app: &mut App) {
        self.free.eval = None;
        self.free.pending.clear();
        self.free.depth = 0;
        self.free.request = None;
        self.free.analysing = true;
        let fen = self.free.tree.current_fen();
        let moves = self
            .free
            .tree
            .path
            .iter()
            .map(|&i| self.free.tree.nodes[i].uci.clone())
            .collect::<Vec<_>>();
        let mut request = AnalyzeRequest::new(0, fen);
        request.moves = moves;
        request.multipv = Some(3);
        request.movetime_ms = Some(700);
        match app.engine.analyze(EngineRole::Coach, request) {
            Some(id) => self.free.request = Some(id),
            None => {
                self.free.analysing = false;
                self.free.error = Some("the coach engine is not available".into());
            }
        }
    }

    /// Load Syzygy tables from a directory. Optional by design: the free board
    /// works without them and says so when they are absent or incomplete.
    fn tablebase_load(&mut self) {
        let path = self.free.tablebase_path.trim().to_string();
        if path.is_empty() {
            self.free.tablebase_error =
                Some("Enter the directory that holds the .rtbw tables.".into());
            return;
        }
        let mut tables = shakmaty_syzygy::Tablebase::<shakmaty::Chess>::new();
        match tables.add_directory(&path) {
            Ok(0) => {
                self.free.tables = None;
                self.free.tablebase = None;
                self.free.probed_fen = None;
                self.free.tablebase_error =
                    Some("No Syzygy table files were found in that directory.".into());
            }
            Ok(count) => {
                self.free.tables = Some(tables);
                self.free.tablebase_error = None;
                self.free.probed_fen = None;
                self.free.notice = Some(format!("Loaded {count} Syzygy table(s)."));
                self.tablebase_probe();
            }
            Err(e) => {
                self.free.tables = None;
                self.free.tablebase_error = Some(format!("Could not read {path}: {e}"));
            }
        }
    }

    /// Probe the current position. The report is from the side to move's view.
    fn tablebase_probe(&mut self) {
        let Some(tables) = self.free.tables.as_ref() else {
            return;
        };
        let position = self.free.tree.current_position();
        let pieces = position.board().occupied().count();
        self.free.probed_fen = Some(self.free.tree.current_fen());
        match tables.probe_wdl_after_zeroing(&position) {
            Ok(wdl) => {
                let outcome = match wdl {
                    shakmaty_syzygy::Wdl::Win => "win",
                    shakmaty_syzygy::Wdl::CursedWin => "win, but the 50-move rule can save a draw",
                    shakmaty_syzygy::Wdl::Draw => "draw",
                    shakmaty_syzygy::Wdl::BlessedLoss => "loss, but 50 moves can save a draw",
                    shakmaty_syzygy::Wdl::Loss => "loss",
                };
                let mut report = TablebaseReport {
                    pieces,
                    outcome: outcome.to_string(),
                    best: None,
                    metric: None,
                };
                if let Ok(Some((mv, dtz))) = tables.best_move(&position) {
                    report.best = Some((san_of(&position, mv), chess_core::move_to_uci(mv)));
                    report.metric = Some(match dtz {
                        shakmaty_syzygy::MaybeRounded::Precise(d) => format!("DTZ {}", d.0),
                        shakmaty_syzygy::MaybeRounded::Rounded(d) => format!("DTZ ≈{}", d.0),
                    });
                }
                self.free.tablebase = Some(report);
                self.free.tablebase_error = None;
            }
            Err(e) => {
                self.free.tablebase = None;
                self.free.tablebase_error = Some(format!(
                    "The {pieces}-piece position is not covered by the loaded tables: {e}"
                ));
            }
        }
    }
}

/// Grade a retry attempt against the evaluation the pass already stored.
fn judge_attempt(view: &ReviewView, retry: &RetryState, info: &SearchInfo) -> Option<RetryResult> {
    let score = info.score?;
    let graded = view.moves.get(retry.index)?;
    let attempt_uci = retry.attempt.clone()?;
    let before = view.position_at(graded.ply);
    let mv = chess_core::parse_uci(before.position(), &attempt_uci)?;
    let legal_moves = before.position().legal_moves().len();
    let is_capture = review::is_capture(mv);
    let prev_to = graded
        .ply
        .checked_sub(1)
        .and_then(|p| view.moves.iter().find(|m| m.ply == p))
        .and_then(|m| chess_core::parse_uci(view.position_at(m.ply).position(), &m.uci))
        .and_then(chess_core::move_to);
    let is_recapture = is_capture && chess_core::move_to(mv).is_some_and(|to| Some(to) == prev_to);
    let played_pv = if info.pv.is_empty() {
        None
    } else {
        let mut pv = Vec::with_capacity(info.pv.len() + 1);
        pv.push(attempt_uci.clone());
        pv.extend(info.pv.iter().cloned());
        Some(pv)
    };
    let (judgement, class) = review::classify_move(
        ClassificationInput {
            position: before.position(),
            mv,
            played_uci: &attempt_uci,
            best_uci: graded.best_uci.clone(),
            alternatives: graded.alternatives.clone(),
            before: graded.cp_before.map(Score::Cp),
            after: Some(score),
            in_book: false,
            legal_moves,
            is_recapture,
            prev_loss: None,
            time_pressure: false,
            ply: graded.ply,
            played_pv: played_pv.as_deref(),
        },
        &view.thresholds,
        &Rules::load_default(),
    )?;
    let loss = judgement.loss().unwrap_or(0.0);
    let note = review::commentary::note(before.position(), mv, &judgement, class);
    let paragraphs = note
        .map(|n| n.paragraphs())
        .unwrap_or_else(|| vec![format!("{} scored {:.1}% accuracy.", graded.san, 0.0)]);
    Some(RetryResult {
        class,
        loss,
        better_san: graded.best_san.clone(),
        paragraphs,
    })
}

/// Position after the previous/next key moment relative to `ply`.
/// Returns `(position_ply, move_ply)`; the move ply doubles as `focus`.
fn key_moment_target(moments: &[usize], ply: usize, dir: isize) -> Option<(usize, usize)> {
    if dir >= 0 {
        moments
            .iter()
            .copied()
            .find(|m| *m + 1 > ply)
            .map(|m| (m + 1, m))
    } else {
        moments
            .iter()
            .copied()
            .rev()
            .find(|m| *m + 1 < ply)
            .map(|m| (m + 1, m))
    }
}

/// The nearest problem move at or before `ply`, falling back to the first
/// problem ahead. Returns an index into `view.moves`.
fn nearest_problem_index(view: &ReviewView, ply: usize) -> Option<usize> {
    let mut ahead: Option<usize> = None;
    for (index, mv) in view.moves.iter().enumerate() {
        if !mv.class.is_some_and(Classification::is_problem) {
            continue;
        }
        if mv.ply < ply {
            ahead = Some(index);
        } else {
            return Some(ahead.unwrap_or(index));
        }
    }
    ahead
}

pub fn draw(app: &mut App, ui: &mut egui::Ui, queue: bool) {
    let _span = tracing::trace_span!("review_screen").entered();
    let theme = app.theme().clone();
    let locale = app.locale;
    let mut screen = app.review.take().unwrap_or_default();
    screen.sync_pieces(app);
    screen.poll_io(app);

    if !screen.games_loaded && screen.games_job.is_none() {
        screen.refresh_games(app);
    }

    // The latest game is what "Game Review" means; the queue lists instead.
    // Wait for the stored-games page before auto-selecting: the first frame
    // has an empty list while the worker loads it.
    if !queue && !screen.auto_selected && screen.games_loaded && screen.selected.is_none() {
        screen.auto_selected = true;
        if let Some(first) = screen.games.first().map(|g| g.id) {
            screen.open_game(app, first);
        }
    }

    screen.pump(app);
    let now = ui.input(|i| i.time);
    screen.advance_autoplay(now);
    screen.refresh_explorer(app);
    screen.explorer_at(screen.ply);
    if screen.explorer.building.is_some() {
        ui.ctx().request_repaint_after(Duration::from_millis(30));
    }

    let title = if queue { "Review Queue" } else { "Game Review" };
    let subtitle = match (&screen.view, &screen.run) {
        (Some(view), _) => {
            let mut detail = format!("{} · {} · {}", view.title, view.result, view.engine_label);
            if let Some(opening) = &view.opening {
                match &view.eco {
                    Some(eco) => detail = format!("{detail} · {eco} {opening}"),
                    None => detail = format!("{detail} · {opening}"),
                }
            }
            if let Some(depth) = view.depth {
                detail = format!("{detail} · depth {depth}");
            }
            if view.stored {
                detail = format!("{detail} · stored pass");
            }
            detail
        }
        (None, Some(run)) => {
            let percent = (run.progress() * 100.0).round() as u32;
            format!(
                "{} · {} position {} of {} · {percent}%",
                run.title,
                locale.pick("analysing", "analyzing"),
                run.next.min(run.positions()),
                run.positions()
            )
        }
        (None, None) => {
            "Local Stockfish analysis, accuracy and classifications for any stored game.".into()
        }
    };

    let mut open_latest: Option<i64> = None;
    let mut batch_start = false;
    let mut batch_cancel = false;
    let mut settings_toggle = false;
    let mut tab = screen.tab;
    page_header(ui, &theme, title, &subtitle, |ui| {
        widgets::segmented(
            ui,
            &theme,
            ui.scope_id().with("review-tabs"),
            &["Review", "Free board"],
            &mut tab,
        );
        ui.add_space(6.0);
        if let Some(batch) = &screen.batch {
            let pill = batch.label(screen.run.as_ref().map(ReviewRun::progress));
            widgets::chip(ui, &theme, &pill, theme.text_dim.c());
            if widgets::button(ui, &theme, "Stop", widgets::ButtonKind::Ghost).clicked() {
                batch_cancel = true;
            }
        } else {
            let unreviewed = screen.unreviewed.unwrap_or_default();
            if unreviewed > 0
                && widgets::button(
                    ui,
                    &theme,
                    &format!("Review all {unreviewed}"),
                    widgets::ButtonKind::Primary,
                )
                .clicked()
            {
                batch_start = true;
            }
        }
        if screen.selected.is_some()
            && widgets::button(ui, &theme, "Games", widgets::ButtonKind::Ghost).clicked()
        {
            open_latest = Some(-1);
        }
        if tab == 0 && widgets::button(ui, &theme, "Settings", widgets::ButtonKind::Ghost).clicked()
        {
            settings_toggle = true;
        }
    });

    if settings_toggle {
        screen.show_settings = !screen.show_settings;
    }
    if screen.show_settings && tab == 0 {
        screen.ensure_config(app);
        settings_card(app, ui, &theme, &mut screen);
        ui.add_space(widgets::GAP);
    }

    if tab != screen.tab {
        screen.tab = tab;
        screen.retry = None;
        screen.board.clear();
    }
    if batch_cancel {
        if let Some(run) = screen.run.as_mut() {
            run.cancel();
        }
        app.engine.stop(EngineRole::Coach);
        screen.run = None;
        screen.batch = None;
    }
    if batch_start {
        screen.batch_start(app);
    }
    if open_latest == Some(-1) {
        screen.selected = None;
        screen.view = None;
        screen.run = None;
        screen.open_job = None;
        screen.opening = false;
        screen.retry = None;
        screen.pending = None;
        screen.tab = 0;
    }

    if let Some(err) = &screen.error {
        ui.add_space(6.0);
        widgets::card(ui, &theme, 10.0, |ui| {
            ui.label(
                RichText::new(err)
                    .font(FontId::proportional(11.5))
                    .color(theme.bad.c()),
            );
        });
    }

    if screen.tab == 0 {
        if screen.selected.is_some()
            && screen.view.is_none()
            && screen.run.is_none()
            && screen.pending.is_none()
            && (screen.opening || screen.open_job.is_some() || screen.persist_job.is_some())
        {
            widgets::card(ui, &theme, 18.0, |ui| {
                ui.label(
                    RichText::new(if screen.persist_job.is_some() {
                        "Saving review…"
                    } else {
                        "Loading game…"
                    })
                    .font(fonts::heading(15.0))
                    .color(theme.text.c()),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Reading the stored game and analysis in the background.")
                        .font(FontId::proportional(12.0))
                        .color(theme.text_dim.c()),
                );
            });
            ui.ctx().request_repaint_after(Duration::from_millis(30));
        } else if screen.selected.is_none()
            || (screen.view.is_none() && screen.run.is_none() && screen.pending.is_none())
        {
            game_list(app, ui, &theme, &mut screen);
        } else {
            review_body(app, ui, &theme, &mut screen);
        }
    } else {
        free_board(app, ui, &theme, &mut screen);
    }

    for _ in 0..4 {
        screen.poll_io(app);
    }
    if screen.autoplay {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    } else if screen.run.is_some() || screen.retry.as_ref().is_some_and(|r| r.request.is_some()) {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    } else if screen.games_job.is_some()
        || screen.open_job.is_some()
        || screen.pending_job.is_some()
        || screen.persist_job.is_some()
        || screen.batch_job.is_some()
        || screen.explorer.sample_job.is_some()
        || screen.free.io_job.is_some()
        || screen.paste_job.is_some()
    {
        ui.ctx().request_repaint_after(Duration::from_millis(30));
    }
    app.review = Some(screen);
}

/// The picker and queue: every stored game, with its real review state.
fn game_list(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    screen: &mut ReviewScreen,
) {
    let _span = tracing::trace_span!("review_game_list").entered();
    let mut open = None;
    if !screen.games_loaded || screen.games_job.is_some() {
        widgets::card(ui, theme, 18.0, |ui| {
            ui.label(
                RichText::new("Loading stored games…")
                    .font(fonts::heading(15.0))
                    .color(theme.text.c()),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Reading your games and their stored reviews in the background.")
                    .font(FontId::proportional(12.0))
                    .color(theme.text_dim.c()),
            );
        });
        return;
    }
    if screen.games.is_empty() {
        widgets::card(ui, theme, 18.0, |ui| {
            ui.label(
                RichText::new("No stored games yet.")
                    .font(fonts::heading(15.0))
                    .color(theme.text.c()),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Play a game on the Live Game screen, or import one when Accounts & Import arrives. A review needs a stored game to read.")
                    .font(FontId::proportional(12.0))
                    .color(theme.text_dim.c()),
            );
        });
        return;
    }

    let rows: Vec<(GameSummary, Option<crate::data::StoredReview>)> = screen
        .games
        .iter()
        .cloned()
        .map(|g| {
            let stored = screen.game_reviews.get(&g.id).cloned().flatten();
            (g, stored)
        })
        .collect();

    let total_rows = rows.len();
    egui::ScrollArea::vertical()
        .id_salt("review-games")
        .auto_shrink([false, false])
        .show_rows(ui, 104.0, total_rows, |ui, row_range| {
            for row in row_range {
                let (game, stored) = &rows[row];
                let reviewed = stored
                    .as_ref()
                    .and_then(|s| s.accuracy_white.zip(s.accuracy_black));
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 96.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        widgets::card(ui, theme, 12.0, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(game.title())
                                            .font(fonts::heading(14.0))
                                            .color(theme.text.c()),
                                    );
                                    ui.add_space(2.0);
                                    let mut meta = format!(
                                        "{} plies · result {}",
                                        game.ply_count,
                                        game.result_label()
                                    );
                                    if let Some(control) = &game.time_control {
                                        meta = format!("{meta} · {control}");
                                    }
                                    ui.label(
                                        RichText::new(meta)
                                            .font(FontId::proportional(11.0))
                                            .color(theme.text_dim.c()),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if let Some((white, black)) = reviewed {
                                            widgets::chip(
                                                ui,
                                                theme,
                                                &format!("W {white:.1} · B {black:.1}"),
                                                theme.text_dim.c(),
                                            );
                                            if let Some(stored) = stored.as_ref() {
                                                // When the stored pass was made, so two passes
                                                // on the same game are never confused.
                                                widgets::chip(
                                                    ui,
                                                    theme,
                                                    &format!(
                                                        "reviewed {}",
                                                        chess_core::pgn_date_from_unix(
                                                            stored.created_at.max(0) as u64
                                                        )
                                                    ),
                                                    theme.text_dim.c(),
                                                );
                                            }
                                            if widgets::button(
                                                ui,
                                                theme,
                                                "Open",
                                                widgets::ButtonKind::Secondary,
                                            )
                                            .clicked()
                                            {
                                                open = Some(game.id);
                                            }
                                        } else {
                                            widgets::chip(
                                                ui,
                                                theme,
                                                "Not reviewed",
                                                theme.text_dim.c(),
                                            );
                                            if widgets::button(
                                                ui,
                                                theme,
                                                "Review",
                                                widgets::ButtonKind::Secondary,
                                            )
                                            .clicked()
                                            {
                                                open = Some(game.id);
                                            }
                                        }
                                    },
                                );
                            });
                        });
                    },
                );
                ui.add_space(widgets::GAP);
            }
        });

    if let Some(id) = open {
        screen.open_game(app, id);
    }
}

fn review_body(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    screen: &mut ReviewScreen,
) {
    let total_w = ui.available_width();
    let rail_w = (total_w * 0.34).clamp(320.0, 430.0);
    let left_w = (total_w - rail_w - widgets::GAP).max(340.0);
    let body_h = (ui.available_height() - 8.0).max(430.0);
    let window = ui.ctx().content_rect();
    let board_side = crate::theme::board_side(window.width(), window.height());
    let board_theme = app.board_theme();

    let mut goto: Option<usize> = None;
    let mut focus = screen.focus;
    let mut overlay_best = screen.overlay_best;
    let mut retry_start: Option<usize> = None;
    let mut retry_move: Option<shakmaty::Move> = None;
    let mut retry_again = false;
    let mut retry_exit = false;
    let mut open_free: Option<Game> = None;
    let mut flip = screen.flip;
    let animate_badges = !app.perf.reduced_motion && app.perf.animations;

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(left_w);
            board_card(
                ui,
                theme,
                &board_theme,
                screen,
                board_side,
                animate_badges,
                &mut goto,
                &mut focus,
                &mut overlay_best,
                &mut flip,
                &mut retry_start,
                &mut retry_move,
                &mut retry_again,
                &mut retry_exit,
            );
            ui.add_space(widgets::GAP);
            graph_card(ui, theme, screen, &mut goto);
        });
        ui.add_space(widgets::GAP);
        ui.vertical(|ui| {
            ui.set_width(rail_w);
            let locale = app.locale;
            let rail_scroll = egui::ScrollArea::vertical()
                .id_salt("review-rail")
                .auto_shrink([false, false]);
            #[cfg(feature = "capture-tool")]
            let rail_scroll = match crate::capture::review_rail_offset() {
                Some(offset) => rail_scroll.vertical_scroll_offset(offset),
                None => rail_scroll,
            };
            rail_scroll.show(ui, |ui| {
                report_card(
                    ui,
                    theme,
                    screen,
                    locale,
                    &mut focus,
                    &mut goto,
                    &mut open_free,
                );
                ui.add_space(widgets::GAP);
                moment_card(ui, theme, screen, &mut focus, &mut goto, &mut retry_start);
                ui.add_space(widgets::GAP);
                move_list_card(ui, theme, screen, &mut focus, &mut goto);
                ui.add_space(widgets::GAP);
                explorer_card(ui, theme, screen);
                ui.add_space(widgets::GAP);
                lines_card(ui, theme, screen);
                ui.add_space(widgets::GAP);
                detail_card(
                    ui,
                    theme,
                    screen,
                    focus,
                    &mut overlay_best,
                    &mut retry_start,
                );
            });
        });
    });

    screen.flip = flip;
    screen.overlay_best = overlay_best;
    screen.focus = focus;
    if let Some(game) = open_free {
        // Carry the reviewed game into the free board as one mainline, so every
        // variation tried there starts from the position the game reached.
        screen.free.tree = AnalysisTree::from_game(&game);
        screen.free.eval = None;
        screen.free.probed_fen = None;
        screen.free.board.clear();
        screen.free.notice = Some(format!(
            "{} move(s) from the reviewed game are on the free board.",
            game.entries().len()
        ));
        screen.tab = 1;
    }
    if let Some(ply) = goto {
        screen.goto(ply);
    }
    if let Some(index) = retry_start
        && let Some(view) = screen.view.as_ref()
        && let Some(retry) = RetryState::new(view, index)
    {
        let ply = view.moves[index].ply;
        screen.retry = Some(retry);
        screen.goto(ply);
        app.engine.stop(EngineRole::Coach);
        app.engine.new_game(EngineRole::Coach);
    }
    if retry_again && let Some(retry) = screen.retry.as_mut() {
        retry.game = Game::from_fen(&retry.fen).unwrap_or_else(|_| Game::new());
        retry.attempt = None;
        retry.attempt_san = None;
        retry.last = None;
        retry.result = None;
        retry.error = None;
        retry.request = None;
        screen.board.clear();
        app.engine.stop(EngineRole::Coach);
    }
    if retry_exit {
        screen.retry = None;
        app.engine.stop(EngineRole::Coach);
    }

    // An attempted move is evaluated once it is legal in the retry position.
    if let Some(mv) = retry_move
        && let Some(retry) = screen.retry.as_mut()
    {
        let uci = chess_core::move_to_uci(mv);
        let san = san_of(retry.game.position(), mv);
        if retry.game.play(mv).is_ok() {
            retry.attempt = Some(uci);
            retry.attempt_san = Some(san);
            retry.result = None;
            retry.last = None;
            let fen = retry.game.fen();
            let mut request = AnalyzeRequest::new(0, fen);
            request.multipv = Some(1);
            request.movetime_ms = Some(700);
            match app.engine.analyze(EngineRole::Coach, request) {
                Some(id) => retry.request = Some(id),
                None => retry.error = Some("the coach engine is not available".into()),
            }
        }
    }
}

/// Header, board, navigation and the retry prompt.
#[allow(clippy::too_many_arguments)] // review screen card; all arguments are independent view state.
fn board_card(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    board_theme: &crate::theme::Theme,
    screen: &mut ReviewScreen,
    side: f32,
    animate_badges: bool,
    goto: &mut Option<usize>,
    focus: &mut Option<usize>,
    overlay_best: &mut bool,
    flip: &mut bool,
    retry_start: &mut Option<usize>,
    retry_move: &mut Option<shakmaty::Move>,
    retry_again: &mut bool,
    retry_exit: &mut bool,
) {
    let _span = tracing::trace_span!("review_board_card").entered();
    let Some(view) = screen.view.as_ref() else {
        widgets::card(ui, theme, 16.0, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add_space(6.0);
                let message = if screen.pending.is_some() {
                    "Waiting for the local engine to finish starting…".to_string()
                } else {
                    let (next, positions) = screen
                        .run
                        .as_ref()
                        .map(|r| (r.next.min(r.positions()), r.positions()))
                        .unwrap_or((0, 0));
                    format!("Reviewing position {next} of {positions} with the local engine…")
                };
                ui.label(
                    RichText::new(message)
                        .font(FontId::proportional(12.5))
                        .color(theme.text_dim.c()),
                );
            });
            if let Some(run) = screen.run.as_ref() {
                ui.add_space(8.0);
                widgets::progress(ui, theme, run.progress(), 6.0);
            }
        });
        return;
    };

    let retry_active = screen.retry.is_some();
    let game = if let Some(retry) = screen.retry.as_ref() {
        retry.game.clone()
    } else {
        view.game_at(screen.ply)
    };
    let turn = game.turn();
    let mut overlay = screen.board_overlay();
    overlay.animate = animate_badges;
    // The retry accepts exactly one attempt; once it is on the board the
    // position is evidence, not a plaything.
    let can_play = screen
        .retry
        .as_ref()
        .map(|r| r.attempt.is_none() && r.request.is_none() && r.result.is_none())
        .unwrap_or(false);
    let mode = if can_play {
        board::Mode::Play { player: turn }
    } else {
        board::Mode::Locked
    };

    widgets::card(ui, theme, 12.0, |ui| {
        ui.horizontal(|ui| {
            let chip = if retry_active {
                "Retry mistake".to_string()
            } else {
                format!(
                    "{} · move {} of {}",
                    if turn == shakmaty::Color::White {
                        "White"
                    } else {
                        "Black"
                    },
                    screen.ply,
                    view.plies()
                )
            };
            widgets::chip(ui, theme, &chip, theme.text_dim.c());
            if let Some(score) = eval_at(view, screen.ply) {
                widgets::chip(
                    ui,
                    theme,
                    &format!("eval {}", score_text(score, turn)),
                    theme.text_dim.c(),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, theme, "Flip", widgets::ButtonKind::Ghost).clicked() {
                    *flip = !*flip;
                }
                let label = if *overlay_best {
                    "Hide best"
                } else {
                    "Best move"
                };
                if widgets::button(ui, theme, label, widgets::ButtonKind::Ghost).clicked() {
                    *overlay_best = !*overlay_best;
                }
            });
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - side).max(0.0) / 2.0);
            let (response, action) = board::show(
                ui,
                board_theme,
                &mut screen.pieces,
                &game,
                *flip,
                side,
                &mut screen.board,
                &overlay,
                mode,
            );
            if retry_active {
                if let Some(board::BoardAction::Move {
                    from,
                    to,
                    promotion,
                }) = action
                    && let Some(mv) = game.find_move(from, to, promotion)
                {
                    *retry_move = Some(mv);
                }
            } else if response.clicked() {
                // Clicking the board in review does not move pieces; it just
                // dismisses the current move focus.
                *focus = None;
            }
        });
        // An underpromotion ask is completed here, with the full picker.
        if can_play && let Some((from, to)) = screen.board.pending_promotion {
            ui.add_space(4.0);
            let chosen = widgets::card(ui, theme, 8.0, |ui| {
                ui.horizontal(|ui| {
                    widgets::section_label(ui, theme, "Promote to");
                    board::promotion_picker(ui, theme, &mut screen.pieces, turn, 34.0)
                })
                .inner
            });
            if let Some(role) = chosen {
                screen.board.pending_promotion = None;
                if let Some(mv) = game.find_move(from, to, Some(role)) {
                    *retry_move = Some(mv);
                }
            }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if widgets::icon_button(
                ui,
                theme,
                "skip-back",
                "First move",
                widgets::ButtonKind::Ghost,
            )
            .clicked()
            {
                *goto = Some(0);
            }
            if widgets::icon_button(
                ui,
                theme,
                "step-back",
                "Previous move",
                widgets::ButtonKind::Ghost,
            )
            .clicked()
            {
                *goto = Some(screen.ply.saturating_sub(1));
            }
            if widgets::icon_button(
                ui,
                theme,
                "step-forward",
                "Next move",
                widgets::ButtonKind::Ghost,
            )
            .clicked()
            {
                *goto = Some((screen.ply + 1).min(view.last_ply()));
            }
            if widgets::icon_button(
                ui,
                theme,
                "skip-forward",
                "Last move",
                widgets::ButtonKind::Ghost,
            )
            .clicked()
            {
                *goto = Some(view.last_ply());
            }
            if retry_active {
                ui.add_space(6.0);
                if widgets::button(ui, theme, "Try again", widgets::ButtonKind::Secondary).clicked()
                {
                    *retry_again = true;
                }
                if widgets::button(ui, theme, "Exit retry", widgets::ButtonKind::Ghost).clicked() {
                    *retry_exit = true;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !retry_active
                    && let Some(mv) = view.moves.get(screen.ply.saturating_sub(1))
                    && mv.class.is_some_and(Classification::is_problem)
                    && widgets::button(ui, theme, "Retry this move", widgets::ButtonKind::Secondary)
                        .clicked()
                {
                    *retry_start = Some(mv.ply);
                }
            });
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new(game.fen())
                .font(fonts::mono(9.5))
                .color(theme.text_dim.c()),
        );
        if screen.show_best_line {
            let fen = &view.fens[screen.ply.min(view.fens.len().saturating_sub(1))];
            let line = view
                .evals
                .get(screen.ply)
                .and_then(Option::as_ref)
                .and_then(PositionEval::best)
                .map(|line| pv_san(fen, &line.pv, 12));
            let text = match line {
                Some(text) if !text.is_empty() => text,
                _ => view
                    .best_uci_at(screen.ply)
                    .map(str::to_string)
                    .unwrap_or_else(|| "no engine line for this position".into()),
            };
            ui.label(
                RichText::new(format!("Best line: {text}"))
                    .font(fonts::mono(10.0))
                    .color(theme.text.c()),
            );
        }
        if let Some(retry) = screen.retry.as_ref() {
            ui.add_space(6.0);
            retry_panel(ui, theme, retry);
        }
    });
}

/// The retry verdict: what was attempted, how it scored, and why.
fn retry_panel(ui: &mut egui::Ui, theme: &crate::theme::Theme, retry: &RetryState) {
    widgets::divider(ui, theme);
    ui.add_space(4.0);
    if let Some(err) = &retry.error {
        ui.label(
            RichText::new(err)
                .font(FontId::proportional(11.5))
                .color(theme.bad.c()),
        );
        return;
    }
    let Some(result) = &retry.result else {
        let text = match &retry.attempt_san {
            Some(san) => format!("{san} played. Evaluating the attempt…"),
            None => "Play your candidate move on the board.".into(),
        };
        ui.horizontal(|ui| {
            if retry.request.is_some() {
                ui.spinner();
                ui.add_space(4.0);
            }
            ui.label(
                RichText::new(text)
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
        });
        return;
    };
    ui.horizontal(|ui| {
        widgets::chip(
            ui,
            theme,
            result.class.label(),
            crate::ui::badges::colour(result.class),
        );
        widgets::chip(
            ui,
            theme,
            &format!("{:.0}% expected score lost", result.loss * 100.0),
            theme.text_dim.c(),
        );
        if let Some(best) = &result.better_san {
            widgets::chip(ui, theme, &format!("engine: {best}"), theme.text_dim.c());
        }
    });
    ui.add_space(4.0);
    for paragraph in result.paragraphs.iter().take(4) {
        ui.label(
            RichText::new(paragraph)
                .font(FontId::proportional(11.5))
                .color(theme.text.c()),
        );
        ui.add_space(2.0);
    }
}

fn eval_at(view: &ReviewView, ply: usize) -> Option<Score> {
    view.evals
        .get(ply)
        .and_then(Option::as_ref)
        .and_then(PositionEval::score)
}

fn score_text(score: Score, to_move: shakmaty::Color) -> String {
    let white = score.white_cp(to_move == shakmaty::Color::White);
    match score {
        Score::Mate(0) => "#".into(),
        Score::Mate(n) => {
            let side = if to_move == shakmaty::Color::White {
                n
            } else {
                -n
            };
            if side > 0 {
                format!("M{side}")
            } else {
                format!("-M{}", -side)
            }
        }
        Score::Cp(_) => format!("{:+.2}", white as f32 / 100.0),
    }
}

// ---------------------------------------------------------------------------
// Evaluation graph
// ---------------------------------------------------------------------------

/// White's expected score after every position, 0.0–1.0.
///
/// This is the same transform the eval bar uses, so the graph and the bar can
/// never disagree about a position. A missing evaluation carries the previous
/// value forward instead of dropping to zero, which would draw a fake
/// catastrophe.
fn compute_eval_series(moves: &[ViewMove]) -> Vec<f32> {
    let _span = tracing::trace_span!("eval_graph_series").entered();
    let mut values = Vec::with_capacity(moves.len() + 1);
    let start = moves
        .first()
        .and_then(ViewMove::white_cp_before)
        .map(|cp| review::expectation(cp) as f32)
        .unwrap_or(0.5);
    values.push(start);
    for mv in moves {
        let next = mv
            .white_cp_after()
            .map(|cp| review::expectation(cp) as f32)
            .unwrap_or_else(|| *values.last().unwrap_or(&0.5));
        values.push(next);
    }
    values
}

fn eval_series(view: &ReviewView) -> &[f32] {
    &view.series
}

fn graph_card(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    screen: &ReviewScreen,
    goto: &mut Option<usize>,
) {
    let _span = tracing::trace_span!("review_graph_card").entered();
    let Some(view) = screen.view.as_ref() else {
        return;
    };
    if view.moves.is_empty() {
        return;
    }
    let series = eval_series(view);
    let last = series.last().copied().unwrap_or(0.5);
    widgets::card(ui, theme, 12.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Evaluation");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::chip(ui, theme, &format!("{last:.0}% White"), theme.text_dim.c());
            });
        });
        ui.add_space(4.0);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 106.0), Sense::click());
        let painter = ui.painter();
        let cr = egui::CornerRadius::same(8);
        painter.rect_filled(rect, cr, theme.bg.c().gamma_multiply(1.7));
        painter.rect_stroke(
            rect,
            cr,
            Stroke::new(1.0, theme.border.c()),
            egui::StrokeKind::Inside,
        );
        let inner = rect.shrink2(vec2(8.0, 10.0));
        let n = series.len();
        let x_at = |i: usize| -> f32 {
            if n <= 1 {
                inner.left()
            } else {
                inner.left() + inner.width() * i as f32 / (n - 1) as f32
            }
        };
        let y_at = |v: f32| -> f32 { inner.bottom() - inner.height() * v.clamp(0.0, 1.0) };
        for frac in [0.25, 0.5, 0.75] {
            let y = y_at(frac);
            let alpha = if (frac - 0.5).abs() < 0.01 { 30 } else { 12 };
            painter.line_segment(
                [pos2(inner.left(), y), pos2(inner.right(), y)],
                Stroke::new(1.0, theme.text.with_alpha(alpha)),
            );
        }

        let accent = theme.text_dim.c();
        let mid = y_at(0.5);
        for (i, value) in series.iter().enumerate() {
            let x = x_at(i);
            let y = y_at(*value);
            if (mid - y).abs() > 0.5 {
                painter.line_segment(
                    [pos2(x, mid), pos2(x, y)],
                    Stroke::new(2.5, accent.gamma_multiply(0.22)),
                );
            }
        }
        let points: Vec<egui::Pos2> = (0..n).map(|i| pos2(x_at(i), y_at(series[i]))).collect();
        painter.add(egui::Shape::line(points, Stroke::new(1.6, accent)));

        // Key moments sit on the same curve, in their own classification colour.
        for ply in view.key_moments() {
            let i = (ply + 1).min(n - 1);
            let colour = view
                .moves
                .get(ply)
                .and_then(|m| m.class)
                .map(crate::ui::badges::colour)
                .unwrap_or(accent);
            let centre = pos2(x_at(i), y_at(series[i]));
            painter.circle_filled(centre, 4.0, colour);
            painter.circle_stroke(centre, 4.0, Stroke::new(1.5, crate::ui::badges::OUTLINE));
        }

        let here = screen.ply.min(n - 1);
        painter.line_segment(
            [
                pos2(x_at(here), inner.top()),
                pos2(x_at(here), inner.bottom()),
            ],
            Stroke::new(1.4, theme.text.with_alpha(110)),
        );

        if let Some(hover) = response.hover_pos() {
            let ratio = ((hover.x - inner.left()) / inner.width().max(1.0)).clamp(0.0, 1.0);
            let i = (ratio * (n - 1) as f32).round() as usize;
            let label = match i.checked_sub(1).and_then(|p| view.moves.get(p)) {
                Some(mv) => format!(
                    "{} {} · {:+.2}",
                    mv.move_label(),
                    mv.san,
                    (series[i] - 0.5) * 2.0
                ),
                None => "start".to_string(),
            };
            painter.text(
                inner.left_top() + vec2(2.0, 0.0),
                Align2::LEFT_TOP,
                label,
                fonts::mono(10.5),
                theme.text.c(),
            );
        }
        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let ratio = ((pos.x - inner.left()) / inner.width().max(1.0)).clamp(0.0, 1.0);
            *goto = Some((ratio * (n - 1) as f32).round() as usize);
        }
    });
}

// ---------------------------------------------------------------------------
// Accuracy and counts
// ---------------------------------------------------------------------------

fn accuracy_ring(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    label: &str,
    value: Option<f64>,
    fill: Color32,
) {
    let size = 78.0;
    let (rect, _) = ui.allocate_exact_size(vec2(size, size + 16.0), Sense::hover());
    let painter = ui.painter();
    let centre = pos2(rect.center().x, rect.top() + size / 2.0);
    let radius = size / 2.0 - 6.0;
    painter.circle_stroke(centre, radius, Stroke::new(5.0, theme.text.with_alpha(16)));
    match value {
        Some(v) => {
            let steps = 64;
            let sweep = (v.clamp(0.0, 100.0) / 100.0) as f32 * std::f32::consts::TAU;
            let mut prev = centre + vec2(0.0, -radius);
            for step in 1..=steps {
                let angle = -std::f32::consts::FRAC_PI_2 + sweep * step as f32 / steps as f32;
                let point = centre + vec2(angle.cos() * radius, angle.sin() * radius);
                painter.line_segment([prev, point], Stroke::new(5.0, fill));
                prev = point;
            }
            painter.text(
                centre,
                Align2::CENTER_CENTER,
                format!("{v:.1}"),
                fonts::heading(16.0),
                theme.text.c(),
            );
        }
        None => {
            painter.text(
                centre,
                Align2::CENTER_CENTER,
                "-",
                fonts::heading(16.0),
                theme.text_dim.c(),
            );
        }
    }
    painter.text(
        pos2(centre.x, rect.bottom() - 2.0),
        Align2::CENTER_BOTTOM,
        label,
        fonts::heading(10.5),
        theme.text_dim.c(),
    );
}

fn report_card(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    screen: &ReviewScreen,
    locale: crate::locale::Locale,
    focus: &mut Option<usize>,
    goto: &mut Option<usize>,
    open_free: &mut Option<Game>,
) {
    let Some(view) = screen.view.as_ref() else {
        return;
    };
    widgets::card(ui, theme, 12.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Accuracy");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(
                    ui,
                    theme,
                    locale.pick("Analyse freely", "Analyze freely"),
                    widgets::ButtonKind::Ghost,
                )
                .clicked()
                {
                    *open_free = Some(view.position_at(view.moves.len()));
                }
                if view.stored {
                    widgets::chip(ui, theme, "Stored pass", theme.text_dim.c());
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            accuracy_ring(ui, theme, "White", view.accuracy_white, theme.text.c());
            ui.add_space(2.0);
            accuracy_ring(ui, theme, "Black", view.accuracy_black, theme.text_dim.c());
            ui.add_space(6.0);
            classification_table(ui, theme, view, focus, goto);
        });
    });
}

/// All ten move classes as a two-colour count table, zeros included.
///
/// A row is clickable when that colour has at least one such move; the click
/// focuses the first matching move and jumps the board to it. A zero row stays
/// visible so the table always contains the same ten classes.
fn classification_table(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    view: &ReviewView,
    focus: &mut Option<usize>,
    goto: &mut Option<usize>,
) {
    let counts_white = view.counts(true);
    let counts_black = view.counts(false);
    let width = ui.available_width().max(120.0);
    let row_h = 15.5;
    let header_h = 14.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, header_h + row_h * 10.0), Sense::hover());
    let painter = ui.painter().clone();
    let label_x = rect.left() + 18.0;
    let white_right = rect.right() - 40.0;
    let black_right = rect.right() - 4.0;
    painter.text(
        pos2(label_x, rect.top() + header_h * 0.5),
        Align2::LEFT_CENTER,
        "Class",
        fonts::mono(8.5),
        theme.text_dim.c(),
    );
    painter.text(
        pos2(white_right, rect.top() + header_h * 0.5),
        Align2::RIGHT_CENTER,
        "White",
        fonts::mono(8.5),
        theme.text_dim.c(),
    );
    painter.text(
        pos2(black_right, rect.top() + header_h * 0.5),
        Align2::RIGHT_CENTER,
        "Black",
        fonts::mono(8.5),
        theme.text_dim.c(),
    );

    let mut target: Option<(bool, usize)> = None;
    for (index, class) in Classification::ALL.iter().enumerate() {
        let top = rect.top() + header_h + index as f32 * row_h;
        let row_rect = egui::Rect::from_min_size(pos2(rect.left(), top), vec2(width, row_h));
        let count_white = counts_white[index];
        let count_black = counts_black[index];
        let clickable = count_white > 0 || count_black > 0;
        let response = ui.interact(
            row_rect,
            ui.scope_id().with(("class-row", class.label())),
            if clickable {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        if response.hovered() && clickable {
            painter.rect_filled(
                row_rect,
                egui::CornerRadius::same(2),
                theme.text.with_alpha(10),
            );
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let centre = pos2(rect.left() + 7.0, top + row_h * 0.5);
        crate::ui::badges::paint_badge(&painter, centre, 12.5, *class, 1.0);
        painter.text(
            pos2(label_x, centre.y),
            Align2::LEFT_CENTER,
            class.label(),
            FontId::proportional(10.0),
            crate::ui::badges::colour(*class),
        );
        painter.text(
            pos2(white_right, centre.y),
            Align2::RIGHT_CENTER,
            count_white.to_string(),
            fonts::mono(10.0),
            if count_white > 0 {
                theme.text.c()
            } else {
                theme.text_dim.c()
            },
        );
        painter.text(
            pos2(black_right, centre.y),
            Align2::RIGHT_CENTER,
            count_black.to_string(),
            fonts::mono(10.0),
            if count_black > 0 {
                theme.text.c()
            } else {
                theme.text_dim.c()
            },
        );
        if response.clicked() {
            if count_white > 0 {
                target = Some((true, index));
            } else if count_black > 0 {
                target = Some((false, index));
            }
        }
    }
    if let Some((white, index)) = target
        && let Some(class) = Classification::ALL.get(index)
        && let Some(mv) = view
            .moves
            .iter()
            .find(|m| m.is_white() == white && m.class == Some(*class))
    {
        *focus = Some(mv.ply);
        *goto = Some(mv.ply + 1);
    }
}

// ---------------------------------------------------------------------------
// Key moments
// ---------------------------------------------------------------------------

fn moment_card(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    screen: &ReviewScreen,
    focus: &mut Option<usize>,
    goto: &mut Option<usize>,
    retry_start: &mut Option<usize>,
) {
    let Some(view) = screen.view.as_ref() else {
        return;
    };
    let moments = view.key_moments();
    widgets::card(ui, theme, 12.0, |ui| {
        widgets::section_label(ui, theme, "Key moments");
        ui.add_space(4.0);
        if moments.is_empty() {
            ui.label(
                RichText::new("No inaccuracy, mistake, miss or blunder was found.")
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        for ply in moments {
            let Some(mv) = view.moves.get(ply) else {
                continue;
            };
            ui.horizontal(|ui| {
                let label = format!("{} {}", mv.move_label(), mv.san);
                if widgets::button(ui, theme, &label, widgets::ButtonKind::Ghost).clicked() {
                    *focus = Some(mv.ply);
                    *goto = Some(mv.ply + 1);
                }
                if let Some(class) = mv.class {
                    let badge = crate::ui::badges::badge(ui, class, 16.0);
                    let chip =
                        widgets::chip(ui, theme, class.label(), crate::ui::badges::colour(class));
                    if badge.clicked() || chip.clicked() {
                        *focus = Some(mv.ply);
                        *goto = Some(mv.ply + 1);
                    }
                }
                if let Some(loss) = mv.win_loss {
                    ui.label(
                        RichText::new(format!("-{:.0}%", loss * 100.0))
                            .font(fonts::mono(10.5))
                            .color(theme.text_dim.c()),
                    );
                }
                if let Some(best) = &mv.best_san {
                    ui.label(
                        RichText::new(format!("best {best}"))
                            .font(fonts::mono(10.0))
                            .color(theme.text_dim.c()),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, theme, "Retry", widgets::ButtonKind::Secondary).clicked()
                    {
                        *retry_start = Some(mv.ply);
                    }
                });
            });
        }
    });
}

// ---------------------------------------------------------------------------
// Move list
// ---------------------------------------------------------------------------

fn move_entry(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    mv: &ViewMove,
    current: bool,
) -> bool {
    let colour = mv
        .class
        .map(crate::ui::badges::colour)
        .unwrap_or(theme.text.c());
    let mut clicked =
        widgets::text_button(ui, theme, &mv.san, fonts::mono(11.0), colour, current).clicked();
    if let Some(class) = mv.class {
        ui.spacing_mut().item_spacing.x = 2.0;
        clicked |= crate::ui::badges::badge(ui, class, 16.0).clicked();
    }
    clicked
}

fn move_list_card(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    screen: &ReviewScreen,
    focus: &mut Option<usize>,
    goto: &mut Option<usize>,
) {
    let _span = tracing::trace_span!("review_move_list").entered();
    let Some(view) = screen.view.as_ref() else {
        return;
    };
    widgets::card(ui, theme, 10.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Moves");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} plies", view.moves.len()))
                        .font(fonts::mono(10.0))
                        .color(theme.text_dim.c()),
                );
            });
        });
        ui.add_space(4.0);
        let rows = view.move_rows();
        egui::ScrollArea::vertical()
            .id_salt("review-move-list")
            .max_height(210.0)
            .auto_shrink([false, false])
            .show_rows(ui, 24.0, rows.len(), |ui, row_range| {
                for row in row_range {
                    let (first_index, second_index) = rows[row];
                    let first = &view.moves[first_index];
                    let number = first.ply / 2 + 1;
                    let mut clicked: Option<usize> = None;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{number}."))
                                .font(fonts::mono(10.5))
                                .color(theme.text_dim.c()),
                        );
                        if !first.is_white() {
                            ui.label(
                                RichText::new("…")
                                    .font(fonts::mono(10.5))
                                    .color(theme.text_dim.c()),
                            );
                        }
                        if move_entry(ui, theme, first, screen.ply == first.ply + 1) {
                            clicked = Some(first.ply);
                        }
                        if let Some(second_index) = second_index {
                            let second = &view.moves[second_index];
                            if move_entry(ui, theme, second, screen.ply == second.ply + 1) {
                                clicked = Some(second.ply);
                            }
                        }
                    });
                    if let Some(ply) = clicked {
                        *focus = Some(ply);
                        *goto = Some(ply + 1);
                    }
                }
            });
    });
}

// ---------------------------------------------------------------------------
// Engine lines
// ---------------------------------------------------------------------------

/// A UCI line as SAN, stopping honestly when a move does not replay.
fn pv_san(fen: &str, pv: &[String], limit: usize) -> String {
    let Ok(mut game) = Game::from_fen(fen) else {
        return pv.iter().take(limit).cloned().collect::<Vec<_>>().join(" ");
    };
    let mut out = Vec::new();
    for uci in pv.iter().take(limit) {
        let Some(mv) = chess_core::parse_uci(game.position(), uci) else {
            break;
        };
        out.push(san_of(game.position(), mv));
        if game.play(mv).is_err() {
            break;
        }
    }
    out.join(" ")
}

fn turn_at(fen: &str) -> shakmaty::Color {
    Game::from_fen(fen)
        .map(|g| g.turn())
        .unwrap_or(shakmaty::Color::White)
}

fn lines_card(ui: &mut egui::Ui, theme: &crate::theme::Theme, screen: &ReviewScreen) {
    let Some(view) = screen.view.as_ref() else {
        return;
    };
    let fen = view
        .fens
        .get(screen.ply)
        .cloned()
        .unwrap_or_else(|| view.start_fen.clone());
    let turn = turn_at(&fen);
    let eval = view.evals.get(screen.ply).and_then(Option::as_ref);
    let depth = eval.map(|e| e.depth);
    // A position the rules settled carries a score but no line: there is no
    // move to recommend on a board where the game is already over.
    let lines: Vec<review::Line> = eval
        .map(|e| {
            e.lines
                .iter()
                .filter(|l| !l.uci.is_empty() || !l.pv.is_empty())
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let settled = eval.filter(|e| !e.lines.is_empty()).and_then(|e| e.score());
    let stored_best = view
        .moves
        .get(screen.ply)
        .and_then(|m| m.best_uci.clone())
        .or_else(|| view.best_uci_at(screen.ply).map(str::to_string));

    widgets::card(ui, theme, 12.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Engine lines");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(depth) = depth {
                    widgets::chip(ui, theme, &format!("depth {depth}"), theme.text_dim.c());
                } else {
                    widgets::chip(ui, theme, "stored best move", theme.text_dim.c());
                }
            });
        });
        ui.add_space(4.0);
        if let Some(score) = settled {
            ui.horizontal(|ui| {
                widgets::chip(ui, theme, &score_text(score, turn), theme.text_dim.c());
                ui.label(
                    RichText::new("The game ended on the board, so there is no line to play.")
                        .font(FontId::proportional(11.5))
                        .color(theme.text_dim.c()),
                );
            });
            return;
        }
        if lines.is_empty() {
            match stored_best {
                Some(uci) => {
                    ui.label(
                        RichText::new(pv_san(&fen, &[uci], 8))
                            .font(fonts::mono(11.0))
                            .color(theme.text.c()),
                    );
                }
                None => {
                    ui.label(
                        RichText::new("No engine line was stored for this position.")
                            .font(FontId::proportional(11.5))
                            .color(theme.text_dim.c()),
                    );
                }
            }
            return;
        }
        let limit = if lines.len() > 1 { 8 } else { 12 };
        for (rank, line) in lines.iter().take(3).enumerate() {
            ui.horizontal(|ui| {
                widgets::chip(ui, theme, &format!("#{}", rank + 1), theme.text_dim.c());
                widgets::chip(
                    ui,
                    theme,
                    &score_text(line.score, turn),
                    if rank == 0 {
                        theme.text.c()
                    } else {
                        theme.text_dim.c()
                    },
                );
            });
            ui.label(
                RichText::new(pv_san(&fen, &line.pv, limit))
                    .font(fonts::mono(11.0))
                    .color(if rank == 0 {
                        theme.text.c()
                    } else {
                        theme.text_dim.c()
                    }),
            );
            if rank + 1 < lines.len().min(3) {
                ui.add_space(4.0);
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Opening explorer
// ---------------------------------------------------------------------------

fn pct_of(value: f64) -> f32 {
    (value * 100.0) as f32
}

/// What this profile's own games played from the position on the board.
///
/// Every number is a real result from a stored game; the sample size is shown
/// so a one-game sample cannot be mistaken for opening theory.
fn explorer_card(ui: &mut egui::Ui, theme: &crate::theme::Theme, screen: &ReviewScreen) {
    let Some(view) = screen.view.as_ref() else {
        return;
    };
    let Some(report) = screen.explorer.report.as_ref() else {
        return;
    };
    let Some(fen) = view.fens.get(screen.ply) else {
        return;
    };
    let turn = turn_at(fen);
    let path: Vec<String> = view
        .moves
        .iter()
        .take(screen.ply)
        .map(|m| m.uci.clone())
        .collect();
    let theory = crate::learn::options::theory_depth(&path);
    let eval = view.evals.get(screen.ply).and_then(Option::as_ref);

    widgets::card(ui, theme, 12.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Opening explorer");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::chip(
                    ui,
                    theme,
                    &format!("{} of your games", report.games),
                    theme.text_dim.c(),
                );
            });
        });
        ui.add_space(4.0);
        if screen.explorer.sample.is_empty() {
            ui.label(
                RichText::new("No stored games to draw a sample from yet.")
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        if report.moves.is_empty() {
            ui.label(
                RichText::new("None of your stored games reached this position.")
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
            return;
        }

        for mv in report.moves.iter().take(5) {
            let share = mv.share(report.games);
            let games = mv.games.max(1);
            let bar_w = ui.available_width();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(&mv.san)
                        .font(fonts::mono(12.0))
                        .color(theme.text.c()),
                );
                widgets::chip(
                    ui,
                    theme,
                    &format!("{:.0}% · {games} game(s)", share * 100.0),
                    theme.text_dim.c(),
                );
                // The engine's own opinion, when this pass searched the position
                // and considered this very move.
                if let Some(line) =
                    eval.and_then(|e| e.lines.iter().find(|l| l.uci.eq_ignore_ascii_case(&mv.uci)))
                {
                    widgets::chip(ui, theme, &score_text(line.score, turn), theme.text_dim.c());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut ucis = path.clone();
                    ucis.push(mv.uci.clone());
                    if let Some(opening) = crate::learn::options::identify(&ucis) {
                        widgets::chip(
                            ui,
                            theme,
                            &format!("{} {}", opening.eco, opening.name),
                            theme.text_dim.c(),
                        );
                    }
                });
            });
            // White / draw / black, in the same three colours the rest of the
            // app uses for results, proportional to the games that played it.
            let (rect, _) = ui.allocate_exact_size(vec2(bar_w, 4.0), Sense::hover());
            let painter = ui.painter();
            let white_w = rect.width() * mv.white_wins as f32 / games as f32;
            let draw_w = rect.width() * mv.draws as f32 / games as f32;
            painter.rect_filled(
                egui::Rect::from_min_size(rect.min, vec2(white_w, 4.0)),
                egui::CornerRadius::same(2),
                theme.text.c(),
            );
            painter.rect_filled(
                egui::Rect::from_min_size(
                    pos2(rect.left() + white_w, rect.top()),
                    vec2(draw_w, 4.0),
                ),
                egui::CornerRadius::ZERO,
                theme.text_dim.c(),
            );
            painter.rect_filled(
                egui::Rect::from_min_size(
                    pos2(rect.left() + white_w + draw_w, rect.top()),
                    vec2((rect.width() - white_w - draw_w).max(0.0), 4.0),
                ),
                egui::CornerRadius::ZERO,
                theme.bg.c().gamma_multiply(2.4),
            );
            ui.label(
                RichText::new(format!(
                    "{}W · {}D · {}B · {:.0}% White",
                    mv.white_wins,
                    mv.draws,
                    mv.black_wins,
                    mv.white_score() * 100.0
                ))
                .font(fonts::mono(9.5))
                .color(theme.text_dim.c()),
            );
            ui.add_space(5.0);
        }

        ui.add_space(2.0);
        let note = if theory > 0 && path.len() <= theory {
            format!(
                "Inside the shipped opening table, which runs to ply {theory} in this line. Results are your own games."
            )
        } else {
            "Past the shipped opening table; these are your own games' results, not theory."
                .to_string()
        };
        ui.label(
            RichText::new(note)
                .font(FontId::proportional(10.0))
                .color(theme.text_dim.c()),
        );
    });
}

// ---------------------------------------------------------------------------
// Analysis settings
// ---------------------------------------------------------------------------

fn setting_slider(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    unit: &str,
) -> bool {
    ui.horizontal(|ui| {
        ui.add_sized(
            [148.0, 26.0],
            egui::Label::new(
                RichText::new(label)
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            ),
        );
        // Whole numbers read badly as counts: "3.0 lines" should be "3".
        let readout = if step >= 1.0 && (*value - value.round()).abs() < f32::EPSILON {
            format!("{:.0}{unit}", value)
        } else {
            format!("{:.1}{unit}", *value)
        };
        widgets::slider(ui, theme, value, range, step, &readout).changed()
    })
    .inner
}

/// Tunable boundaries and blend, saved per profile.
///
/// A stored pass keeps the numbers it was graded with; this only decides what
/// the next pass uses. Every stored value is shown again in Move detail, so a
/// classification can always be traced to the boundaries behind it.
fn settings_card(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    screen: &mut ReviewScreen,
) {
    let Some(mut cfg) = screen.config.clone() else {
        let mut close = false;
        widgets::card(ui, theme, 14.0, |ui| {
            ui.horizontal(|ui| {
                widgets::section_label(ui, theme, "Analysis settings");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, theme, "Close", widgets::ButtonKind::Ghost).clicked() {
                        close = true;
                    }
                });
            });
            if let Some(error) = &screen.config_error {
                ui.label(
                    RichText::new(error)
                        .font(FontId::proportional(10.5))
                        .color(theme.bad.c()),
                );
            } else {
                ui.label(
                    RichText::new("Loading the saved analysis settings…")
                        .font(FontId::proportional(10.5))
                        .color(theme.text_dim.c()),
                );
            }
        });
        if close {
            screen.show_settings = false;
        }
        return;
    };
    let mut changed = false;
    let mut close = false;

    let mut excellent = pct_of(cfg.thresholds.excellent_max);
    let mut good = pct_of(cfg.thresholds.good_max);
    let mut inaccuracy = pct_of(cfg.thresholds.inaccuracy_max);
    let mut mistake = pct_of(cfg.thresholds.mistake_max);
    let mut miss = pct_of(cfg.thresholds.miss_winning_at);
    let mut great = pct_of(cfg.thresholds.great_gap);
    let mut arith = pct_of(cfg.accuracy.arithmetic_weight);
    let mut multipv = cfg.multipv as f32;
    let depth_mode = matches!(cfg.budget, SearchBudget::Depth(_));
    let mut use_depth = depth_mode;
    let mut amount = match cfg.budget {
        SearchBudget::Movetime(ms) => ms as f32,
        SearchBudget::Depth(d) => d as f32,
    };

    widgets::card(ui, theme, 14.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Analysis settings");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, theme, "Close", widgets::ButtonKind::Ghost).clicked() {
                    close = true;
                }
                if screen.config_saved && screen.config_error.is_none() {
                    widgets::chip(ui, theme, "saved for this profile", theme.text_dim.c());
                }
            });
        });
        ui.label(
            RichText::new(
                "These boundaries and the accuracy blend apply to the next review. A stored pass keeps the numbers it was graded with, and Move detail shows them.",
            )
            .font(FontId::proportional(10.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(6.0);
        ui.columns(2, |cols| {
            changed |= setting_slider(
                &mut cols[0],
                theme,
                "Excellent at most",
                &mut excellent,
                0.0..=10.0,
                0.5,
                "%",
            );
            changed |= setting_slider(
                &mut cols[0],
                theme,
                "Good at most",
                &mut good,
                0.0..=15.0,
                0.5,
                "%",
            );
            changed |= setting_slider(
                &mut cols[0],
                theme,
                "Inaccuracy at most",
                &mut inaccuracy,
                0.0..=25.0,
                0.5,
                "%",
            );
            changed |= setting_slider(
                &mut cols[0],
                theme,
                "Mistake at most",
                &mut mistake,
                0.0..=45.0,
                0.5,
                "%",
            );
            changed |= setting_slider(
                &mut cols[0],
                theme,
                "Miss from",
                &mut miss,
                50.0..=100.0,
                1.0,
                "% win",
            );
            changed |= setting_slider(
                &mut cols[0],
                theme,
                "Great needs a gap",
                &mut great,
                0.0..=30.0,
                0.5,
                "%",
            );

            changed |= setting_slider(
                &mut cols[1],
                theme,
                "Arithmetic share",
                &mut arith,
                0.0..=100.0,
                5.0,
                "%",
            );
            cols[1].label(
                RichText::new(format!(
                    "Game accuracy blends {:.0}% arithmetic with {:.0}% harmonic.",
                    arith,
                    100.0 - arith
                ))
                .font(fonts::mono(9.5))
                .color(theme.text_dim.c()),
            );
            cols[1].add_space(4.0);
            changed |= setting_slider(
                &mut cols[1],
                theme,
                "Engine lines",
                &mut multipv,
                1.0..=5.0,
                1.0,
                "",
            );
            let mut mode = usize::from(use_depth);
            let budget_id = cols[1].scope_id().with("review-budget");
            if widgets::segmented(
                &mut cols[1],
                theme,
                budget_id,
                &["Time per move", "Depth per move"],
                &mut mode,
            ) {
                use_depth = mode == 1;
                changed = true;
            }
            cols[1].add_space(4.0);
            if use_depth {
                changed |= setting_slider(
                    &mut cols[1],
                    theme,
                    "Depth",
                    &mut amount,
                    6.0..=30.0,
                    1.0,
                    "",
                );
            } else {
                changed |= setting_slider(
                    &mut cols[1],
                    theme,
                    "Milliseconds",
                    &mut amount,
                    200.0..=3000.0,
                    100.0,
                    " ms",
                );
            }
            // The exact budget and width a pass would record, so the identity
            // stored with a review is never a surprise.
            let budget_now = if use_depth {
                SearchBudget::Depth(amount.round().clamp(6.0, 30.0) as u32)
            } else {
                SearchBudget::Movetime(amount.round().clamp(200.0, 3000.0) as u64)
            };
            cols[1].label(
                RichText::new(format!(
                    "{} · {} line(s) per position",
                    budget_now.label(),
                    multipv.round().clamp(1.0, 5.0) as u32
                ))
                .font(fonts::mono(9.5))
                .color(theme.text_dim.c()),
            );
        });
        if let Some(error) = &screen.config_error {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("Not saved: {error}"))
                    .font(FontId::proportional(10.5))
                    .color(theme.bad.c()),
            );
        }
    });

    cfg.thresholds = Thresholds {
        excellent_max: excellent as f64 / 100.0,
        good_max: good as f64 / 100.0,
        inaccuracy_max: inaccuracy as f64 / 100.0,
        mistake_max: mistake as f64 / 100.0,
        miss_winning_at: miss as f64 / 100.0,
        great_gap: great as f64 / 100.0,
    };
    cfg.accuracy.arithmetic_weight = arith as f64 / 100.0;
    cfg.accuracy.harmonic_weight = 1.0 - cfg.accuracy.arithmetic_weight;
    cfg.multipv = multipv.round().clamp(1.0, 5.0) as u32;
    cfg.budget = if use_depth {
        SearchBudget::Depth(amount.round().clamp(6.0, 30.0) as u32)
    } else {
        SearchBudget::Movetime(amount.round().clamp(200.0, 3000.0) as u64)
    };

    if changed {
        let valid = cfg
            .thresholds
            .validate()
            .and_then(|_| cfg.accuracy.validate());
        match valid {
            Ok(()) => {
                let profile = app.active_profile;
                let to_save = cfg.clone();
                app.spawn_db_bg(move |db| to_save.save(db, profile));
                screen.config_error = None;
                screen.config_saved = true;
            }
            Err(e) => {
                // The sliders keep their position; the profile keeps the last
                // valid set, so nothing nonsensical is ever persisted.
                screen.config_error = Some(e);
                screen.config_saved = false;
            }
        }
    }
    if changed || screen.config.is_none() || close {
        screen.config = Some(cfg);
    }
    if close {
        screen.show_settings = false;
    }
}

// ---------------------------------------------------------------------------
// Move detail: every number behind the badge
// ---------------------------------------------------------------------------

fn metric_row(ui: &mut egui::Ui, theme: &crate::theme::Theme, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .font(fonts::mono(11.0))
                    .color(theme.text.c()),
            );
        });
    });
}

fn detail_card(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    screen: &ReviewScreen,
    focus: Option<usize>,
    overlay_best: &mut bool,
    retry_start: &mut Option<usize>,
) {
    let Some(view) = screen.view.as_ref() else {
        return;
    };
    let index = focus.or_else(|| screen.ply.checked_sub(1));
    let Some(mv) = index.and_then(|i| view.moves.get(i)) else {
        return;
    };
    widgets::card(ui, theme, 12.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Move detail");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} {}", mv.move_label(), mv.san))
                        .font(fonts::mono(12.0))
                        .color(theme.text.c()),
                );
                let chip_colour = mv
                    .class
                    .map(crate::ui::badges::colour)
                    .unwrap_or(theme.text_dim.c());
                widgets::chip(ui, theme, mv.class_label(), chip_colour);
            });
        });
        ui.add_space(4.0);
        if let Some(loss) = mv.win_loss {
            metric_row(
                ui,
                theme,
                "Expected score lost",
                &format!("{:.1}%", loss * 100.0),
            );
        }
        if let Some(accuracy) = mv.accuracy {
            metric_row(ui, theme, "Move accuracy", &format!("{accuracy:.1}"));
        }
        let cfg = &view.accuracy_config;
        metric_row(
            ui,
            theme,
            "Accuracy formula",
            &format!(
                "{:.4}·e^(−{:.5}·loss) − {:.4}",
                cfg.scale, cfg.decay, cfg.offset
            ),
        );
        metric_row(
            ui,
            theme,
            "Game blend",
            &format!(
                "{:.0}% arithmetic · {:.0}% harmonic",
                cfg.arithmetic_weight * 100.0,
                cfg.harmonic_weight * 100.0
            ),
        );
        if let Some(cp) = mv.cp_before {
            let side = if mv.is_white() { "White" } else { "Black" };
            metric_row(
                ui,
                theme,
                &format!("{side} centipawns before"),
                &format!("{cp:+}"),
            );
        }
        if let Some(cp) = mv.cp_after {
            metric_row(ui, theme, "Centipawns after (new side)", &format!("{cp:+}"));
        }
        if let Some(cp) = mv.white_cp_after() {
            let share = review::expectation(cp);
            metric_row(
                ui,
                theme,
                "Win probability after",
                &format!("{:.0}% White", share * 100.0),
            );
        }
        if let Some(best) = &mv.best_san {
            let uci = mv.best_uci.as_deref().unwrap_or("");
            metric_row(ui, theme, "Engine preferred", &format!("{best} ({uci})"));
        }
        metric_row(ui, theme, "Engine", &view.engine_label);
        if !view.settings_hash.is_empty() {
            metric_row(ui, theme, "Pass identity", &view.settings_hash);
        }
        if let Some(nnue) = &view.nnue {
            metric_row(ui, theme, "Network", nnue);
        }
        if let Some(depth) = view.depth {
            metric_row(ui, theme, "Search depth (floor)", &depth.to_string());
        }
        ui.add_space(4.0);
        widgets::divider(ui, theme);
        ui.add_space(4.0);
        let t = &view.thresholds;
        widgets::section_label(ui, theme, "Thresholds in force");
        ui.label(
            RichText::new(format!(
                "excellent ≤ {:.0}% · good ≤ {:.0}% · inaccuracy ≤ {:.0}% · mistake ≤ {:.0}% · miss from {:.0}% win · great needs a {:.0}% gap",
                t.excellent_max * 100.0,
                t.good_max * 100.0,
                t.inaccuracy_max * 100.0,
                t.mistake_max * 100.0,
                t.miss_winning_at * 100.0,
                t.great_gap * 100.0,
            ))
            .font(fonts::mono(9.5))
            .color(theme.text_dim.c()),
        );
        if !mv.comment.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(&mv.comment)
                    .font(FontId::proportional(11.5))
                    .color(theme.text.c()),
            );
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let label = if *overlay_best {
                "Hide best move"
            } else {
                "Show best move"
            };
            if widgets::button(ui, theme, label, widgets::ButtonKind::Ghost).clicked() {
                *overlay_best = !*overlay_best;
            }
            if mv.class.is_some_and(Classification::is_problem)
                && widgets::button(ui, theme, "Retry this move", widgets::ButtonKind::Secondary)
                    .clicked()
            {
                *retry_start = Some(mv.ply);
            }
        });
        if view.truncated > 0 {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "{} stored move row(s) could not be replayed and are not shown.",
                    view.truncated
                ))
                .font(FontId::proportional(10.5))
                .color(theme.text_dim.c()),
            );
        }
    });
}

// ---------------------------------------------------------------------------
// Free analysis board
// ---------------------------------------------------------------------------

fn free_board(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    screen: &mut ReviewScreen,
) {
    // One coach engine, one search: the free board waits its turn rather than
    // cancelling a review pass in flight.
    let busy = screen.run.is_some() || screen.retry.as_ref().is_some_and(|r| r.request.is_some());

    let total_w = ui.available_width();
    let rail_w = (total_w * 0.36).clamp(300.0, 470.0);
    let left_w = (total_w - rail_w - widgets::GAP).max(320.0);
    let body_h = (ui.available_height() - 8.0).max(420.0);
    let window = ui.ctx().content_rect();
    let side = crate::theme::board_side(window.width(), window.height());
    let board_theme = app.board_theme();

    let locale = app.locale;
    let mut after_change = false;
    let mut analyse = false;
    let mut load_tables = false;
    let mut flip = screen.free.flip;
    let mut free_action: Option<FreeIoAction> = None;

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(left_w);
            let fen = screen.free.tree.current_fen();
            let game = Game::from_fen(&fen).unwrap_or_default();
            let turn = game.turn();
            let overlay = {
                let mut overlay = board::BoardOverlay::default();
                if !screen.free.show_hint {
                    // Hint arrow hidden with H.
                } else if let Some(uci) = screen.free.eval.as_ref().and_then(PositionEval::best_uci)
                    && let Some(mv) = chess_core::parse_uci(game.position(), uci)
                    && let (Some(from), Some(to)) =
                        (chess_core::move_from(mv), chess_core::move_to(mv))
                {
                    overlay.arrow = Some((from, to));
                }
                overlay
            };
            let mode = if busy {
                board::Mode::Locked
            } else {
                board::Mode::Play { player: turn }
            };

            widgets::card(ui, theme, 12.0, |ui| {
                ui.horizontal(|ui| {
                    widgets::chip(
                        ui,
                        theme,
                        &format!(
                            "{} to move · ply {}",
                            if turn == shakmaty::Color::White {
                                "White"
                            } else {
                                "Black"
                            },
                            screen.free.tree.ply()
                        ),
                        theme.text_dim.c(),
                    );
                    if let Some(eval) = screen.free.eval.as_ref().and_then(PositionEval::best) {
                        widgets::chip(
                            ui,
                            theme,
                            &format!("eval {}", score_text(eval.score, turn)),
                            theme.text_dim.c(),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::button(ui, theme, "Flip", widgets::ButtonKind::Ghost).clicked()
                        {
                            flip = !flip;
                        }
                        let label = if screen.free.analysing {
                            locale.pick("Analysing…", "Analyzing…")
                        } else {
                            locale.pick("Analyse", "Analyze")
                        };
                        if widgets::button(ui, theme, label, widgets::ButtonKind::Secondary)
                            .clicked()
                        {
                            analyse = true;
                        }
                    });
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - side).max(0.0) / 2.0);
                    let free = &mut screen.free;
                    let (_, action) = board::show(
                        ui,
                        &board_theme,
                        &mut screen.pieces,
                        &game,
                        flip,
                        side,
                        &mut free.board,
                        &overlay,
                        mode,
                    );
                    if let Some(board::BoardAction::Move {
                        from,
                        to,
                        promotion,
                    }) = action
                        && let Some(mv) = game.find_move(from, to, promotion)
                        && free.tree.select_or_play(mv).is_some()
                    {
                        free.board.last_move = Some((from, to));
                        free.eval = None;
                        free.probed_fen = None;
                        after_change = true;
                    }
                });
                // A promotion ask is completed below the board.
                if let Some((from, to)) = screen.free.board.pending_promotion {
                    ui.add_space(4.0);
                    let chosen = widgets::card(ui, theme, 8.0, |ui| {
                        ui.horizontal(|ui| {
                            widgets::section_label(ui, theme, "Promote to");
                            board::promotion_picker(ui, theme, &mut screen.pieces, turn, 34.0)
                        })
                        .inner
                    });
                    if let Some(role) = chosen {
                        screen.free.board.pending_promotion = None;
                        if let Some(mv) = game.find_move(from, to, Some(role))
                            && screen.free.tree.select_or_play(mv).is_some()
                        {
                            screen.free.board.last_move = Some((from, to));
                            screen.free.eval = None;
                            screen.free.probed_fen = None;
                            after_change = true;
                        }
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if widgets::icon_button(
                        ui,
                        theme,
                        "skip-back",
                        "First move",
                        widgets::ButtonKind::Ghost,
                    )
                    .clicked()
                    {
                        screen.free.tree.goto_start();
                        after_change = true;
                    }
                    if widgets::icon_button(
                        ui,
                        theme,
                        "step-back",
                        "Previous move",
                        widgets::ButtonKind::Ghost,
                    )
                    .clicked()
                        && screen.free.tree.back()
                    {
                        after_change = true;
                    }
                    if widgets::icon_button(
                        ui,
                        theme,
                        "step-forward",
                        "Next move",
                        widgets::ButtonKind::Ghost,
                    )
                    .clicked()
                        && screen.free.tree.forward()
                    {
                        after_change = true;
                    }
                    if widgets::icon_button(
                        ui,
                        theme,
                        "skip-forward",
                        "Last move",
                        widgets::ButtonKind::Ghost,
                    )
                    .clicked()
                    {
                        screen.free.tree.goto_end();
                        after_change = true;
                    }
                    ui.add_space(8.0);
                    widgets::chip(
                        ui,
                        theme,
                        &format!("{} positions explored", screen.free.tree.len()),
                        theme.text_dim.c(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::button(ui, theme, "Copy FEN", widgets::ButtonKind::Ghost)
                            .clicked()
                        {
                            let fen = screen.free.tree.current_fen();
                            ui.ctx().copy_text(fen.clone());
                            screen.free.fen_input = fen;
                            screen.free.notice = Some("FEN copied.".into());
                        }
                    });
                });
                ui.add_space(6.0);
                let mut typed_submit = false;
                ui.horizontal(|ui| {
                    let response = widgets::text_field_sized(
                        ui,
                        theme,
                        &mut screen.free.typed_move,
                        "Type a move: Nf3 or g1f3",
                        false,
                        220.0,
                    );
                    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        typed_submit = true;
                    }
                    if widgets::button(ui, theme, "Move", widgets::ButtonKind::Secondary).clicked()
                    {
                        typed_submit = true;
                    }
                });
                if typed_submit {
                    let text = screen.free.typed_move.clone();
                    if screen.free.submit_typed(&game, &text) {
                        after_change = true;
                    }
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new(screen.free.tree.current_fen())
                        .font(fonts::mono(9.5))
                        .color(theme.text_dim.c()),
                );
                if screen.free.show_best_line {
                    let text = screen
                        .free
                        .eval
                        .as_ref()
                        .and_then(PositionEval::best)
                        .map(|line| pv_san(&fen, &line.pv, 12))
                        .unwrap_or_else(|| "no engine line yet".into());
                    ui.label(
                        RichText::new(format!("Best line: {text}"))
                            .font(fonts::mono(10.0))
                            .color(theme.text.c()),
                    );
                }
            });
            ui.add_space(widgets::GAP);
            if let Some(notice) = &screen.free.notice {
                widgets::card(ui, theme, 8.0, |ui| {
                    ui.label(
                        RichText::new(notice)
                            .font(FontId::proportional(11.0))
                            .color(theme.text_dim.c()),
                    );
                });
            }
            if let Some(error) = &screen.free.error {
                widgets::card(ui, theme, 8.0, |ui| {
                    ui.label(
                        RichText::new(error)
                            .font(FontId::proportional(11.0))
                            .color(theme.bad.c()),
                    );
                });
            }
        });
        ui.add_space(widgets::GAP);
        ui.vertical(|ui| {
            ui.set_width(rail_w);
            egui::ScrollArea::vertical()
                .id_salt("free-board-rail")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut tab = screen.free.tab;
                    widgets::segmented(
                        ui,
                        theme,
                        ui.scope_id().with("free-tabs"),
                        &["Lines", "Engine", "Tables", "FEN/PGN"],
                        &mut tab,
                    );
                    if tab != screen.free.tab {
                        screen.free.tab = tab;
                    }
                    ui.add_space(widgets::GAP);
                    match screen.free.tab {
                        1 => {
                            if free_engine_tab(ui, theme, &mut screen.free, locale) {
                                after_change = true;
                            }
                        }
                        2 => load_tables = free_tables_tab(ui, theme, &mut screen.free),
                        3 => free_action = free_io_tab(ui, theme, &mut screen.free),
                        _ => free_lines_tab(ui, theme, &mut screen.free, &mut after_change),
                    }
                });
        });
    });

    screen.free.flip = flip;
    if let Some(action) = free_action {
        let job = match action {
            FreeIoAction::Fen => {
                let fen = screen.free.fen_input.clone();
                app.io_job(move || match AnalysisTree::from_fen(&fen) {
                    Ok(tree) => FreeParseResult::Fen { tree, fen },
                    Err(e) => FreeParseResult::Error(format!("That FEN did not parse: {e}")),
                })
            }
            FreeIoAction::Pgn => {
                let pgn = screen.free.pgn_input.clone();
                app.io_job(move || match AnalysisTree::from_pgn(&pgn) {
                    Ok((tree, warnings)) => FreeParseResult::Pgn { tree, warnings },
                    Err(e) => FreeParseResult::Error(format!("That PGN did not parse: {e}")),
                })
            }
        };
        screen.free.io_job = Some(job);
        ui.ctx().request_repaint();
    }
    if load_tables {
        screen.tablebase_load();
    }
    if after_change {
        screen.free.eval = None;
        screen.free.notice = None;
        if !busy {
            analyse = true;
        }
    }
    // A loaded tablebase follows the board, one probe per new position.
    if screen.free.tables.is_some() {
        let fen = screen.free.tree.current_fen();
        if screen.free.probed_fen.as_deref() != Some(fen.as_str()) {
            screen.tablebase_probe();
        }
    }
    if let Some(job) = screen.free.io_job.as_mut()
        && let Some(result) = job.poll()
    {
        screen.free.io_job = None;
        screen.apply_free_parse(result);
    }
    if analyse && !busy {
        screen.free_analyze(app);
    }
}

fn free_lines_tab(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    free: &mut FreeBoard,
    after_change: &mut bool,
) {
    widgets::card(ui, theme, 12.0, |ui| {
        widgets::section_label(ui, theme, "Explored line");
        ui.add_space(4.0);
        if free.tree.is_at_start() {
            ui.label(
                RichText::new("Start position. Play a move on the board to begin a line.")
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
        } else {
            // Every ply is a way back: clicking one makes it the position, so
            // the board follows the line the way a scoresheet does.
            let mut jump: Option<usize> = None;
            ui.horizontal_wrapped(|ui| {
                for (i, node) in free.tree.path.iter().enumerate() {
                    let info = &free.tree.nodes[*node];
                    let prefix = if i % 2 == 0 {
                        format!("{}.", i / 2 + 1)
                    } else {
                        String::new()
                    };
                    let active = i + 1 == free.tree.path.len();
                    let colour = if active {
                        theme.accent.c()
                    } else {
                        theme.text.c()
                    };
                    let label = format!("{prefix}{}", info.san);
                    if widgets::text_button(ui, theme, &label, fonts::mono(11.0), colour, active)
                        .clicked()
                    {
                        jump = Some(*node);
                    }
                }
            });
            if let Some(node) = jump
                && free.tree.goto(node)
            {
                free.eval = None;
                free.board.last_move = None;
                *after_change = true;
            }
            if let Some(node) = free.tree.current_node() {
                if !node.nags.is_empty() {
                    ui.horizontal(|ui| {
                        for nag in &node.nags {
                            widgets::chip(ui, theme, nag, theme.text_dim.c());
                        }
                    });
                }
                if !node.comment.is_empty() {
                    ui.label(
                        RichText::new(&node.comment)
                            .font(FontId::proportional(11.0))
                            .color(theme.text_dim.c()),
                    );
                }
            }
        }
        ui.add_space(8.0);
        let continuations = free.tree.continuations();
        if !continuations.is_empty() {
            ui.horizontal(|ui| {
                widgets::section_label(ui, theme, "Continue from here");
                if free.tree.has_siblings() {
                    widgets::chip(ui, theme, "branch point", theme.text_dim.c());
                }
            });
            ui.add_space(2.0);
            let mainline = free.tree.next_mainline();
            let mut chosen: Option<usize> = None;
            for node in &continuations {
                let info = &free.tree.nodes[*node];
                let mut label = info.san.clone();
                if !info.nags.is_empty() {
                    label = format!("{label}{}", info.nags.join(""));
                }
                if Some(*node) == mainline {
                    label = format!("{label} · mainline");
                }
                if widgets::button(ui, theme, &label, widgets::ButtonKind::Ghost).clicked() {
                    chosen = Some(*node);
                }
            }
            if let Some(node) = chosen {
                free.tree.select_continuation(node);
                free.eval = None;
                free.board.last_move = None;
                *after_change = true;
            }
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Every move you try is kept as a branch. The first continuation is the mainline that exports to PGN.",
            )
            .font(FontId::proportional(10.5))
            .color(theme.text_dim.c()),
        );
    });
}

fn free_engine_tab(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    free: &mut FreeBoard,
    locale: crate::locale::Locale,
) -> bool {
    let mut played = false;
    widgets::card(ui, theme, 12.0, |ui| {
        widgets::section_label(ui, theme, "Local engine");
        ui.add_space(4.0);
        if free.analysing {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Searching the current position…")
                        .font(FontId::proportional(11.5))
                        .color(theme.text_dim.c()),
                );
            });
        }
        let Some(eval) = free.eval.as_ref() else {
            ui.label(
                RichText::new(format!(
                    "No analysis yet. Press {} under the board.",
                    locale.pick("Analyse", "Analyze")
                ))
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
            );
            return;
        };
        widgets::chip(
            ui,
            theme,
            &format!("depth {}", eval.depth),
            theme.text_dim.c(),
        );
        ui.add_space(4.0);
        let fen = free.tree.current_fen();
        let turn = turn_at(&fen);
        for (rank, line) in eval.lines.iter().enumerate() {
            widgets::chip(ui, theme, &format!("#{}", rank + 1), theme.text_dim.c());
            widgets::chip(
                ui,
                theme,
                &score_text(line.score, turn),
                if rank == 0 {
                    theme.text.c()
                } else {
                    theme.text_dim.c()
                },
            );
            ui.label(
                RichText::new(pv_san(&fen, &line.pv, 10))
                    .font(fonts::mono(10.5))
                    .color(if rank == 0 {
                        theme.text.c()
                    } else {
                        theme.text_dim.c()
                    }),
            );
            ui.add_space(3.0);
        }
        ui.add_space(4.0);
        // The engine's move can be played straight onto the board, which is
        // what makes the line explorable rather than just readable.
        let best = free
            .eval
            .as_ref()
            .and_then(PositionEval::best_uci)
            .map(str::to_string);
        if let Some(uci) = best
            && widgets::button(
                ui,
                theme,
                "Play the engine's move",
                widgets::ButtonKind::Secondary,
            )
            .clicked()
            && free.tree.play_uci(&uci).is_some()
        {
            free.eval = None;
            free.board.last_move = None;
            played = true;
        }
    });
    played
}

fn free_tables_tab(ui: &mut egui::Ui, theme: &crate::theme::Theme, free: &mut FreeBoard) -> bool {
    let mut load = false;
    widgets::card(ui, theme, 12.0, |ui| {
        widgets::section_label(ui, theme, "Syzygy endgame tables");
        ui.add_space(4.0);
        ui.label(
            RichText::new("Point at a folder of .rtbw files. Probing is local and optional.")
                .font(FontId::proportional(10.5))
                .color(theme.text_dim.c()),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 84.0).max(120.0);
            widgets::text_field_sized(
                ui,
                theme,
                &mut free.tablebase_path,
                "/path/to/syzygy",
                false,
                width,
            );
            load = widgets::button(ui, theme, "Load", widgets::ButtonKind::Secondary).clicked();
        });
        ui.add_space(4.0);
        match (&free.tablebase, free.tables.is_some()) {
            (Some(report), _) => {
                widgets::chip(
                    ui,
                    theme,
                    &format!("{} pieces", report.pieces),
                    theme.text_dim.c(),
                );
                ui.label(
                    RichText::new(format!("Side to move: {}", report.outcome))
                        .font(FontId::proportional(12.0))
                        .color(theme.text.c()),
                );
                if let Some((san, uci)) = &report.best {
                    ui.label(
                        RichText::new(format!("Best: {san} ({uci})"))
                            .font(fonts::mono(11.0))
                            .color(theme.text.c()),
                    );
                }
                if let Some(metric) = &report.metric {
                    ui.label(
                        RichText::new(metric)
                            .font(fonts::mono(10.5))
                            .color(theme.text_dim.c()),
                    );
                }
            }
            (None, true) => {
                ui.label(
                    RichText::new("Tables are loaded; this position has no probe result yet.")
                        .font(FontId::proportional(11.0))
                        .color(theme.text_dim.c()),
                );
            }
            (None, false) => {
                ui.label(
                    RichText::new("No tables loaded. The free board works without them.")
                        .font(FontId::proportional(11.0))
                        .color(theme.text_dim.c()),
                );
            }
        }
        if let Some(error) = &free.tablebase_error {
            ui.label(
                RichText::new(error)
                    .font(FontId::proportional(10.5))
                    .color(theme.bad.c()),
            );
        }
    });
    load
}

/// What the FEN/PGN tab asked the caller to parse off-thread.
enum FreeIoAction {
    Fen,
    Pgn,
}

fn free_io_tab(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    free: &mut FreeBoard,
) -> Option<FreeIoAction> {
    let mut action = None;
    let parsing = free.io_job.is_some();
    widgets::card(ui, theme, 12.0, |ui| {
        widgets::section_label(ui, theme, "FEN");
        ui.add_space(4.0);
        widgets::text_field(ui, theme, &mut free.fen_input, "Paste a FEN", false);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let fen_label = if parsing { "Loading…" } else { "Load FEN" };
            if widgets::button(ui, theme, fen_label, widgets::ButtonKind::Secondary).clicked()
                && !parsing
            {
                action = Some(FreeIoAction::Fen);
            }
            if widgets::button(ui, theme, "Fill current FEN", widgets::ButtonKind::Ghost).clicked()
            {
                free.fen_input = free.tree.current_fen();
            }
        });
        ui.add_space(8.0);
        widgets::divider(ui, theme);
        ui.add_space(6.0);
        widgets::section_label(ui, theme, "PGN");
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Import keeps comments, NAGs and nested variations. Export writes them back.",
            )
            .font(FontId::proportional(10.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(4.0);
        let width = ui.available_width();
        widgets::text_area(ui, theme, &mut free.pgn_input, 10, fonts::mono(10.0), width);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let pgn_label = if parsing {
                "Importing…"
            } else {
                "Import PGN"
            };
            if widgets::button(ui, theme, pgn_label, widgets::ButtonKind::Secondary).clicked()
                && !parsing
            {
                action = Some(FreeIoAction::Pgn);
            }
            if widgets::button(ui, theme, "Export tree", widgets::ButtonKind::Ghost).clicked() {
                let pgn = free
                    .tree
                    .to_pgn(&PgnTags::with_players("Player", "Analysis"));
                free.pgn_input = pgn.clone();
                free.notice = Some("Whole explored tree exported as PGN.".into());
                ui.ctx().copy_text(pgn);
            }
        });
        if parsing {
            ui.label(
                RichText::new("Parsing in the background…")
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{StoredReview, StoredReviewMove};

    // Fool's mate: mate on the fourth ply, so the replay's final position can
    // be checked against the rules rather than trusted from the stored rows.
    const PGN: &str = "[White \"Player\"]\n[Black \"Pawn Sprout\"]\n[Result \"0-1\"]\n\n\
        1. f3 e5 2. g4 Qh4# 0-1";

    #[test]
    fn invalidating_games_marks_the_list_and_explorer_stale() {
        let mut screen = ReviewScreen {
            games_loaded: true,
            auto_selected: true,
            ..Default::default()
        };
        screen.explorer.loaded = true;
        screen.invalidate_games();
        assert!(!screen.games_loaded);
        assert!(!screen.explorer.loaded);
        assert!(!screen.auto_selected);
        assert!(!screen.games_reload_after_job);

        // While a read is in flight the invalidation is remembered so its
        // result is not accepted as current; an open game stays open.
        let (_tx, rx) = std::sync::mpsc::channel();
        screen.games_loaded = true;
        screen.selected = Some(7);
        screen.auto_selected = true;
        screen.games_job = Some(Job::pending(rx));
        screen.invalidate_games();
        assert!(screen.games_reload_after_job);
        assert!(!screen.games_loaded);
        assert_eq!(screen.selected, Some(7));
        assert!(screen.auto_selected);
    }

    fn stored() -> StoredReview {
        StoredReview {
            id: 9,
            engine_name: "Stockfish".into(),
            engine_version: "19".into(),
            nnue: Some("nn-1111.nnue".into()),
            settings_hash: "review|Stockfish 19|multipv=3|movetime=700".into(),
            accuracy_white: Some(88.5),
            accuracy_black: Some(71.0),
            depth: Some(14),
            created_at: 0,
            thresholds: None,
            accuracy_config: None,
        }
    }

    #[allow(clippy::too_many_arguments)] // builds one fixture row with independent column values.
    fn row(
        ply: usize,
        san: &str,
        class: &str,
        cp_before: i32,
        cp_after: i32,
        win_loss: f64,
        accuracy: f64,
        best: &str,
    ) -> StoredReviewMove {
        StoredReviewMove {
            ply,
            san: san.into(),
            classification: Some(class.into()),
            cp_before: Some(cp_before),
            cp_after: Some(cp_after),
            win_loss: Some(win_loss),
            accuracy: Some(accuracy),
            best_move: Some(best.into()),
            comment: Some(format!("{san} played.")),
            themes: Vec::new(),
            alternatives: Vec::new(),
        }
    }

    /// The same rows a real pass wrote, in the order the pipeline writes them.
    fn rows() -> Vec<StoredReviewMove> {
        vec![
            row(0, "f3", "best", 20, -15, 0.002, 99.6, "f2f3"),
            row(1, "e5", "book", -15, -5, 0.004, 98.2, "e7e5"),
            row(2, "g4", "inaccuracy", -5, 30, 0.041, 81.0, "d2d4"),
            // Black is only slightly better before Qh4; the stored numbers say
            // nothing about the mate, which is exactly what the blunder shows.
            row(3, "Qh4", "blunder", 30, 1500, 0.520, 12.4, "g8f6"),
        ]
    }

    #[test]
    fn a_stored_pass_rebuilds_every_number_without_an_engine() {
        let view = ReviewView::from_stored(PGN, &stored(), &rows()).expect("stored view");
        assert!(view.stored);
        assert_eq!(view.plies(), 4);
        // Position before the game, then after each move.
        assert_eq!(view.fens.len(), 5);
        assert_eq!(view.last_ply(), 4);
        assert_eq!(view.truncated, 0);
        assert_eq!(view.accuracy_white, Some(88.5));
        assert_eq!(view.moves[0].class, Some(Classification::Best));
        assert_eq!(view.moves[1].class, Some(Classification::Book));
        assert_eq!(view.moves[2].class, Some(Classification::Inaccuracy));
        assert_eq!(view.moves[3].class, Some(Classification::Blunder));
        // Stored cp values are from the mover's point of view; the view also
        // exposes the white-relative form the graph needs.
        assert_eq!(
            view.moves
                .iter()
                .map(ViewMove::white_cp_before)
                .collect::<Vec<_>>(),
            vec![Some(20), Some(15), Some(-5), Some(-30)]
        );
        assert_eq!(
            view.moves
                .iter()
                .map(ViewMove::white_cp_after)
                .collect::<Vec<_>>(),
            vec![Some(15), Some(-5), Some(-30), Some(1500)]
        );
        assert_eq!(view.moves[3].best_san.as_deref(), Some("Nf6"));
        // The replayed positions are real, not stored strings to trust blindly.
        assert!(view.position_at(4).position().is_checkmate());
        // The per-frame FEN lookup agrees with a full replay at every ply.
        for ply in 0..=view.last_ply() {
            assert_eq!(view.game_at(ply).fen(), view.position_at(ply).fen());
        }
        // Virtualized move-list rows cover every move exactly once.
        let mut covered: Vec<usize> = Vec::new();
        for (first, second) in view.move_rows() {
            covered.push(first);
            if let Some(second) = second {
                covered.push(second);
            }
        }
        assert_eq!(covered, (0..view.moves.len()).collect::<Vec<_>>());
        assert_eq!(view.moves[2].move_label(), "2.");
        assert_eq!(view.moves[3].move_label(), "2...");
    }

    #[test]
    fn an_unknown_stored_key_is_shown_instead_of_guessed() {
        let mut rows = rows();
        rows[2].classification = Some("reserved_for_a_later_build".into());
        let view = ReviewView::from_stored(PGN, &stored(), &rows).expect("stored view");
        assert_eq!(view.moves[2].class, None);
        assert_eq!(
            view.moves[2].raw_class.as_deref(),
            Some("reserved_for_a_later_build")
        );
        assert_eq!(view.moves[2].class_label(), "reserved_for_a_later_build");
    }

    #[test]
    fn a_row_that_no_longer_replays_truncates_honestly() {
        let mut rows = rows();
        rows[2].san = "Qd8".into();
        let view = ReviewView::from_stored(PGN, &stored(), &rows).expect("stored view");
        assert_eq!(view.moves.len(), 2);
        assert_eq!(view.truncated, 2);
        // The two rows that replay still carry their numbers.
        assert_eq!(view.moves[1].san, "e5");
    }

    #[test]
    fn the_evaluation_series_uses_the_stored_numbers() {
        let view = ReviewView::from_stored(PGN, &stored(), &rows()).expect("stored view");
        let series = eval_series(&view);
        assert_eq!(series.len(), 5);
        assert!((series[0] - review::expectation(20) as f32).abs() < 1e-6);
        assert!((series[1] - review::expectation(15) as f32).abs() < 1e-6);
        assert!((series[4] - review::expectation(1500) as f32).abs() < 1e-6);
        assert!(series.iter().all(|v| (0.0..=1.0).contains(v)));
    }

    #[test]
    fn key_moments_point_at_the_problems_only() {
        let view = ReviewView::from_stored(PGN, &stored(), &rows()).expect("stored view");
        // The blunder lost the most, the inaccuracy second; best and book are
        // not problems and never appear.
        assert_eq!(view.key_moments(), vec![2, 3]);
    }

    #[test]
    fn shift_arrows_step_between_key_moments_and_r_retries_the_nearest_problem() {
        let view = ReviewView::from_stored(PGN, &stored(), &rows()).expect("stored view");
        let moments = view.key_moments();
        assert_eq!(key_moment_target(&moments, 0, 1), Some((3, 2)));
        assert_eq!(key_moment_target(&moments, 3, 1), Some((4, 3)));
        assert_eq!(key_moment_target(&moments, 4, 1), None);
        assert_eq!(key_moment_target(&moments, 4, -1), Some((3, 2)));
        assert_eq!(key_moment_target(&moments, 3, -1), None);
        assert_eq!(nearest_problem_index(&view, 0), Some(2));
        assert_eq!(nearest_problem_index(&view, 3), Some(2));
        assert_eq!(nearest_problem_index(&view, 4), Some(3));
    }

    #[test]
    fn a_principal_variation_renders_in_san_and_stops_at_a_bad_move() {
        let start = Game::new().fen();
        let pv = vec!["e2e4".to_string(), "e7e5".to_string(), "g1f3".to_string()];
        assert_eq!(pv_san(&start, &pv, 8), "e4 e5 Nf3");
        let broken = vec!["e2e4".to_string(), "e7e5".to_string(), "e2e4".to_string()];
        assert_eq!(pv_san(&start, &broken, 8), "e4 e5");
        assert_eq!(pv_san("not a fen", &pv, 2), "e2e4 e7e5");
    }

    #[test]
    fn a_retry_of_the_engine_move_grades_best_and_a_blunder_grades_blunder() {
        let view = ReviewView::from_stored(PGN, &stored(), &rows()).expect("stored view");
        // The retry happens in the position before the blunder.
        let mut retry = RetryState::new(&view, 3).expect("retry state");
        assert_eq!(retry.fen, view.fens[3]);

        retry.attempt = Some("g8f6".into());
        let best = SearchInfo {
            depth: 12,
            score: Some(Score::Cp(0)),
            ..Default::default()
        };
        let result = judge_attempt(&view, &retry, &best).expect("graded attempt");
        assert_eq!(result.class, Classification::Best);
        assert_eq!(result.better_san.as_deref(), Some("Nf6"));
        assert!(result.paragraphs[0].contains("Nf6"));

        // A different legal move that hands White the game is a blunder.
        let mut retry = RetryState::new(&view, 3).expect("retry state");
        retry.attempt = Some("h7h5".into());
        let lost = SearchInfo {
            depth: 12,
            score: Some(Score::Cp(1200)),
            ..Default::default()
        };
        let result = judge_attempt(&view, &retry, &lost).expect("graded attempt");
        assert_eq!(result.class, Classification::Blunder);
        assert!(result.loss > 0.5);
    }

    fn app_with_reviewed_game() -> (App, i64) {
        let mut app = crate::app::test_support::test_app();
        let profile = app.active_profile;
        let game = crate::data::NewGame {
            white: "Player",
            black: "Pawn Sprout",
            white_elo: None,
            black_elo: None,
            result: "0-1",
            time_control: Some("600"),
            eco: None,
            opening: None,
            played_at: 1_700_000_000,
            pgn: PGN,
            time_class: Some("blitz"),
            player_colour: Some("white"),
        };
        let id = app.db.save_game(profile, &game).expect("save game");
        let stored_rows = rows();
        let moves: Vec<crate::data::ReviewMoveInput> = stored_rows
            .iter()
            .map(|m| crate::data::ReviewMoveInput {
                ply: m.ply,
                san: &m.san,
                classification: m.classification.as_deref().unwrap_or("good"),
                cp_before: m.cp_before,
                cp_after: m.cp_after,
                win_loss: m.win_loss,
                accuracy: m.accuracy,
                best_move: m.best_move.as_deref(),
                comment: m.comment.as_deref(),
                themes: None,
                alternatives: None,
            })
            .collect();
        let input = crate::data::ReviewInput {
            engine_name: "Stockfish",
            engine_version: "19",
            nnue: None,
            settings_hash: "test-settings",
            accuracy_white: Some(88.5),
            accuracy_black: Some(71.0),
            depth: Some(14),
            thresholds: None,
            accuracy_config: None,
            moves,
        };
        app.db
            .save_review(profile, id, &input)
            .expect("save review");
        (app, id)
    }

    #[test]
    fn opening_at_a_ply_lands_there_and_navigates_to_review() {
        let (mut app, id) = app_with_reviewed_game();
        let mut screen = ReviewScreen {
            autoplay: true,
            ..Default::default()
        };
        screen.open_at(&mut app, id, 2);
        assert_eq!(screen.selected, Some(id));
        assert_eq!(screen.jump_to_ply, Some(2));
        assert!(!screen.autoplay);
        app.review = Some(screen);
        app.navigate(Route::GameReview, &egui::Context::default());
        assert_eq!(app.route, Route::GameReview);

        let mut screen = app.review.take().expect("review screen");
        screen.poll_io(&mut app);
        assert_eq!(screen.selected, Some(id));
        assert!(screen.view.is_some());
        assert_eq!(screen.ply, 2);
        assert_eq!(screen.jump_to_ply, None);
        assert!(!screen.autoplay);
    }

    #[test]
    fn opening_past_the_end_clamps_to_the_last_ply() {
        let (mut app, id) = app_with_reviewed_game();
        let mut screen = ReviewScreen::default();
        screen.open_at(&mut app, id, 999);
        screen.poll_io(&mut app);
        let last = screen.view.as_ref().expect("view").last_ply();
        assert_eq!(last, 4);
        assert_eq!(screen.ply, last);
        assert_eq!(screen.jump_to_ply, None);

        // Without a target the screen still opens on the final position.
        screen.open_game(&mut app, id);
        screen.poll_io(&mut app);
        assert_eq!(screen.ply, last);
        assert_eq!(screen.jump_to_ply, None);
    }

    #[test]
    fn a_pending_jump_applies_when_the_pass_finishes() {
        let mut screen = ReviewScreen {
            jump_to_ply: Some(2),
            autoplay: true,
            ..Default::default()
        };
        screen.settle_ply(4);
        assert_eq!(screen.ply, 2);
        assert!(!screen.autoplay);
        assert_eq!(screen.jump_to_ply, None);

        let mut screen = ReviewScreen {
            jump_to_ply: Some(99),
            ..Default::default()
        };
        screen.settle_ply(4);
        assert_eq!(screen.ply, 4);

        let mut screen = ReviewScreen::default();
        screen.settle_ply(4);
        assert_eq!(screen.ply, 4);
    }
}
