//! Screen 9: Openings and Endgames (Step 9).
//!
//! The Openings tab is a three-column workspace: the opening or repertoire
//! tree on the left, the board in the centre, and the evidence or current line
//! card on the right. Explore, Build and Train share that frame.
//!
//! All database, file, parsing and decompression work runs through
//! [`crate::jobs`] or the database worker; this module only draws state that
//! has already arrived. Every statistic shown comes from the offline pack and
//! every verdict comes from the coach engine or the overall cached evaluation.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use egui::{Align, CornerRadius, Layout, RichText, ScrollArea, Sense, Ui, vec2};
use shakmaty::Color as PieceColour;

use crate::app::App;
use crate::app::shell::page_header;
use crate::assets::fonts;
use crate::assets::pieces::PieceArt;
use crate::chess_core::Game;
use crate::data::openings::{
    CachedEval, OpeningLibraryRow, OpeningStats, PackInfo, Repertoire, RepertoireLine,
    RepertoireLineInput,
};
use crate::engine::{AnalyzeRequest, EngineEvent, EngineRole, Score, SearchInfo};
use crate::jobs::Job;
use crate::learn::library::{self, OpeningLibrary};
use crate::learn::opening_pack::{BAND_ALL, BAND_HIGH, BAND_LOW, BAND_MID};
use crate::learn::repertoire::{
    BookLineRef, BuildRequest, BuiltRepertoire, PlayerColour, RepertoireSuggestion, ReviewedMove,
    SUGGEST_WIN_LOSS, build_repertoire, export_course_manifest, export_pgn, nearest_band,
    suggest_changes,
};
use crate::learn::srs::{DAY_SECS, SrsCard};
use crate::learn::trainer::{
    DeviationVerdict, PendingDeviation, SubmitResult, TrainerLine, TrainerMode, TrainerSession,
    judge_deviation, player_win_share,
};
use crate::ui::board::{self, BoardAction, BoardOverlay, BoardState, Mode};
use crate::ui::widgets::{self, ButtonKind};

/// Explorer coach search depth. Shallow enough for a fast verdict, deep enough
/// to see one-move tactics.
const EXPLORER_EVAL_DEPTH: u32 = 14;
/// Depth for a background repertoire evaluation.
const QUEUE_EVAL_DEPTH: u32 = 10;
/// Depth for the two deviation searches.
const DEVIATION_DEPTH: u32 = 12;
/// How many building families are listed at once. The library has thousands of
/// rows, so the list is filtered and capped rather than dumped in full.
const FAMILY_RESULTS: usize = 40;
/// Standalone pack file searched in the bundled asset directories.
const PACK_FILE: &str = "lichess_2013-01.sqlite";

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn band_name(band: u8) -> &'static str {
    match band {
        BAND_LOW => "Under 1400",
        BAND_MID => "1400 to 1900",
        BAND_HIGH => "Above 1900",
        _ => "All ratings",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Workspace {
    Explore,
    Build,
    Train,
}

impl Workspace {
    fn index(self) -> usize {
        match self {
            Self::Explore => 0,
            Self::Build => 1,
            Self::Train => 2,
        }
    }

    fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Build,
            2 => Self::Train,
            _ => Self::Explore,
        }
    }
}

/// Key actions forwarded from the global shortcut handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrainingKey {
    Enter,
    Hint,
    Retry,
    Toggle,
    Rate(u8),
}

type LibraryJob = Job<(Vec<OpeningLibraryRow>, usize, OpeningLibrary)>;
type StatsJob = Job<Result<(u64, u8, Result<OpeningStats, String>), String>>;
type EvalCacheJob = Job<Result<(u64, Option<CachedEval>), String>>;
type LinesJob = Job<Result<(Vec<Repertoire>, Vec<RepertoireLine>), String>>;
type BuildJob = Job<Result<BuiltRepertoire, String>>;
type SaveJob = Job<Result<(i64, usize), String>>;
type ExportJob = Job<Result<String, String>>;
type CacheFilterJob = Job<Result<Vec<(u64, String)>, String>>;
type SuggestionsJob = Job<Result<Vec<RepertoireSuggestion>, String>>;
type ImportPackJob = Job<Result<(Option<PackInfo>, String), String>>;

/// Result of the one-time seed job: imported rows and the available pack.
#[derive(Default)]
struct SeedOutcome {
    pack: Option<PackInfo>,
    error: Option<String>,
    imported_rows: usize,
}

/// Engine-side state for one deviation awaiting its two coach searches.
struct DeviationWork {
    pending: PendingDeviation,
    player_white: bool,
    white_to_move: bool,
    expected_id: Option<u64>,
    played_id: Option<u64>,
    expected_done: bool,
    played_done: bool,
    expected_info: Option<SearchInfo>,
    played_info: Option<SearchInfo>,
    error: Option<String>,
}

/// One explorer coach evaluation in flight.
struct ExplorerEvalWork {
    id: u64,
    hash: u64,
    fen: String,
    info: Option<SearchInfo>,
}

/// One background repertoire evaluation in flight.
struct QueueEvalWork {
    id: u64,
    hash: u64,
    fen: String,
    info: Option<SearchInfo>,
}

/// Screen state kept between frames.
pub struct TrainingUi {
    tab: usize,
    workspace: Workspace,
    pieces: PieceArt,
    pieces_rev: Option<u64>,
    board: BoardState,
    flip: bool,

    // Seeding and the offline pack.
    library_started: bool,
    library_job: Option<LibraryJob>,
    library: Option<Arc<OpeningLibrary>>,
    library_skipped: usize,
    seed_job: Option<Job<Result<SeedOutcome, String>>>,
    seeded: bool,
    pack_info: Option<PackInfo>,
    pack_error: Option<String>,
    import_pack_job: Option<ImportPackJob>,

    // Explorer.
    history: Vec<String>,
    future: Vec<String>,
    explorer_band: u8,
    explorer_key: Option<(u64, u8)>,
    stats_job: Option<StatsJob>,
    stats: OpeningStats,
    stats_loading: bool,
    eval_cache_job: Option<EvalCacheJob>,
    eval: Option<CachedEval>,
    eval_checked: Option<u64>,
    explorer_eval: Option<ExplorerEvalWork>,
    explorer_eval_error: Option<String>,

    // Builder.
    colour: PlayerColour,
    family_search: String,
    family: Option<OpeningLibraryRow>,
    build_band: u8,
    build_depth: f32,
    build_job: Option<BuildJob>,
    built: Option<BuiltRepertoire>,
    saved_id: Option<i64>,
    save_job: Option<SaveJob>,
    export_job: Option<ExportJob>,
    notice: Option<(String, bool)>,
    cache_filter_job: Option<CacheFilterJob>,
    eval_queue: VecDeque<(u64, String)>,
    eval_total: usize,
    eval_done: usize,
    eval_active: Option<QueueEvalWork>,

    // Repertoires and lines.
    reload_lines: bool,
    lines_job: Option<LinesJob>,
    repertoires: Vec<Repertoire>,
    lines: Vec<RepertoireLine>,
    due_count: usize,
    preview_line: Option<i64>,
    suggestions_stale: bool,
    suggestions_job: Option<SuggestionsJob>,
    suggestions: Vec<RepertoireSuggestion>,

    // Trainer.
    mode_idx: usize,
    timer_on: bool,
    timer_secs: f32,
    /// One line chosen from the Today plan, or every line when `None`.
    focus_line: Option<i64>,
    /// Start the session as soon as the repertoire lines have loaded.
    pending_start: bool,
    session: Option<TrainerSession>,
    stored_cards: HashMap<i64, SrsCard>,
    hint_shown: bool,
    hint_key: Option<(usize, usize)>,
    last_verdict: Option<(DeviationVerdict, String)>,
    deviation_work: Option<DeviationWork>,
    deviation_error: Option<String>,
    last_frame_secs: Option<f64>,
    tick_accum: f64,
}

impl Default for TrainingUi {
    fn default() -> Self {
        Self {
            tab: 0,
            workspace: Workspace::Explore,
            pieces: PieceArt::new(),
            pieces_rev: None,
            board: BoardState::default(),
            flip: false,
            library_started: false,
            library_job: None,
            library: None,
            library_skipped: 0,
            seed_job: None,
            seeded: false,
            pack_info: None,
            pack_error: None,
            import_pack_job: None,
            history: Vec::new(),
            future: Vec::new(),
            explorer_band: BAND_MID,
            explorer_key: None,
            stats_job: None,
            stats: OpeningStats::default(),
            stats_loading: false,
            eval_cache_job: None,
            eval: None,
            eval_checked: None,
            explorer_eval: None,
            explorer_eval_error: None,
            colour: PlayerColour::White,
            family_search: String::new(),
            family: None,
            build_band: BAND_MID,
            build_depth: 14.0,
            build_job: None,
            built: None,
            saved_id: None,
            save_job: None,
            export_job: None,
            notice: None,
            cache_filter_job: None,
            eval_queue: VecDeque::new(),
            eval_total: 0,
            eval_done: 0,
            eval_active: None,
            reload_lines: false,
            lines_job: None,
            repertoires: Vec::new(),
            lines: Vec::new(),
            due_count: 0,
            preview_line: None,
            suggestions_stale: false,
            suggestions_job: None,
            suggestions: Vec::new(),
            mode_idx: 0,
            timer_on: false,
            timer_secs: 60.0,
            focus_line: None,
            pending_start: false,
            session: None,
            stored_cards: HashMap::new(),
            hint_shown: false,
            hint_key: None,
            last_verdict: None,
            deviation_work: None,
            deviation_error: None,
            last_frame_secs: None,
            tick_accum: 0.0,
        }
    }
}

impl TrainingUi {
    /// Release in-flight screen work when the route changes. The caller has
    /// already stopped the coach engine.
    /// Harness-only: true once first-use seeding, library parsing, pack
    /// import and the explorer reads have settled, so no worker job is in
    /// flight while frame cost is measured.
    pub(crate) fn perf_ready(&self) -> bool {
        self.seeded
            && self.pack_info.is_some()
            && self.library.is_some()
            && self.seed_job.is_none()
            && self.import_pack_job.is_none()
            && self.lines_job.is_none()
            && !self.reload_lines
            && self.stats_job.is_none()
            && self.eval_cache_job.is_none()
            && !self.stats_loading
            && self.eval_checked.is_some()
    }

    /// Harness-only: select the Train workspace and Drill mode so the
    /// scenario measures a running session without a pointer click.
    pub(crate) fn perf_prepare_drill(&mut self) {
        self.workspace = Workspace::Train;
        self.mode_idx = 1;
    }

    /// Harness-only: select the Train workspace and Learn mode.
    pub(crate) fn perf_prepare_learn(&mut self) {
        self.workspace = Workspace::Train;
        self.mode_idx = 0;
    }

    /// Harness-only: whether a training session is currently active.
    pub(crate) fn perf_has_active_session(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.is_active())
    }

    /// Harness-only: select the Endgames tab.
    pub(crate) fn perf_prepare_endgames(&mut self) {
        self.tab = 1;
    }

    pub fn on_leave(&mut self) {
        self.deviation_work = None;
        self.explorer_eval = None;
        self.eval_active = None;
        self.last_frame_secs = None;
        if let Some(session) = self.session.as_mut() {
            session.dismiss_deviation();
        }
    }

    fn sync_pieces(&mut self, app: &App) {
        if self.pieces_rev != Some(app.pieces_revision) {
            self.pieces.set_sources(app.piece_sources());
            self.pieces_rev = Some(app.pieces_revision);
        }
    }

    fn recompute_due(&mut self, now: i64) {
        self.due_count = self
            .lines
            .iter()
            .filter(|l| l.card.due_at.is_none_or(|due| due <= now))
            .count();
    }

    fn explorer_position(&self) -> (u64, String, bool) {
        let game = replay_uci(&self.history);
        let white_to_move = game.turn() == PieceColour::White;
        (game.hash(), game.fen(), white_to_move)
    }

    fn current_game(&self) -> Game {
        match self.workspace {
            Workspace::Explore => replay_uci(&self.history),
            Workspace::Train => {
                if let Some(session) = self.session.as_ref() {
                    replay_uci(&session.visible_moves())
                } else if let Some(id) = self.preview_line
                    && let Some(line) = self.lines.iter().find(|l| l.id == id)
                {
                    replay_uci(&line.moves)
                } else {
                    Game::new()
                }
            }
            Workspace::Build => Game::new(),
        }
    }

    /// Launch the first-use jobs: parse the embedded library off-thread and
    /// import the pack and library into the profile database.
    fn ensure_jobs(&mut self, app: &mut App) {
        if !self.library_started && self.library.is_none() && self.library_job.is_none() {
            self.library_started = true;
            self.library_job = Some(app.io_job(|| {
                let (rows, skipped) = library::load_embedded();
                let index = OpeningLibrary::build(rows.clone());
                (rows, skipped, index)
            }));
        }
        if self.reload_lines && self.lines_job.is_none() {
            self.reload_lines = false;
            let profile = app.active_profile;
            self.lines_job = Some(app.db_job(move |db| {
                let reps = db
                    .repertoires(profile)
                    .map_err(|e| format!("Could not read repertoires: {e}"))?;
                let lines = db
                    .all_repertoire_lines(profile)
                    .map_err(|e| format!("Could not read repertoire lines: {e}"))?;
                Ok((reps, lines))
            }));
        }
        if self.suggestions_stale
            && self.suggestions_job.is_none()
            && self.workspace == Workspace::Build
            && !self.lines.is_empty()
        {
            self.suggestions_stale = false;
            let profile = app.active_profile;
            let lines = self.lines.clone();
            self.suggestions_job = Some(app.db_job(move |db| {
                let data = db
                    .load_analytics(profile)
                    .map_err(|e| format!("Could not read reviewed games: {e}"))?;
                let mut reviewed = Vec::new();
                for game in &data.games {
                    let Some(review) = game.review.as_ref() else {
                        continue;
                    };
                    let replayed = library::replay_movetext(&game.pgn);
                    for mv in &review.moves {
                        let Some(loss) = mv.win_loss else { continue };
                        if loss <= SUGGEST_WIN_LOSS || mv.ply >= replayed.len() {
                            continue;
                        }
                        let (uci, san) = &replayed[mv.ply];
                        reviewed.push(ReviewedMove {
                            game_id: game.id,
                            game_label: format!("{} vs {}", game.white, game.black),
                            ply: mv.ply,
                            san: san.clone(),
                            uci: uci.clone(),
                            win_loss: loss,
                            prefix: replayed[..mv.ply].iter().map(|(u, _)| u.clone()).collect(),
                        });
                    }
                }
                let books: Vec<BookLineRef> = lines
                    .iter()
                    .map(|l| BookLineRef::from_ucis(l.id, l.name.clone(), l.moves.clone()))
                    .collect();
                Ok(suggest_changes(&reviewed, &books, SUGGEST_WIN_LOSS))
            }));
        }
    }

    /// Make sure the explorer has statistics and a cached evaluation for the
    /// position on the board.
    fn ensure_explorer(&mut self, app: &mut App) {
        if self.workspace != Workspace::Explore || self.pack_info.is_none() {
            return;
        }
        let (hash, _fen, _white_to_move) = self.explorer_position();
        let key = (hash, self.explorer_band);
        if self.explorer_key == Some(key) {
            return;
        }
        self.explorer_key = Some(key);
        self.stats = OpeningStats::default();
        self.stats_loading = true;
        self.eval = None;
        self.eval_checked = None;
        self.explorer_eval_error = None;
        let band = self.explorer_band;
        self.stats_job = Some(app.db_job(move |db| {
            let result = db
                .opening_stats(hash, band)
                .map_err(|e| format!("Could not read explorer statistics: {e}"));
            Ok((hash, band, result))
        }));
        self.eval_cache_job = Some(app.db_job(move |db| {
            let eval = db
                .cached_opening_eval(hash)
                .map_err(|e| format!("Could not read the cached evaluation: {e}"))?;
            Ok((hash, eval))
        }));
    }

    fn poll_jobs(&mut self, app: &mut App, now: i64) {
        if let Some(mut job) = self.library_job.take() {
            match job.poll() {
                Some((rows, skipped, index)) => {
                    self.library = Some(Arc::new(index));
                    self.library_skipped = skipped;
                    self.seed_job = Some(app.db_job(move |db| import_to_profile(db, rows)));
                }
                None => self.library_job = Some(job),
            }
        }
        if let Some(mut job) = self.seed_job.take() {
            match job.poll() {
                Some(Ok(outcome)) => {
                    self.seeded = true;
                    self.pack_info = outcome.pack;
                    self.pack_error = outcome.error;
                    if self.pack_info.is_some() {
                        self.reload_lines = true;
                        self.explorer_key = None;
                    }
                }
                Some(Err(err)) => {
                    self.seeded = true;
                    self.pack_error = Some(err);
                }
                None => self.seed_job = Some(job),
            }
        }
        if let Some(mut job) = self.import_pack_job.take() {
            match job.poll() {
                Some(Ok((info, note))) => {
                    self.notice = Some((note, true));
                    if info.is_some() {
                        self.pack_info = info;
                        self.pack_error = None;
                        self.explorer_key = None;
                        self.reload_lines = true;
                    }
                }
                Some(Err(err)) => self.notice = Some((err, false)),
                None => self.import_pack_job = Some(job),
            }
        }
        if let Some(mut job) = self.lines_job.take() {
            match job.poll() {
                Some(Ok((reps, lines))) => {
                    self.repertoires = reps;
                    self.lines = lines;
                    self.stored_cards = self.lines.iter().map(|l| (l.id, l.card.clone())).collect();
                    self.recompute_due(now);
                    self.suggestions_stale = true;
                    if let Some(session) = self.session.as_ref()
                        && session.lines.is_empty()
                    {
                        self.session = None;
                    }
                }
                Some(Err(err)) => self.notice = Some((err, false)),
                None => self.lines_job = Some(job),
            }
        }
        if let Some(mut job) = self.suggestions_job.take() {
            match job.poll() {
                Some(Ok(list)) => self.suggestions = list,
                Some(Err(_)) => self.suggestions_stale = true,
                None => self.suggestions_job = Some(job),
            }
        }
        if let Some(mut job) = self.stats_job.take() {
            match job.poll() {
                Some(Ok((hash, band, result))) => {
                    if self.explorer_key == Some((hash, band)) {
                        self.stats_loading = false;
                        match result {
                            Ok(stats) => self.stats = stats,
                            Err(err) => {
                                self.notice = Some((err, false));
                                self.stats = OpeningStats::default();
                            }
                        }
                    }
                }
                Some(Err(err)) => {
                    self.stats_loading = false;
                    self.notice = Some((err, false));
                }
                None => self.stats_job = Some(job),
            }
        }
        if let Some(mut job) = self.eval_cache_job.take() {
            match job.poll() {
                Some(Ok((hash, eval))) => {
                    let current = self.explorer_position().0;
                    if hash == current {
                        self.eval_checked = Some(hash);
                        self.eval = eval;
                    }
                }
                Some(Err(err)) => self.explorer_eval_error = Some(err),
                None => self.eval_cache_job = Some(job),
            }
        }
        if let Some(mut job) = self.build_job.take() {
            match job.poll() {
                Some(Ok(built)) => {
                    self.notice = Some((
                        format!(
                            "Built {} lines for {}. {} gaps flagged.",
                            built.lines.len(),
                            built.family,
                            built.gaps.len()
                        ),
                        true,
                    ));
                    self.saved_id = None;
                    self.start_eval_queue(app, &built);
                    self.built = Some(built);
                }
                Some(Err(err)) => self.notice = Some((err, false)),
                None => self.build_job = Some(job),
            }
        }
        if let Some(mut job) = self.save_job.take() {
            match job.poll() {
                Some(Ok((id, count))) => {
                    self.saved_id = Some(id);
                    self.notice = Some((format!("Saved {count} lines to your repertoire."), true));
                    self.reload_lines = true;
                }
                Some(Err(err)) => self.notice = Some((err, false)),
                None => self.save_job = Some(job),
            }
        }
        if let Some(mut job) = self.export_job.take() {
            match job.poll() {
                Some(Ok(path)) => self.notice = Some((format!("Exported to {path}"), true)),
                Some(Err(err)) => self.notice = Some((err, false)),
                None => self.export_job = Some(job),
            }
        }
        if let Some(mut job) = self.cache_filter_job.take() {
            match job.poll() {
                Some(Ok(missing)) => {
                    self.eval_total = missing.len();
                    self.eval_done = 0;
                    self.eval_queue = missing.into();
                }
                Some(Err(_)) => {}
                None => self.cache_filter_job = Some(job),
            }
        }
    }

    /// Ask the database which built nodes still need a coach evaluation, so
    /// the queue only spends engine time on uncached positions.
    fn start_eval_queue(&mut self, app: &mut App, built: &BuiltRepertoire) {
        if built.nodes.is_empty() {
            self.eval_queue.clear();
            self.eval_total = 0;
            self.eval_done = 0;
            return;
        }
        let nodes: Vec<(u64, String)> = built
            .nodes
            .iter()
            .map(|n| (n.hash, n.fen.clone()))
            .collect();
        self.cache_filter_job = Some(app.db_job(move |db| {
            let mut missing = Vec::new();
            for (hash, fen) in nodes {
                match db.cached_opening_eval(hash) {
                    Ok(Some(_)) | Err(_) => {}
                    Ok(None) => missing.push((hash, fen)),
                }
            }
            Ok(missing)
        }));
    }

    fn apply_engine_event(&mut self, app: &mut App, event: EngineEvent, now: i64) {
        let EngineEvent::Info { role, id, info } = &event else {
            match &event {
                EngineEvent::BestMove {
                    role: EngineRole::Coach,
                    id,
                    mv,
                    ..
                } => {
                    self.finish_search(app, *id, Some(mv.clone()), now);
                }
                EngineEvent::Cancelled {
                    role: EngineRole::Coach,
                    id,
                } => {
                    self.cancel_search(*id);
                }
                EngineEvent::Failed { role, message } | EngineEvent::Crashed { role, message }
                    if *role == EngineRole::Coach =>
                {
                    if self.deviation_work.is_some() {
                        if let Some(work) = self.deviation_work.as_mut() {
                            work.error = Some(message.clone());
                        }
                    } else if self.explorer_eval.is_some() {
                        self.explorer_eval_error = Some(message.clone());
                        self.explorer_eval = None;
                    } else if self.eval_active.is_some() {
                        self.eval_active = None;
                    }
                }
                _ => {}
            }
            return;
        };
        if *role != EngineRole::Coach {
            return;
        }
        if let Some(work) = self.deviation_work.as_mut() {
            if work.expected_id == Some(*id) {
                work.expected_info = Some(info.clone());
            } else if work.played_id == Some(*id) {
                work.played_info = Some(info.clone());
            }
        }
        if let Some(eval) = self.explorer_eval.as_mut()
            && eval.id == *id
        {
            eval.info = Some(info.clone());
        }
        if let Some(active) = self.eval_active.as_mut()
            && active.id == *id
        {
            active.info = Some(info.clone());
        }
    }

    /// A coach search finished. Route it to the deviation, the explorer eval
    /// or the background queue depending on which owns the id.
    fn finish_search(&mut self, app: &mut App, id: u64, best_move: Option<String>, now: i64) {
        let profile = app.active_profile;
        if let Some(work) = self.deviation_work.as_mut() {
            let fill = |info: &mut Option<SearchInfo>| {
                if info.is_none()
                    && let Some(mv) = best_move.clone()
                {
                    *info = Some(SearchInfo {
                        pv: vec![mv],
                        ..SearchInfo::default()
                    });
                }
            };
            if work.expected_id == Some(id) {
                work.expected_done = true;
                fill(&mut work.expected_info);
            } else if work.played_id == Some(id) {
                work.played_done = true;
                fill(&mut work.played_info);
            }
        }
        let deviation_ready = self
            .deviation_work
            .as_ref()
            .is_some_and(|w| w.expected_done && w.played_done && w.error.is_none());
        if deviation_ready {
            if let Some(work) = self.deviation_work.take() {
                let expected_score = work
                    .expected_info
                    .as_ref()
                    .and_then(|i| i.score)
                    .unwrap_or(Score::Cp(0));
                let played_score = work
                    .played_info
                    .as_ref()
                    .and_then(|i| i.score)
                    .unwrap_or(Score::Cp(0));
                let expected_win = player_win_share(
                    expected_score.white_cp(work.white_to_move),
                    work.player_white,
                );
                let played_win =
                    player_win_share(played_score.white_cp(work.white_to_move), work.player_white);
                let tactic = matches!(played_score, Score::Mate(n) if n < 0);
                let pv = work
                    .played_info
                    .as_ref()
                    .map(|i| i.pv.clone())
                    .unwrap_or_default();
                let best = work
                    .expected_info
                    .as_ref()
                    .and_then(|i| i.pv.first().cloned());
                let verdict = judge_deviation(
                    &work.pending.played_uci,
                    &work.pending.expected_uci,
                    best.as_deref(),
                    expected_win,
                    played_win,
                    tactic,
                    pv,
                );
                if let Some(session) = self.session.as_mut() {
                    session.resolve_deviation(&verdict, now);
                }
                self.last_verdict = Some((verdict, work.pending.fen_before.clone()));
                self.deviation_error = None;
                self.hint_shown = false;
                persist_session_cards(app, self, profile, now);
            }
            return;
        }
        if let Some(mut eval) = self.explorer_eval.take() {
            if eval.id == id {
                if let Some(info) = eval.info.take() {
                    let score = info.score.unwrap_or(Score::Cp(0));
                    let engine_name = app
                        .engine
                        .engine_info()
                        .map(|i| i.name.clone())
                        .unwrap_or_else(|| "coach".into());
                    let (cp, mate) = match score {
                        Score::Cp(c) => (c, None),
                        Score::Mate(n) => (score.centipawns(), Some(n)),
                    };
                    let best = info.pv.first().cloned().or_else(|| best_move.clone());
                    let cached = CachedEval {
                        hash: eval.hash,
                        fen: eval.fen.clone(),
                        depth: info.depth.max(1),
                        cp,
                        mate,
                        best_uci: best,
                        pv: info.pv.clone(),
                        engine: engine_name,
                        updated_at: now,
                    };
                    self.eval = Some(cached.clone());
                    self.eval_checked = Some(eval.hash);
                    self.explorer_eval_error = None;
                    app.spawn_db_bg(move |db| {
                        let _ = db.save_opening_eval(&cached);
                    });
                }
                return;
            }
            self.explorer_eval = Some(eval);
        }
        if let Some(mut active) = self.eval_active.take() {
            if active.id == id {
                self.eval_done += 1;
                if let Some(info) = active.info.take() {
                    let score = info.score.unwrap_or(Score::Cp(0));
                    let engine_name = app
                        .engine
                        .engine_info()
                        .map(|i| i.name.clone())
                        .unwrap_or_else(|| "coach".into());
                    let (cp, mate) = match score {
                        Score::Cp(c) => (c, None),
                        Score::Mate(n) => (score.centipawns(), Some(n)),
                    };
                    let cached = CachedEval {
                        hash: active.hash,
                        fen: active.fen.clone(),
                        depth: info.depth.max(1),
                        cp,
                        mate,
                        best_uci: info.pv.first().cloned().or(best_move),
                        pv: info.pv.clone(),
                        engine: engine_name,
                        updated_at: now,
                    };
                    app.spawn_db_bg(move |db| {
                        let _ = db.save_opening_eval(&cached);
                    });
                }
                return;
            }
            self.eval_active = Some(active);
        }
    }

    fn cancel_search(&mut self, id: u64) {
        if let Some(work) = self.deviation_work.as_mut() {
            if work.expected_id == Some(id) {
                work.expected_done = false;
            } else if work.played_id == Some(id) {
                work.played_done = false;
            }
        }
        if self.explorer_eval.as_ref().is_some_and(|e| e.id == id) {
            self.explorer_eval = None;
        }
        if self.eval_active.as_ref().is_some_and(|e| e.id == id) {
            self.eval_active = None;
        }
    }

    /// Stop any search that is not a deviation and return the queue node to the
    /// front so it can be retried.
    fn cancel_background_searches(&mut self, app: &mut App) {
        let any = self.explorer_eval.is_some() || self.eval_active.is_some();
        if !any {
            return;
        }
        if let Some(eval) = self.explorer_eval.take() {
            self.eval = None;
            self.eval_checked = None;
            let _ = eval;
        }
        if let Some(active) = self.eval_active.take() {
            self.eval_queue.push_front((active.hash, active.fen));
        }
        app.engine.stop(EngineRole::Coach);
    }

    /// Drain coach events, start a deviation verdict, an explorer evaluation
    /// or one queued background evaluation, in that order of priority.
    fn pump_engine(&mut self, app: &mut App, now: i64) {
        let events = std::mem::take(&mut app.training_events);
        for event in events {
            self.apply_engine_event(app, event, now);
        }
        if self
            .deviation_work
            .as_ref()
            .is_some_and(|w| w.error.is_some())
            && let Some(work) = self.deviation_work.take()
        {
            self.deviation_error = Some(format!(
                "The coach engine could not grade this move: {}. Retry or continue without grading.",
                work.error.unwrap_or_default()
            ));
        }
        if self.deviation_work.is_some() || !app.engine.is_ready(EngineRole::Coach) {
            return;
        }
        let training_active = self.session.as_ref().is_some_and(|s| s.is_active());
        // Explorer evaluation.
        if self.workspace == Workspace::Explore
            && self.pack_info.is_some()
            && !training_active
            && self.explorer_eval.is_none()
            && self.explorer_eval_error.is_none()
            && let (hash, fen, _) = self.explorer_position()
            && self.eval_checked == Some(hash)
            && self.eval.is_none()
        {
            let mut request = AnalyzeRequest::new(0, fen.clone());
            request.depth = Some(EXPLORER_EVAL_DEPTH);
            if let Some(id) = app.engine.analyze(EngineRole::Coach, request) {
                self.explorer_eval = Some(ExplorerEvalWork {
                    id,
                    hash,
                    fen,
                    info: None,
                });
            }
            return;
        }
        // Background repertoire evaluations.
        if self.eval_active.is_none()
            && !training_active
            && let Some((hash, fen)) = self.eval_queue.pop_front()
        {
            let mut request = AnalyzeRequest::new(0, fen.clone());
            request.depth = Some(QUEUE_EVAL_DEPTH);
            match app.engine.analyze(EngineRole::Coach, request) {
                Some(id) => {
                    self.eval_active = Some(QueueEvalWork {
                        id,
                        hash,
                        fen,
                        info: None,
                    });
                }
                None => self.eval_queue.push_front((hash, fen)),
            }
        }
    }

    fn tick_timer(&mut self, app: &mut App, ctx: &egui::Context, now: i64) {
        let frame_secs = ctx.input(|i| i.time);
        let dt = self
            .last_frame_secs
            .map(|last| (frame_secs - last).max(0.0))
            .unwrap_or(0.0);
        self.last_frame_secs = Some(frame_secs);
        let Some(session) = self.session.as_mut() else {
            self.tick_accum = 0.0;
            return;
        };
        if !session.is_active() || session.remaining_secs.is_none() {
            self.tick_accum = 0.0;
            return;
        }
        self.tick_accum += dt;
        if self.tick_accum < 1.0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            return;
        }
        let whole = self.tick_accum.floor() as u64;
        self.tick_accum -= whole as f64;
        let fired = session.tick(whole, now);
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
        if fired {
            let profile = app.active_profile;
            persist_session_cards(app, self, profile, now);
        }
    }
}

/// Import the parsed library and the bundled pack inside one worker job.
fn import_to_profile(
    db: &mut crate::data::Db,
    rows: Vec<OpeningLibraryRow>,
) -> Result<SeedOutcome, String> {
    let mut outcome = SeedOutcome::default();
    let count = db
        .opening_library_count()
        .map_err(|e| format!("Could not read the opening library: {e}"))?;
    if count == 0 {
        match db.import_opening_library(&rows) {
            Ok(n) => outcome.imported_rows = n,
            Err(e) => outcome.error = Some(format!("Could not import the opening library: {e}")),
        }
    }
    match db.opening_pack_info() {
        Ok(Some(info)) => outcome.pack = Some(info),
        Ok(None) => match find_bundled_pack() {
            Some(path) => match db.import_opening_pack(&path) {
                Ok(_) => {
                    outcome.pack = db.opening_pack_info().ok().flatten();
                    if outcome.pack.is_none() {
                        outcome.error = Some("The opening pack imported no metadata.".to_string());
                    }
                }
                Err(e) => {
                    outcome.error = Some(format!("Could not import the opening tree pack: {e}"));
                }
            },
            None => {
                outcome.error = Some(format!(
                    "No opening tree pack was found at assets/openings/{PACK_FILE}."
                ));
            }
        },
        Err(e) => outcome.error = Some(format!("Could not read the opening tree pack: {e}")),
    }
    Ok(outcome)
}

/// Locate the bundled pack next to the binary or in the source tree.
fn find_bundled_pack() -> Option<std::path::PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(std::path::Path::to_path_buf);
        for _ in 0..4 {
            let Some(current) = dir.clone() else { break };
            roots.push(current.join("assets").join("openings"));
            dir = current.parent().map(std::path::Path::to_path_buf);
        }
    }
    roots.push(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("openings"),
    );
    for root in roots {
        let candidate = root.join(PACK_FILE);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn replay_uci(moves: &[String]) -> Game {
    let mut game = Game::new();
    for uci in moves {
        let _ = game.play_uci(uci);
    }
    game
}

/// Persist any line whose SRS card changed in the session, and mirror the
/// change into the cached line list so due counters update at once.
fn persist_session_cards(app: &mut App, state: &mut TrainingUi, profile: i64, now: i64) {
    let Some(session) = state.session.as_ref() else {
        return;
    };
    let snapshot: Vec<(i64, SrsCard)> = session
        .lines
        .iter()
        .map(|line| (line.id, line.card.clone()))
        .collect();
    let mut changed = Vec::new();
    for (id, card) in snapshot {
        if state.stored_cards.get(&id) != Some(&card) {
            changed.push((id, card));
        }
    }
    for (id, card) in changed {
        state.stored_cards.insert(id, card.clone());
        let reviewed = if card.reviews > 0 { Some(now) } else { None };
        let saved = card.clone();
        app.spawn_db_bg(move |db| {
            let _ = db.save_repertoire_line_srs(profile, id, &saved, reviewed);
        });
        if let Some(stored) = state.lines.iter_mut().find(|l| l.id == id) {
            stored.card = card;
        }
    }
    state.recompute_due(now);
}

fn trainer_lines(lines: &[RepertoireLine]) -> Vec<TrainerLine> {
    lines
        .iter()
        .map(|line| {
            let book = BookLineRef::from_ucis(line.id, line.name.clone(), line.moves.clone());
            TrainerLine {
                id: line.id,
                repertoire_id: line.repertoire_id,
                repertoire_name: line.repertoire_name.clone(),
                name: line.name.clone(),
                eco: line.eco.clone(),
                colour: line.colour.clone(),
                moves: line.moves.clone(),
                sans: book.sans,
                card: line.card.clone(),
            }
        })
        .collect()
}

/// Start the coach searches that grade a deviation.
fn start_deviation(app: &mut App, state: &mut TrainingUi, pending: PendingDeviation) {
    let Some(session) = state.session.as_ref() else {
        return;
    };
    let Some(line) = session.current_line() else {
        return;
    };
    let player_white = line.user_is_white();
    let prefix = line.moves[..pending.ply.min(line.moves.len())].to_vec();
    let game = replay_uci(&prefix);
    let fen_before = game.fen();
    let white_to_move = game.turn() == PieceColour::White;
    state.cancel_background_searches(app);
    let mut expected_req = AnalyzeRequest::new(0, fen_before.clone());
    expected_req.searchmoves = vec![pending.expected_uci.clone()];
    expected_req.depth = Some(DEVIATION_DEPTH);
    let mut played_req = AnalyzeRequest::new(0, fen_before.clone());
    played_req.searchmoves = vec![pending.played_uci.clone()];
    played_req.depth = Some(DEVIATION_DEPTH);
    let expected_id = app.engine.analyze(EngineRole::Coach, expected_req);
    let played_id = app.engine.analyze(EngineRole::Coach, played_req);
    if expected_id.is_none() || played_id.is_none() {
        state.deviation_error = Some(
            "The coach engine is not available for a verdict. Retry once it is running, or continue without grading."
                .to_string(),
        );
        return;
    }
    state.deviation_error = None;
    let mut pending = pending;
    pending.fen_before = fen_before;
    state.deviation_work = Some(DeviationWork {
        pending,
        player_white,
        white_to_move,
        expected_id,
        played_id,
        expected_done: false,
        played_done: false,
        expected_info: None,
        played_info: None,
        error: None,
    });
}

fn submit_trainer_move(app: &mut App, state: &mut TrainingUi, uci: &str, now: i64) {
    let profile = app.active_profile;
    let Some(session) = state.session.as_mut() else {
        return;
    };
    match session.submit_uci(uci, now) {
        SubmitResult::Correct { .. } => {
            state.hint_shown = false;
            state.last_verdict = None;
            persist_session_cards(app, state, profile, now);
        }
        SubmitResult::Deviation(pending) => {
            state.hint_shown = false;
            start_deviation(app, state, pending);
        }
        SubmitResult::Ignored => {}
    }
}

fn start_session(app: &mut App, state: &mut TrainingUi, now: i64) {
    let source: Vec<RepertoireLine> = match state.focus_line {
        Some(id) => state
            .lines
            .iter()
            .filter(|line| line.id == id)
            .cloned()
            .collect(),
        None => state.lines.clone(),
    };
    if source.is_empty() {
        state.notice = Some(("Build a repertoire before starting a drill.".into(), false));
        state.pending_start = false;
        state.focus_line = None;
        return;
    }
    let lines = trainer_lines(&source);
    let mode = TrainerMode::ALL[state.mode_idx.min(TrainerMode::ALL.len() - 1)];
    let timer = if state.timer_on {
        Some(state.timer_secs.round() as u64)
    } else {
        None
    };
    state.stored_cards = state.lines.iter().map(|l| (l.id, l.card.clone())).collect();
    state.session = Some(TrainerSession::start(mode, lines, now as u64, timer));
    state.hint_shown = false;
    state.last_verdict = None;
    state.deviation_error = None;
    state.tick_accum = 0.0;
    state.last_frame_secs = None;
    state.preview_line = None;
    state.pending_start = false;
    state.focus_line = None;
    // Starting a new game clears the engine's pending work; requeue any
    // background evaluation it would otherwise drop.
    state.cancel_background_searches(app);
    app.engine.new_game(EngineRole::Coach);
}

fn stop_session(app: &mut App, state: &mut TrainingUi, now: i64) {
    let profile = app.active_profile;
    persist_session_cards(app, state, profile, now);
    if state.deviation_work.take().is_some() {
        app.engine.stop(EngineRole::Coach);
    }
    state.session = None;
    state.hint_shown = false;
    state.tick_accum = 0.0;
    state.last_frame_secs = None;
}

/// Keyboard and shortcut entry point for the Training route.
pub fn handle_shortcut(app: &mut App, key: TrainingKey, now: i64) {
    let profile = app.active_profile;
    let Some(mut state) = app.training.take() else {
        return;
    };
    match key {
        TrainingKey::Toggle => {
            if state.session.is_some() {
                stop_session(app, &mut state, now);
            } else if state.workspace == Workspace::Train {
                start_session(app, &mut state, now);
            } else {
                state.workspace = Workspace::Train;
                state.tab = 0;
            }
        }
        TrainingKey::Hint => {
            if state.session.as_ref().is_some_and(|s| s.is_active())
                && !matches!(
                    state.session.as_ref().map(|s| s.mode),
                    Some(TrainerMode::Learn) | Some(TrainerMode::Test)
                )
                && let Some(session) = state.session.as_mut()
            {
                let key = (session.current, session.ply);
                if state.hint_shown && state.hint_key == Some(key) {
                    state.hint_shown = false;
                } else if session.hint().is_some() {
                    state.hint_shown = true;
                    state.hint_key = Some(key);
                }
            }
        }
        TrainingKey::Retry => {
            if let Some(session) = state.session.as_mut()
                && session.retry_current()
            {
                state.hint_shown = false;
                state.last_verdict = None;
                state.deviation_error = None;
                state.tick_accum = 0.0;
                if state.deviation_work.take().is_some() {
                    app.engine.stop(EngineRole::Coach);
                }
            }
        }
        TrainingKey::Rate(quality) => {
            if state
                .session
                .as_mut()
                .is_some_and(|s| s.rate_current(quality, now))
            {
                state.hint_shown = false;
                persist_session_cards(app, &mut state, profile, now);
            }
        }
        TrainingKey::Enter => {
            let learn = state
                .session
                .as_ref()
                .is_some_and(|s| matches!(s.mode, TrainerMode::Learn));
            if learn {
                let advanced = state.session.as_mut().is_some_and(|s| s.step_learn(now));
                if advanced {
                    state.hint_shown = false;
                    persist_session_cards(app, &mut state, profile, now);
                }
            } else if state
                .session
                .as_ref()
                .is_some_and(|s| s.deviation.is_some())
                && state.deviation_work.is_none()
            {
                // Continue without a verdict when the coach could not grade.
                if let Some(session) = state.session.as_mut() {
                    session.dismiss_deviation();
                }
                state.deviation_error = None;
            } else if state.last_verdict.is_some() {
                // Continue past a verdict card without replaying the line.
                state.last_verdict = None;
            }
        }
    }
    app.training = Some(state);
}

/// Arrow/Home/End/wheel navigation for the Training route. Returns true when
/// the position changed.
pub fn apply_nav(app: &mut App, key: egui::Key, now: i64) -> bool {
    let profile = app.active_profile;
    let Some(mut state) = app.training.take() else {
        return false;
    };
    let changed = match state.workspace {
        Workspace::Explore => match key {
            egui::Key::ArrowLeft | egui::Key::ArrowUp | egui::Key::Home => {
                if key == egui::Key::Home {
                    if state.history.is_empty() {
                        false
                    } else {
                        while let Some(uci) = state.history.pop() {
                            state.future.push(uci);
                        }
                        true
                    }
                } else if let Some(uci) = state.history.pop() {
                    state.future.push(uci);
                    true
                } else {
                    false
                }
            }
            egui::Key::ArrowRight | egui::Key::ArrowDown | egui::Key::End => {
                if key == egui::Key::End {
                    if state.future.is_empty() {
                        false
                    } else {
                        while let Some(uci) = state.future.pop() {
                            state.history.push(uci);
                        }
                        true
                    }
                } else if let Some(uci) = state.future.pop() {
                    state.history.push(uci);
                    true
                } else {
                    false
                }
            }
            _ => false,
        },
        Workspace::Train => {
            let Some(session) = state.session.as_mut() else {
                app.training = Some(state);
                return false;
            };
            match key {
                egui::Key::ArrowLeft if matches!(session.mode, TrainerMode::Learn) => {
                    session.back_learn()
                }
                egui::Key::ArrowRight if matches!(session.mode, TrainerMode::Learn) => {
                    let advanced = session.step_learn(now);
                    if advanced {
                        state.hint_shown = false;
                        persist_session_cards(app, &mut state, profile, now);
                    }
                    advanced
                }
                _ => false,
            }
        }
        Workspace::Build => false,
    };
    app.training = Some(state);
    changed
}

/// Escape on the Training route steps back one level: end a session, leave a
/// sub-workspace, close the Endgames shell, or cancel a board selection.
pub fn handle_escape(app: &mut App, now: i64) {
    if app.training.as_ref().is_some_and(|state| state.tab == 2)
        && crate::ui::screens::vision::handle_escape(app)
    {
        return;
    }
    let Some(mut state) = app.training.take() else {
        return;
    };
    if state.tab == 1 || state.tab == 2 {
        state.tab = 0;
    } else if state.workspace == Workspace::Train && state.session.is_some() {
        stop_session(app, &mut state, now);
    } else if state.workspace != Workspace::Explore {
        state.workspace = Workspace::Explore;
        state.board.cancel_interaction();
    } else {
        state.board.cancel_interaction();
    }
    app.training = Some(state);
}

/// Open the Endgames tab from another screen (Pathway Map).
pub fn open_endgames(app: &mut App) {
    let mut state = app.training.take().unwrap_or_default();
    state.tab = 1;
    app.training = Some(state);
}

/// Open the Vision tab from another screen.
#[allow(dead_code)]
pub fn open_vision(app: &mut App) {
    let mut state = app.training.take().unwrap_or_default();
    state.tab = 2;
    app.training = Some(state);
}

/// Switch the Training tab by keyboard: 0 Openings, 1 Endgames, 2 Vision.
pub fn select_tab(app: &mut App, tab: usize) {
    let mut state = app.training.take().unwrap_or_default();
    state.tab = tab.min(2);
    app.training = Some(state);
}

/// Current Training tab (0 Openings, 1 Endgames, 2 Vision).
pub fn active_tab(app: &App) -> usize {
    app.training.as_ref().map(|state| state.tab).unwrap_or(0)
}

/// Open the Openings tab from another screen (Pathway Map).
pub fn open_openings(app: &mut App) {
    if let Some(state) = app.training.as_mut() {
        state.tab = 0;
    }
}

/// Open the Openings explorer with the search prefilled for a lesson link.
pub fn open_opening_search(app: &mut App, name: &str) {
    let mut state = app.training.take().unwrap_or_default();
    state.tab = 0;
    state.workspace = Workspace::Explore;
    state.family_search = name.to_string();
    app.training = Some(state);
}

/// Start a Training drill on one repertoire line from the Today plan.
pub fn open_repertoire_line(app: &mut App, line_id: i64) {
    let mut state = app.training.take().unwrap_or_default();
    state.tab = 0;
    state.workspace = Workspace::Train;
    state.focus_line = Some(line_id);
    state.pending_start = true;
    state.reload_lines = true;
    app.training = Some(state);
}

pub fn flip_active(app: &mut App) {
    match active_tab(app) {
        1 => app.endgames.flip = !app.endgames.flip,
        0 => {
            if let Some(state) = app.training.as_mut() {
                state.flip = !state.flip;
            }
        }
        _ => {}
    }
}

pub fn cancel_board_interaction(app: &mut App) {
    match active_tab(app) {
        1 => app.endgames.board.cancel_interaction(),
        0 => {
            if let Some(state) = app.training.as_mut() {
                state.board.cancel_interaction();
            }
        }
        _ => {}
    }
}

/// FEN for Ctrl+C on the Training route.
pub fn current_fen(app: &App) -> Option<String> {
    match active_tab(app) {
        1 => app.endgames.game.as_ref().map(Game::fen),
        0 => {
            let state = app.training.as_ref()?;
            Some(state.current_game().fen())
        }
        _ => None,
    }
}

pub fn active_board_rect(app: &App) -> Option<egui::Rect> {
    match active_tab(app) {
        1 => app.endgames.board.last_rect,
        0 => app.training.as_ref().and_then(|s| s.board.last_rect),
        _ => None,
    }
}

/// Actions collected while drawing the columns and applied afterwards, so the
/// draw closures can borrow the screen state freely.
#[derive(Default)]
struct Pending {
    board_action: Option<BoardAction>,
    explorer_move: Option<String>,
    explorer_back: bool,
    explorer_reset: bool,
    band: Option<u8>,
    family: Option<OpeningLibraryRow>,
    build: bool,
    save: bool,
    export_pgn: bool,
    export_course: bool,
    import_pack: bool,
    start_session: bool,
    stop_session: bool,
    hint: bool,
    retry: bool,
    give_up: bool,
    rate: Option<u8>,
    preview_line: Option<i64>,
    switch_to_build: bool,
    learn_next: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DrillPhase {
    Idle,
    Probing,
    Learner,
    Judging,
    Finished,
}

struct MoveResult {
    after: crate::learn::syzygy::Probe,
    grade: crate::learn::endgames::MoveGrade,
}

/// State for the Endgames tab: one theory drill at a time, played against
/// tablebase defence. Every tablebase probe runs on a worker job.
pub struct EndgamesUi {
    mode: crate::learn::endgames::DrillMode,
    drill_id: String,
    board: BoardState,
    pieces: PieceArt,
    pieces_rev: Option<u64>,
    game: Option<Game>,
    flip: bool,
    phase: DrillPhase,
    before: Option<crate::learn::endgames::WdlDtz>,
    pending_uci: Option<String>,
    grade: Option<crate::learn::endgames::MoveGrade>,
    note: Option<String>,
    error: Option<String>,
    install_prompt: bool,
    probe_job: Option<Job<Result<crate::learn::syzygy::Probe, String>>>,
    move_job: Option<Job<Result<MoveResult, String>>>,
    typed_move: String,
}

impl Default for EndgamesUi {
    fn default() -> Self {
        Self {
            mode: crate::learn::endgames::DrillMode::ConvertWin,
            drill_id: String::new(),
            board: BoardState::default(),
            pieces: PieceArt::new(),
            pieces_rev: None,
            game: None,
            flip: false,
            phase: DrillPhase::Idle,
            before: None,
            pending_uci: None,
            grade: None,
            note: None,
            error: None,
            install_prompt: false,
            probe_job: None,
            move_job: None,
            typed_move: String::new(),
        }
    }
}

impl EndgamesUi {
    /// Harness-only: true once the opening probe job has settled (either the
    /// drill is playable or the install prompt/error is showing).
    pub(crate) fn perf_ready(&self) -> bool {
        self.probe_job.is_none()
            && self.move_job.is_none()
            && !matches!(self.phase, DrillPhase::Probing | DrillPhase::Judging)
            && (self.game.is_some() || self.install_prompt || self.error.is_some())
    }

    fn sync_pieces(&mut self, app: &App) {
        if self.pieces_rev != Some(app.pieces_revision) {
            self.pieces.set_sources(app.piece_sources());
            self.pieces_rev = Some(app.pieces_revision);
        }
    }

    fn load(&mut self, drill: &'static crate::learn::endgames::DrillDef, app: &mut App) {
        self.drill_id = drill.id.to_string();
        self.error = None;
        self.install_prompt = false;
        self.notice_clear();
        self.board.cancel_interaction();
        self.board.last_move = None;
        match Game::from_fen(drill.fen) {
            Ok(game) => {
                self.game = Some(game);
                self.start_probe(app);
            }
            Err(e) => {
                self.game = None;
                self.phase = DrillPhase::Idle;
                self.error = Some(format!("Could not set up the drill: {e}"));
            }
        }
    }

    fn notice_clear(&mut self) {
        self.grade = None;
        self.note = None;
        self.before = None;
        self.pending_uci = None;
    }

    fn start_probe(&mut self, app: &mut App) {
        let Some(game) = self.game.as_ref() else {
            return;
        };
        let fen = game.fen();
        self.before = None;
        self.phase = DrillPhase::Probing;
        let dir = crate::learn::syzygy::SyzygyUi::dir();
        self.probe_job = Some(app.io_job(move || {
            let mut prober = crate::learn::syzygy::Prober::open(&dir)?;
            prober.probe(&fen)
        }));
    }

    fn submit_uci(&mut self, app: &mut App, uci: String) {
        let Some(before) = self.before else {
            return;
        };
        let Some(game) = self.game.as_ref() else {
            return;
        };
        let fen = game.fen();
        self.pending_uci = Some(uci.clone());
        self.phase = DrillPhase::Judging;
        self.error = None;
        let dir = crate::learn::syzygy::SyzygyUi::dir();
        self.move_job = Some(app.io_job(move || {
            let mut prober = crate::learn::syzygy::Prober::open(&dir)?;
            let (_, after) = prober.probe_after(&fen, &uci)?;
            let grade = crate::learn::endgames::judge_move(&before, &after.to_wdl_dtz());
            Ok(MoveResult { after, grade })
        }));
    }

    fn submit_typed_move(&mut self, app: &mut App, text: &str) {
        if self.phase != DrillPhase::Learner {
            return;
        }
        let Some(game) = self.game.as_ref() else {
            return;
        };
        let Some(mv) = game.parse_move_input(text.trim()) else {
            self.note = Some(format!(
                "Could not read the move '{}'. Use UCI (e.g. e5e6) or SAN (e.g. e6).",
                text.trim()
            ));
            return;
        };
        let from = crate::chess_core::move_from(mv);
        let to = crate::chess_core::move_to(mv);
        let uci = crate::chess_core::move_to_uci(mv);
        if let (Some(from), Some(to)) = (from, to) {
            self.board.last_move = Some((from, to));
        }
        self.typed_move.clear();
        self.submit_uci(app, uci);
    }

    fn apply_board_action(&mut self, app: &mut App, action: BoardAction) {
        match action {
            BoardAction::Promote { from, to } => {
                self.board.pending_promotion = Some((from, to));
            }
            BoardAction::Move {
                from,
                to,
                promotion,
            } => {
                if self.phase != DrillPhase::Learner {
                    return;
                }
                let Some(game) = self.game.as_ref() else {
                    return;
                };
                let Some(mv) = game.find_move(from, to, promotion) else {
                    return;
                };
                let uci = crate::chess_core::move_to_uci(mv);
                self.board.last_move = Some((from, to));
                self.submit_uci(app, uci);
            }
        }
    }

    fn poll(&mut self, app: &mut App) {
        if let Some(job) = self.probe_job.as_mut() {
            match job.poll() {
                Some(Ok(probe)) => {
                    self.probe_job = None;
                    self.before = Some(probe.to_wdl_dtz());
                    let over = self.game.as_ref().is_some_and(|g| g.is_over());
                    self.phase = if over {
                        DrillPhase::Finished
                    } else {
                        DrillPhase::Learner
                    };
                    if over {
                        self.note = Some("The game is over. Restart to try again.".into());
                    }
                }
                Some(Err(e)) => {
                    self.probe_job = None;
                    self.install_prompt = e.contains("Settings > Endgames");
                    self.error = Some(e);
                    self.phase = DrillPhase::Idle;
                }
                None => {}
            }
        }
        if let Some(job) = self.move_job.as_mut() {
            match job.poll() {
                Some(Ok(result)) => {
                    self.move_job = None;
                    let uci = self.pending_uci.take();
                    if let Some(game) = self.game.as_mut() {
                        if let Some(uci) = uci.as_deref() {
                            let _ = game.play_uci(uci);
                        }
                        self.grade = Some(result.grade.clone());
                        self.note = Some(result.grade.note.clone());
                        if result.grade.mistake {
                            self.phase = DrillPhase::Finished;
                        } else {
                            if let Some(best) = result.after.best_uci.as_deref() {
                                let _ = game.play_uci(best);
                            }
                            if game.is_over() {
                                let base = result.grade.note.clone();
                                self.note =
                                    Some(format!("{base} The game is over. Restart to try again."));
                                self.phase = DrillPhase::Finished;
                            } else {
                                self.start_probe(app);
                            }
                        }
                    } else {
                        self.phase = DrillPhase::Finished;
                    }
                }
                Some(Err(e)) => {
                    self.move_job = None;
                    self.pending_uci = None;
                    self.install_prompt = e.contains("Settings > Endgames");
                    self.error = Some(e);
                    self.phase = DrillPhase::Idle;
                }
                None => {}
            }
        }
    }
}

/// Screen entry point.
pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone().with_board_skin(app.board_skin);
    let profile_name = app
        .profiles
        .iter()
        .find(|p| p.id == app.active_profile)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Profile".into());
    let default_band = nearest_band(
        app.profiles
            .iter()
            .find(|p| p.id == app.active_profile)
            .and_then(|p| p.chesscom_rating.or(p.lichess_rating)),
    );
    let now = unix_now();

    let mut state = app.training.take().unwrap_or_else(|| TrainingUi {
        explorer_band: default_band,
        build_band: default_band,
        ..TrainingUi::default()
    });
    state.sync_pieces(app);
    state.ensure_jobs(app);
    state.poll_jobs(app, now);
    state.ensure_explorer(app);
    state.poll_jobs(app, now);
    if state.pending_start && state.lines_job.is_none() && !state.reload_lines {
        start_session(app, &mut state, now);
    }
    state.tick_timer(app, ui.ctx(), now);
    state.pump_engine(app, now);

    let due_shown = state
        .session
        .as_ref()
        .filter(|s| s.is_active())
        .map(|s| s.remaining_due(now))
        .unwrap_or(state.due_count);

    page_header(
        ui,
        &theme,
        "Openings",
        "Build a repertoire, explore real games and drill it until it sticks.",
        |ui| {
            widgets::chip(
                ui,
                &theme,
                &format!("{due_shown} due today"),
                theme.accent.c(),
            );
            widgets::chip(
                ui,
                &theme,
                &format!("Profile: {profile_name}"),
                theme.text_dim.c(),
            );
            if let Some(info) = state.pack_info.as_ref() {
                let label = if info.source.starts_with("SAMPLE") {
                    info.source.clone()
                } else {
                    format!("{} games", info.games_included)
                };
                widgets::chip(ui, &theme, &label, theme.text_dim.c());
            }
        },
    );

    let mut tab_selected = state.tab;
    widgets::segmented(
        ui,
        &theme,
        egui::Id::unique("training-tabs"),
        &["Openings", "Endgames", "Vision"],
        &mut tab_selected,
    );
    state.tab = tab_selected;
    ui.add_space(widgets::GAP);

    if state.tab == 2 {
        crate::ui::screens::vision::draw(app, ui);
        app.training = Some(state);
        return;
    }
    if state.tab == 1 {
        draw_endgames(app, ui, &theme);
        app.training = Some(state);
        return;
    }

    if !state.seeded {
        widgets::card(ui, &theme, 24.0, |ui| {
            ui.set_min_height(140.0);
            ui.vertical_centered(|ui| {
                ui.add_space(24.0);
                ui.spinner();
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Preparing the opening library and tree pack…")
                        .font(fonts::heading(14.0))
                        .color(theme.text_dim.c()),
                );
            });
        });
        app.training = Some(state);
        return;
    }

    if state.pack_info.is_none() {
        let mut pending = Pending::default();
        draw_missing_pack(ui, &theme, &mut state, &mut pending);
        apply_pending(app, &mut state, pending, now);
        app.training = Some(state);
        return;
    }

    let mut ws = state.workspace.index();
    let mut pending = Pending::default();
    widgets::segmented(
        ui,
        &theme,
        egui::Id::unique("training-workspace"),
        &["Explore", "Build", "Train"],
        &mut ws,
    );
    state.workspace = Workspace::from_index(ws);
    ui.add_space(widgets::GAP);

    if let Some((message, ok)) = state.notice.clone() {
        let colour = if ok { theme.good.c() } else { theme.bad.c() };
        widgets::card(ui, &theme, 10.0, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(message)
                        .font(fonts::prose(12.0))
                        .color(colour),
                );
            });
        });
        ui.add_space(widgets::GAP);
    }

    let body_w = ui.available_width();
    let body_h = ui.available_height().max(320.0);
    let left_w = (body_w * 0.22).clamp(210.0, 310.0);
    let right_w = (body_w * 0.27).clamp(250.0, 370.0);
    let centre_w = (body_w - left_w - right_w - widgets::GAP * 2.0).max(260.0);

    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(left_w, body_h), Layout::top_down(Align::Min), |ui| {
            draw_left(
                ui,
                &theme,
                &mut state,
                &mut pending,
                now,
                profile_name.as_str(),
            );
        });
        ui.add_space(widgets::GAP);
        ui.allocate_ui_with_layout(vec2(centre_w, body_h), Layout::top_down(Align::Min), |ui| {
            draw_centre(ui, &theme, &mut state, &mut pending, body_h);
        });
        ui.add_space(widgets::GAP);
        ui.allocate_ui_with_layout(vec2(right_w, body_h), Layout::top_down(Align::Min), |ui| {
            draw_right(
                ui,
                &theme,
                &mut state,
                &mut pending,
                now,
                profile_name.as_str(),
            );
        });
    });

    apply_pending(app, &mut state, pending, now);
    app.training = Some(state);
}

fn draw_endgames(app: &mut App, ui: &mut Ui, theme: &crate::theme::Theme) {
    use crate::learn::endgames::{self, DrillDef, DrillMode};
    let mut state = std::mem::take(&mut app.endgames);
    state.sync_pieces(app);
    state.poll(app);

    if state.game.is_none()
        && state.probe_job.is_none()
        && state.move_job.is_none()
        && !state.install_prompt
        && state.error.is_none()
    {
        let list = endgames::drills_for(state.mode);
        if let Some(drill) = list.first() {
            state.load(drill, app);
        }
    }

    if state.install_prompt || state.error.is_some() {
        widgets::card(ui, theme, 22.0, |ui| {
            widgets::section_label(ui, theme, "Tablebases needed");
            ui.add_space(6.0);
            ui.label(
                RichText::new(state.error.clone().unwrap_or_else(|| {
                    "Install the 3 to 5 piece Syzygy tables in Settings > Endgames.".into()
                }))
                .font(fonts::prose(12.0))
                .color(theme.text_dim.c()),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, theme, "Open Settings", ButtonKind::Primary).clicked() {
                    app.persist_setting(app.active_profile, "ui.settings_tab", "7");
                    app.navigate(crate::app::Route::Settings, ui.ctx());
                }
                if state.game.is_some()
                    && widgets::button(ui, theme, "Retry", ButtonKind::Secondary).clicked()
                {
                    state.error = None;
                    state.install_prompt = false;
                    state.start_probe(app);
                }
            });
        });
        app.endgames = state;
        return;
    }

    let mut mode_idx = if state.mode == DrillMode::DefendDraw {
        1
    } else {
        0
    };
    widgets::segmented(
        ui,
        theme,
        egui::Id::unique("endgame-modes"),
        &[DrillMode::ConvertWin.label(), DrillMode::DefendDraw.label()],
        &mut mode_idx,
    );
    let new_mode = DrillMode::ALL[mode_idx.min(1)];
    if new_mode != state.mode {
        state.mode = new_mode;
        state.drill_id.clear();
        state.game = None;
        state.probe_job = None;
        state.move_job = None;
        state.notice_clear();
        state.error = None;
        state.install_prompt = false;
        if let Some(drill) = endgames::drills_for(state.mode).first() {
            state.load(drill, app);
        }
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        for drill in endgames::drills_for(state.mode) {
            let selected = state.drill_id == drill.id;
            let kind = if selected {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            };
            if widgets::button(ui, theme, drill.title, kind).clicked() && !selected {
                state.load(drill, app);
            }
        }
    });
    ui.add_space(widgets::GAP);

    let Some(current_drill): Option<&'static DrillDef> = endgames::drill(state.drill_id.as_str())
    else {
        app.endgames = state;
        return;
    };
    let Some(game) = state.game.clone() else {
        app.endgames = state;
        return;
    };

    let learner_white = endgames::white_to_move(current_drill.fen);
    let learner_colour = if learner_white {
        PieceColour::White
    } else {
        PieceColour::Black
    };
    let waiting = matches!(state.phase, DrillPhase::Probing | DrillPhase::Judging);
    let mode = if state.phase == DrillPhase::Learner
        && !waiting
        && game.turn() == learner_colour
        && !game.is_over()
    {
        Mode::Play {
            player: game.turn(),
        }
    } else {
        Mode::Locked
    };

    let mut board_action: Option<BoardAction> = None;
    let total_w = ui.available_width();
    let board_w = (total_w * 0.58).clamp(280.0, 640.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(board_w, 0.0), Layout::top_down(Align::Min), |ui| {
            widgets::card(ui, theme, 12.0, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(current_drill.title)
                            .font(fonts::heading(13.0))
                            .color(theme.text.c()),
                    );
                    widgets::chip(ui, theme, current_drill.theme, theme.text_dim.c());
                });
                ui.add_space(8.0);
                let side = (ui.available_width() - 8.0).min(520.0);
                let overlay = BoardOverlay::default();
                ui.horizontal(|ui| {
                    let pad = ((ui.available_width() - side) * 0.5).max(0.0);
                    ui.add_space(pad);
                    let (_, action) = board::show(
                        ui,
                        theme,
                        &mut state.pieces,
                        &game,
                        state.flip,
                        side,
                        &mut state.board,
                        &overlay,
                        mode,
                    );
                    if let Some(a) = action {
                        board_action = Some(a);
                    }
                });
                if let Some((from, to)) = state.board.pending_promotion {
                    let mut chosen = None;
                    ui.horizontal(|ui| {
                        widgets::section_label(ui, theme, "Promote to");
                        chosen = board::promotion_picker(
                            ui,
                            theme,
                            &mut state.pieces,
                            game.turn(),
                            42.0,
                        );
                    });
                    if let Some(role) = chosen {
                        state.board.pending_promotion = None;
                        board_action = Some(BoardAction::Move {
                            from,
                            to,
                            promotion: Some(role),
                        });
                    }
                }
                ui.add_space(6.0);
                let mut typed_submit = false;
                ui.horizontal(|ui| {
                    let response = widgets::text_field_sized(
                        ui,
                        theme,
                        &mut state.typed_move,
                        "Type a move: e5e6 or e6",
                        false,
                        (ui.available_width() - 82.0).max(120.0),
                    );
                    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        typed_submit = true;
                    }
                    if widgets::button(ui, theme, "Move", ButtonKind::Secondary).clicked() {
                        typed_submit = true;
                    }
                });
                if typed_submit && !state.typed_move.trim().is_empty() {
                    let text = state.typed_move.clone();
                    state.submit_typed_move(app, &text);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if widgets::button(ui, theme, "Flip", ButtonKind::Ghost).clicked() {
                        state.flip = !state.flip;
                    }
                    if widgets::button(ui, theme, "Restart", ButtonKind::Ghost).clicked() {
                        state.load(current_drill, app);
                    }
                    if widgets::button(ui, theme, "Next drill", ButtonKind::Ghost).clicked() {
                        let list = endgames::drills_for(state.mode);
                        let next = list
                            .iter()
                            .position(|d| d.id == current_drill.id)
                            .map(|i| (i + 1) % list.len())
                            .and_then(|i| list.get(i).copied());
                        if let Some(next) = next {
                            state.load(next, app);
                        }
                    }
                });
            });
        });
        ui.add_space(widgets::GAP);
        ui.vertical(|ui| {
            widgets::card(ui, theme, 18.0, |ui| {
                widgets::section_label(ui, theme, "Goal");
                ui.add_space(4.0);
                ui.label(
                    RichText::new(current_drill.mode.goal())
                        .font(fonts::heading(14.0))
                        .color(theme.text.c()),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(current_drill.intro)
                        .font(fonts::prose(12.0))
                        .color(theme.text_dim.c()),
                );
                ui.add_space(10.0);
                widgets::divider(ui, theme);
                ui.add_space(10.0);
                widgets::section_label(ui, theme, "Position");
                ui.add_space(4.0);
                let status = match state.phase {
                    DrillPhase::Probing => "Reading the tablebase for this position.",
                    DrillPhase::Learner => "Your move. The opponent answers with perfect defence.",
                    DrillPhase::Judging => "Checking your move against the tablebase.",
                    DrillPhase::Finished => "Drill finished. Restart or pick another position.",
                    DrillPhase::Idle => "Pick a position to start.",
                };
                ui.label(
                    RichText::new(status)
                        .font(fonts::prose(12.0))
                        .color(theme.text_dim.c()),
                );
                if matches!(state.phase, DrillPhase::Probing | DrillPhase::Judging) {
                    ui.add_space(6.0);
                    ui.spinner();
                }
                if let Some(before) = state.before {
                    ui.add_space(8.0);
                    let outcome = match before.wdl {
                        w if w > 0 => "Winning position.",
                        w if w < 0 => "Losing position.",
                        _ => "Drawn position.",
                    };
                    ui.label(
                        RichText::new(outcome)
                            .font(fonts::prose(11.5))
                            .color(theme.text_dim.c()),
                    );
                }
                if let Some(grade) = state.grade.as_ref() {
                    ui.add_space(10.0);
                    let colour = if grade.mistake {
                        theme.bad.c()
                    } else if grade.best {
                        theme.good.c()
                    } else {
                        theme.warn.c()
                    };
                    ui.label(
                        RichText::new(if grade.mistake {
                            "Mistake"
                        } else if grade.best {
                            "Best line"
                        } else {
                            "Still on track"
                        })
                        .font(fonts::heading(13.0))
                        .color(colour),
                    );
                    if let Some(extra) = endgames::extra_moves_lost(grade) {
                        ui.label(
                            RichText::new(extra)
                                .font(fonts::prose(11.5))
                                .color(theme.text_dim.c()),
                        );
                    }
                }
                if let Some(note) = state.note.as_ref() {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(note.as_str())
                            .font(fonts::prose(12.0))
                            .color(theme.text.c()),
                    );
                }
            });
        });
    });

    if let Some(action) = board_action {
        state.apply_board_action(app, action);
    }
    app.endgames = state;
}

fn draw_missing_pack(
    ui: &mut Ui,
    theme: &crate::theme::Theme,
    state: &mut TrainingUi,
    pending: &mut Pending,
) {
    widgets::card(ui, theme, 24.0, |ui| {
        ui.set_min_height(180.0);
        ui.vertical_centered(|ui| {
            ui.add_space(18.0);
            ui.label(
                RichText::new("No opening tree pack is imported")
                    .font(fonts::heading(17.0))
                    .color(theme.text.c()),
            );
            ui.add_space(6.0);
            let detail = state.pack_error.clone().unwrap_or_else(|| {
                "Import an opening pack file to enable the explorer and builder.".into()
            });
            ui.label(
                RichText::new(detail)
                    .font(fonts::prose(12.0))
                    .color(theme.text_dim.c()),
            );
            ui.add_space(14.0);
            if state.import_pack_job.is_some() {
                ui.spinner();
                ui.label(
                    RichText::new("Importing the pack…")
                        .font(fonts::heading(12.0))
                        .color(theme.text_dim.c()),
                );
            } else if widgets::button(ui, theme, "Import opening pack", ButtonKind::Primary)
                .clicked()
            {
                pending.import_pack = true;
            }
        });
    });
}

fn draw_left(
    ui: &mut Ui,
    theme: &crate::theme::Theme,
    state: &mut TrainingUi,
    pending: &mut Pending,
    now: i64,
    profile_name: &str,
) {
    match state.workspace {
        Workspace::Explore => {
            widgets::section_label(ui, theme, "Opening library");
            let library = state.library.clone();
            let Some(library) = library else {
                ui.spinner();
                return;
            };
            widgets::text_field_sized(
                ui,
                theme,
                &mut state.family_search,
                "Search openings",
                false,
                ui.available_width(),
            );
            ui.add_space(4.0);
            let matches: Vec<OpeningLibraryRow> = library
                .families(&state.family_search)
                .into_iter()
                .take(FAMILY_RESULTS)
                .cloned()
                .collect();
            let total = library.families(&state.family_search).len();
            ui.label(
                RichText::new(format!("{total} named openings"))
                    .font(fonts::prose(11.0))
                    .color(theme.text_dim.c()),
            );
            ui.add_space(4.0);
            let row_h = 28.0;
            let max_h = (ui.available_height() - 10.0).max(120.0);
            ScrollArea::vertical()
                .id_salt("training-explore-list")
                .max_height(max_h)
                .show_rows(ui, row_h, matches.len(), |ui, range| {
                    for i in range {
                        let row = &matches[i];
                        let selected = state.history.len() >= row.moves.len()
                            && state.history[..row.moves.len()] == row.moves[..];
                        let label = format!("{}  {}", row.eco, row.name);
                        if widgets::selectable_row(ui, theme, selected, &label).clicked() {
                            pending.family = Some(row.clone());
                            pending.explorer_reset = false;
                        }
                    }
                });
        }
        Workspace::Build => {
            widgets::section_label(ui, theme, "Opening family");
            widgets::text_field_sized(
                ui,
                theme,
                &mut state.family_search,
                "Search families",
                false,
                ui.available_width(),
            );
            let library = state.library.clone();
            let Some(library) = library else {
                ui.spinner();
                return;
            };
            let families = library.families(&state.family_search);
            let total = families.len();
            let shown: Vec<OpeningLibraryRow> =
                families.into_iter().take(FAMILY_RESULTS).cloned().collect();
            ui.label(
                RichText::new(format!("{total} families match"))
                    .font(fonts::prose(11.0))
                    .color(theme.text_dim.c()),
            );
            if total > FAMILY_RESULTS {
                ui.label(
                    RichText::new(format!("Showing the first {FAMILY_RESULTS}"))
                        .font(fonts::prose(11.0))
                        .color(theme.text_dim.c()),
                );
            }
            ui.add_space(4.0);
            let row_h = 28.0;
            let max_h = (ui.available_height() - 10.0).max(120.0);
            ScrollArea::vertical()
                .id_salt("training-family-list")
                .max_height(max_h)
                .show_rows(ui, row_h, shown.len(), |ui, range| {
                    for i in range {
                        let row = &shown[i];
                        let selected = state
                            .family
                            .as_ref()
                            .is_some_and(|f| f.name == row.name && f.eco == row.eco);
                        let label = format!("{}  {}", row.eco, row.name);
                        if widgets::selectable_row(ui, theme, selected, &label).clicked() {
                            pending.family = Some(row.clone());
                        }
                    }
                });
        }
        Workspace::Train => {
            widgets::section_label(ui, theme, "Repertoire tree");
            let mut rows: Vec<TreeRow> = Vec::new();
            for rep in &state.repertoires {
                rows.push(TreeRow::Header(format!("{} ({})", rep.name, rep.colour)));
                for line in state.lines.iter().filter(|l| l.repertoire_id == rep.id) {
                    rows.push(TreeRow::Line {
                        id: line.id,
                        depth: 1,
                        label: line.name.clone(),
                        due: due_label(&line.card, now),
                    });
                }
            }
            if rows.is_empty() {
                ui.label(
                    RichText::new(format!("No lines for {profile_name} yet."))
                        .font(fonts::prose(12.0))
                        .color(theme.text_dim.c()),
                );
                return;
            }
            let row_h = 28.0;
            let max_h = (ui.available_height() - 10.0).max(120.0);
            ScrollArea::vertical()
                .id_salt("training-tree")
                .max_height(max_h)
                .show_rows(ui, row_h, rows.len(), |ui, range| {
                    for i in range {
                        match &rows[i] {
                            TreeRow::Header(title) => {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(title)
                                        .font(fonts::heading(11.0))
                                        .color(theme.accent.c()),
                                );
                            }
                            TreeRow::Line {
                                id,
                                depth,
                                label,
                                due,
                            } => {
                                let text = format!("{}{}  ({})", "  ".repeat(*depth), label, due);
                                let selected =
                                    state.preview_line == Some(*id) && state.session.is_none();
                                if widgets::selectable_row(ui, theme, selected, &text).clicked() {
                                    pending.preview_line = Some(*id);
                                }
                            }
                        }
                    }
                });
        }
    }
}

enum TreeRow {
    Header(String),
    Line {
        id: i64,
        depth: usize,
        label: String,
        due: String,
    },
}

fn draw_centre(
    ui: &mut Ui,
    theme: &crate::theme::Theme,
    state: &mut TrainingUi,
    pending: &mut Pending,
    body_h: f32,
) {
    if state.workspace == Workspace::Train && state.lines.is_empty() {
        widgets::card(ui, theme, 24.0, |ui| {
            ui.set_min_height(200.0);
            ui.vertical_centered(|ui| {
                ui.add_space(22.0);
                ui.label(
                    RichText::new("No repertoire lines yet")
                        .font(fonts::heading(17.0))
                        .color(theme.text.c()),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Pick a colour and an opening family, then build a tree from real games.",
                    )
                    .font(fonts::prose(12.0))
                    .color(theme.text_dim.c()),
                );
                ui.add_space(14.0);
                if widgets::button(ui, theme, "Build a repertoire", ButtonKind::Primary).clicked() {
                    pending.switch_to_build = true;
                }
            });
        });
        return;
    }

    let game = state.current_game();
    let side = (ui.available_width() - 8.0)
        .min((body_h - 190.0).max(220.0))
        .clamp(220.0, 620.0);

    let user_to_move = state.session.as_ref().is_some_and(|s| {
        s.is_active() && s.user_to_move() && !matches!(s.mode, TrainerMode::Learn)
    });
    let mode = if state.workspace == Workspace::Train {
        if user_to_move {
            Mode::Play {
                player: game.turn(),
            }
        } else {
            Mode::Locked
        }
    } else {
        Mode::Play {
            player: game.turn(),
        }
    };

    let mut overlay = BoardOverlay::default();
    if state.workspace == Workspace::Train && state.hint_shown {
        let expected = state
            .session
            .as_ref()
            .and_then(|s| s.expected_uci().map(str::to_string));
        if let Some(uci) = expected
            && let Some(mv) = crate::chess_core::parse_uci(game.position(), &uci)
            && let (Some(from), Some(to)) = (
                crate::chess_core::move_from(mv),
                crate::chess_core::move_to(mv),
            )
        {
            overlay.arrow = Some((from, to));
        }
    }

    widgets::card(ui, theme, 12.0, |ui| {
        ui.horizontal(|ui| {
            let (title, detail) = board_title(state);
            ui.label(
                RichText::new(title)
                    .font(fonts::heading(13.0))
                    .color(theme.text.c()),
            );
            ui.label(
                RichText::new(detail)
                    .font(fonts::prose(11.0))
                    .color(theme.text_dim.c()),
            );
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let pad = ((ui.available_width() - side) * 0.5).max(0.0);
            ui.add_space(pad);
            let (_, action) = board::show(
                ui,
                theme,
                &mut state.pieces,
                &game,
                state.flip,
                side,
                &mut state.board,
                &overlay,
                mode,
            );
            if let Some(action) = action {
                pending.board_action = Some(action);
            }
        });
        let promotion = state.board.pending_promotion;
        if let Some((from, to)) = promotion {
            let mut chosen = None;
            ui.horizontal(|ui| {
                widgets::section_label(ui, theme, "Promote to");
                chosen = board::promotion_picker(ui, theme, &mut state.pieces, game.turn(), 42.0);
            });
            if let Some(role) = chosen {
                state.board.pending_promotion = None;
                pending.board_action = Some(BoardAction::Move {
                    from,
                    to,
                    promotion: Some(role),
                });
            }
        }
        if state.workspace == Workspace::Explore {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, theme, "Back", ButtonKind::Ghost).clicked() {
                    pending.explorer_back = true;
                }
                if widgets::button(ui, theme, "Start position", ButtonKind::Ghost).clicked() {
                    pending.explorer_reset = true;
                }
                if widgets::button(ui, theme, "Flip", ButtonKind::Ghost).clicked() {
                    state.flip = !state.flip;
                }
            });
        } else if state.workspace == Workspace::Train {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, theme, "Flip", ButtonKind::Ghost).clicked() {
                    state.flip = !state.flip;
                }
                if state.session.is_some()
                    && widgets::button(ui, theme, "Retry", ButtonKind::Ghost).clicked()
                {
                    pending.retry = true;
                }
            });
        }
    });
}

fn board_title(state: &TrainingUi) -> (String, String) {
    match state.workspace {
        Workspace::Explore => {
            let game = replay_uci(&state.history);
            let hash = game.hash();
            let name = state
                .library
                .as_ref()
                .and_then(|lib| lib.name_for_position(&state.history, hash))
                .map(|row| format!("{}  {}", row.eco, row.name))
                .unwrap_or_else(|| "Position".to_string());
            let moves = if state.history.is_empty() {
                "Start position".to_string()
            } else {
                format!("{} plies played", state.history.len())
            };
            (name, moves)
        }
        Workspace::Train => {
            if let Some(session) = state.session.as_ref()
                && let Some(line) = session.current_line()
            {
                let eco = line.eco.clone().unwrap_or_default();
                return (
                    format!("{} {}", eco, line.name),
                    format!(
                        "{}  move {} of {}",
                        line.repertoire_name,
                        session.ply,
                        line.moves.len()
                    ),
                );
            }
            if let Some(id) = state.preview_line
                && let Some(line) = state.lines.iter().find(|l| l.id == id)
            {
                return (
                    format!("{} {}", line.eco.clone().unwrap_or_default(), line.name),
                    format!("Preview  {} plies", line.moves.len()),
                );
            }
            ("Start position".to_string(), "Preview".to_string())
        }
        Workspace::Build => ("Repertoire tree".to_string(), "Start position".to_string()),
    }
}

fn draw_right(
    ui: &mut Ui,
    theme: &crate::theme::Theme,
    state: &mut TrainingUi,
    pending: &mut Pending,
    now: i64,
    profile_name: &str,
) {
    match state.workspace {
        Workspace::Explore => draw_explorer_right(ui, theme, state, pending),
        Workspace::Build => draw_builder_right(ui, theme, state, pending),
        Workspace::Train => draw_trainer_right(ui, theme, state, pending, now, profile_name),
    }
}

fn draw_explorer_right(
    ui: &mut Ui,
    theme: &crate::theme::Theme,
    state: &mut TrainingUi,
    pending: &mut Pending,
) {
    widgets::section_label(ui, theme, "Explorer");
    let mut band_idx = match state.explorer_band {
        BAND_LOW => 0,
        BAND_MID => 1,
        BAND_HIGH => 2,
        _ => 3,
    };
    if widgets::segmented(
        ui,
        theme,
        egui::Id::unique("explorer-band"),
        &["Low", "Mid", "High", "All"],
        &mut band_idx,
    ) {
        let band = match band_idx {
            0 => BAND_LOW,
            1 => BAND_MID,
            2 => BAND_HIGH,
            _ => BAND_ALL,
        };
        pending.band = Some(band);
    }
    ui.add_space(4.0);
    widgets::card(ui, theme, 12.0, |ui| {
        ui.label(
            RichText::new(format!("Rating band: {}", band_name(state.explorer_band)))
                .font(fonts::prose(11.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(6.0);
        if state.stats_loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Reading the offline tree…")
                        .font(fonts::heading(12.0))
                        .color(theme.text_dim.c()),
                );
            });
            return;
        }
        let stats = &state.stats;
        if stats.games == 0 {
            ui.label(
                RichText::new("No pack games for this position in the selected band.")
                    .font(fonts::prose(12.0))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        ui.label(
            RichText::new(format!("{} games", stats.games))
                .font(fonts::heading(12.0))
                .color(theme.text.c()),
        );
        ui.add_space(4.0);
        wdl_bar(ui, theme, stats);
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "White {:.1}%  Draws {:.1}%  Black {:.1}%",
                pct(stats.white_wins, stats.games),
                pct(stats.draws, stats.games),
                pct(stats.black_wins, stats.games),
            ))
            .font(fonts::prose(11.0))
            .color(theme.text_dim.c()),
        );
    });
    ui.add_space(widgets::GAP);
    widgets::card(ui, theme, 12.0, |ui| {
        widgets::section_label(ui, theme, "Coach evaluation");
        match state.eval.as_ref() {
            Some(eval) => {
                ui.label(
                    RichText::new(format!("{}  (depth {})", eval_text(eval), eval.depth))
                        .font(fonts::heading(13.0))
                        .color(theme.text.c()),
                );
                if let Some(best) = eval.best_uci.as_ref() {
                    ui.label(
                        RichText::new(format!("Best move {best}"))
                            .font(fonts::mono(11.0))
                            .color(theme.text_dim.c()),
                    );
                }
                ui.label(
                    RichText::new(format!("Engine: {}", eval.engine))
                        .font(fonts::prose(10.5))
                        .color(theme.text_dim.c()),
                );
            }
            None => {
                if state.explorer_eval.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Coach is evaluating this position…")
                                .font(fonts::prose(12.0))
                                .color(theme.text_dim.c()),
                        );
                    });
                } else if let Some(err) = state.explorer_eval_error.as_ref() {
                    ui.label(
                        RichText::new(err.clone())
                            .font(fonts::prose(11.5))
                            .color(theme.warn.c()),
                    );
                } else {
                    ui.label(
                        RichText::new("No cached evaluation for this position yet.")
                            .font(fonts::prose(11.5))
                            .color(theme.text_dim.c()),
                    );
                }
            }
        }
    });
    ui.add_space(widgets::GAP);
    widgets::card(ui, theme, 12.0, |ui| {
        widgets::section_label(ui, theme, "Moves played from here");
        if state.stats.moves.is_empty() {
            ui.label(
                RichText::new("No stored moves.")
                    .font(fonts::prose(11.5))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        let mut moves = state.stats.moves.clone();
        moves.sort_by(|a, b| b.games.cmp(&a.games).then_with(|| a.uci.cmp(&b.uci)));
        let max_h = (ui.available_height() - 20.0).max(100.0);
        let row_h = 26.0;
        ScrollArea::vertical()
            .id_salt("explorer-moves")
            .max_height(max_h)
            .show_rows(ui, row_h, moves.len(), |ui, range| {
                for i in range {
                    let mv = &moves[i];
                    let share = pct(mv.games, state.stats.games);
                    let white = pct(mv.white_wins, mv.games);
                    let draws = pct(mv.draws, mv.games);
                    let black = pct(mv.black_wins, mv.games);
                    let label = format!(
                        "{:<6} {:>4.1}%  {} games  W {:.0} D {:.0} L {:.0}",
                        mv.san, share, mv.games, white, draws, black
                    );
                    if widgets::selectable_row(ui, theme, false, &label).clicked() {
                        pending.explorer_move = Some(mv.uci.clone());
                    }
                }
            });
    });
}

fn draw_builder_right(
    ui: &mut Ui,
    theme: &crate::theme::Theme,
    state: &mut TrainingUi,
    pending: &mut Pending,
) {
    widgets::section_label(ui, theme, "Repertoire builder");
    widgets::card(ui, theme, 12.0, |ui| {
        let mut colour_idx = match state.colour {
            PlayerColour::White => 0,
            PlayerColour::Black => 1,
        };
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Colour")
                    .font(fonts::prose(12.0))
                    .color(theme.text_dim.c()),
            );
            if widgets::segmented(
                ui,
                theme,
                egui::Id::unique("builder-colour"),
                &["White", "Black"],
                &mut colour_idx,
            ) {
                state.colour = if colour_idx == 0 {
                    PlayerColour::White
                } else {
                    PlayerColour::Black
                };
            }
        });
        ui.add_space(6.0);
        let mut band_idx = state.build_band.min(2) as usize;
        if widgets::segmented(
            ui,
            theme,
            egui::Id::unique("builder-band"),
            &["Under 1400", "1400 to 1900", "Above 1900"],
            &mut band_idx,
        ) {
            state.build_band = band_idx as u8;
        }
        ui.add_space(8.0);
        let readout = format!("{} plies", state.build_depth.round() as u32);
        widgets::slider(ui, theme, &mut state.build_depth, 6.0..=20.0, 1.0, &readout);
        ui.add_space(6.0);
        match state.family.as_ref() {
            Some(family) => {
                ui.label(
                    RichText::new(format!("{}  {}", family.eco, family.name))
                        .font(fonts::heading(13.0))
                        .color(theme.text.c()),
                );
                ui.label(
                    RichText::new(format!("Line: {}", family.pgn))
                        .font(fonts::mono(11.0))
                        .color(theme.text_dim.c()),
                );
            }
            None => {
                ui.label(
                    RichText::new("Choose an opening family on the left.")
                        .font(fonts::prose(12.0))
                        .color(theme.text_dim.c()),
                );
            }
        }
        ui.add_space(8.0);
        if state.build_job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Building from the offline tree…")
                        .font(fonts::heading(12.0))
                        .color(theme.text_dim.c()),
                );
            });
        } else if state.family.is_some() {
            if widgets::button(ui, theme, "Build repertoire", ButtonKind::Primary).clicked() {
                pending.build = true;
            }
        } else {
            widgets::disabled_button(ui, theme, "Build repertoire");
        }
    });
    ui.add_space(widgets::GAP);

    if state.eval_total > 0 {
        widgets::card(ui, theme, 12.0, |ui| {
            let fraction = state.eval_done as f32 / state.eval_total.max(1) as f32;
            ui.label(
                RichText::new(format!(
                    "Coach evaluations cached: {} of {}",
                    state.eval_done, state.eval_total
                ))
                .font(fonts::prose(11.5))
                .color(theme.text_dim.c()),
            );
            ui.add_space(4.0);
            widgets::progress(ui, theme, fraction, 6.0);
        });
        ui.add_space(widgets::GAP);
    }

    if let Some(built) = state.built.as_ref() {
        widgets::card(ui, theme, 12.0, |ui| {
            widgets::section_label(ui, theme, "Built tree");
            ui.label(
                RichText::new(format!(
                    "{} lines  {} nodes  {} gaps",
                    built.line_count(),
                    built.nodes.len(),
                    built.gaps.len()
                ))
                .font(fonts::heading(12.5))
                .color(theme.text.c()),
            );
            if !built.gaps.is_empty() {
                ui.add_space(4.0);
                for gap in built.gaps.iter().take(6) {
                    ui.label(
                        RichText::new(format!("Ply {}: {}", gap.ply, gap.reason))
                            .font(fonts::prose(11.0))
                            .color(theme.warn.c()),
                    );
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if state.save_job.is_some() {
                    ui.spinner();
                } else if state.saved_id.is_some() {
                    ui.label(
                        RichText::new("Saved to your repertoires.")
                            .font(fonts::prose(11.5))
                            .color(theme.good.c()),
                    );
                } else if widgets::button(ui, theme, "Save repertoire", ButtonKind::Primary)
                    .clicked()
                {
                    pending.save = true;
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, theme, "Export PGN", ButtonKind::Secondary).clicked() {
                    pending.export_pgn = true;
                }
                if widgets::button(ui, theme, "Export course", ButtonKind::Secondary).clicked() {
                    pending.export_course = true;
                }
            });
        });
        ui.add_space(widgets::GAP);
    }

    if !state.lines.is_empty() {
        widgets::card(ui, theme, 12.0, |ui| {
            widgets::section_label(ui, theme, "Suggested changes");
            if state.suggestions_job.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Reading reviewed games…")
                            .font(fonts::prose(11.5))
                            .color(theme.text_dim.c()),
                    );
                });
            } else if state.suggestions.is_empty() {
                ui.label(
                    RichText::new("No reviewed book exits losing more than 10 win% so far.")
                        .font(fonts::prose(11.5))
                        .color(theme.text_dim.c()),
                );
            } else {
                for suggestion in state.suggestions.iter().take(8) {
                    ui.label(
                        RichText::new(format!(
                            "{} move {}: {} lost {:.0}% (book {})",
                            suggestion.game_label,
                            suggestion.ply + 1,
                            suggestion.played_san,
                            suggestion.win_loss * 100.0,
                            suggestion.book_san
                        ))
                        .font(fonts::prose(11.0))
                        .color(theme.text_dim.c()),
                    );
                }
            }
        });
    }
}

fn draw_trainer_right(
    ui: &mut Ui,
    theme: &crate::theme::Theme,
    state: &mut TrainingUi,
    pending: &mut Pending,
    now: i64,
    profile_name: &str,
) {
    let due = state
        .session
        .as_ref()
        .filter(|s| s.is_active())
        .map(|s| s.remaining_due(now))
        .unwrap_or(state.due_count);

    widgets::card(ui, theme, 14.0, |ui| {
        ui.label(
            RichText::new("Due today")
                .font(fonts::heading(11.0))
                .color(theme.text_dim.c()),
        );
        ui.label(
            RichText::new(format!("{due}"))
                .font(fonts::heading(28.0))
                .color(theme.accent.c()),
        );
        ui.label(
            RichText::new(format!(
                "{} lines across {} repertoires for {profile_name}",
                state.lines.len(),
                state.repertoires.len()
            ))
            .font(fonts::prose(11.0))
            .color(theme.text_dim.c()),
        );
    });
    ui.add_space(widgets::GAP);

    let active = state.session.as_ref().is_some_and(|s| s.is_active());
    if active {
        draw_active_session(ui, theme, state, pending);
        return;
    }

    widgets::card(ui, theme, 12.0, |ui| {
        widgets::section_label(ui, theme, "Start a session");
        let mut mode_idx = state.mode_idx.min(TrainerMode::ALL.len() - 1);
        if widgets::segmented(
            ui,
            theme,
            egui::Id::unique("trainer-mode"),
            &["Learn", "Drill", "Test"],
            &mut mode_idx,
        ) {
            state.mode_idx = mode_idx;
        }
        let mode = TrainerMode::ALL[state.mode_idx.min(TrainerMode::ALL.len() - 1)];
        ui.add_space(6.0);
        ui.label(
            RichText::new(mode_hint(mode))
                .font(fonts::prose(11.5))
                .color(theme.text_dim.c()),
        );
        if matches!(mode, TrainerMode::Test) {
            ui.add_space(4.0);
            let mut on = state.timer_on;
            if widgets::toggle(ui, theme, &mut on, "Timer per line").changed() {
                state.timer_on = on;
            }
            if state.timer_on {
                let readout = format!("{} s", state.timer_secs.round() as u32);
                widgets::slider(
                    ui,
                    theme,
                    &mut state.timer_secs,
                    30.0..=180.0,
                    15.0,
                    &readout,
                );
            }
        }
        ui.add_space(8.0);
        if state.lines.is_empty() {
            ui.label(
                RichText::new("Build a repertoire before drilling.")
                    .font(fonts::prose(11.5))
                    .color(theme.text_dim.c()),
            );
        } else if widgets::button(ui, theme, "Start session", ButtonKind::Primary).clicked() {
            pending.start_session = true;
        }
    });

    if let Some((_, fen)) = state.last_verdict.as_ref() {
        let verdict = state.last_verdict.as_ref().map(|(v, _)| v);
        if let Some(verdict) = verdict {
            ui.add_space(widgets::GAP);
            draw_verdict(ui, theme, verdict, fen);
        }
    }

    if let Some(session) = state.session.as_ref()
        && session.finished
    {
        ui.add_space(widgets::GAP);
        widgets::card(ui, theme, 12.0, |ui| {
            widgets::section_label(ui, theme, "Session finished");
            let failed = session.outcomes.iter().filter(|o| o.failed).count();
            ui.label(
                RichText::new(format!(
                    "{} lines reviewed, {} failed. Failed lines are due again now.",
                    session.outcomes.len(),
                    failed
                ))
                .font(fonts::prose(12.0))
                .color(theme.text_dim.c()),
            );
            ui.add_space(8.0);
            if widgets::button(ui, theme, "Close session", ButtonKind::Ghost).clicked() {
                pending.stop_session = true;
            }
        });
    }
}

fn mode_hint(mode: TrainerMode) -> &'static str {
    match mode {
        TrainerMode::Learn => {
            "Step through the line with Left and Right. Nothing is graded until you rate it."
        }
        TrainerMode::Drill => "Play your side from memory. Hints lower the recall grade.",
        TrainerMode::Test => {
            "Lines mix in a deterministic order. No hints. Score 1 to 5 when finished."
        }
    }
}

fn draw_active_session(
    ui: &mut Ui,
    theme: &crate::theme::Theme,
    state: &mut TrainingUi,
    pending: &mut Pending,
) {
    let Some(session) = state.session.as_ref() else {
        return;
    };
    let mode = session.mode;
    let line_name = session
        .current_line()
        .map(|l| l.name.clone())
        .unwrap_or_default();
    let eco = session
        .current_line()
        .and_then(|l| l.eco.clone())
        .unwrap_or_default();
    let rep_name = session
        .current_line()
        .map(|l| l.repertoire_name.clone())
        .unwrap_or_default();
    let ply = session.ply;
    let total_plies = session.current_line().map(|l| l.moves.len()).unwrap_or(0);
    let expected_san = session.expected_san().map(str::to_string);
    let remaining = session.remaining_secs;
    let deviation_pending = session.deviation.is_some();
    let finished = session.finished;
    let outcomes = session.outcomes.len();
    let failed = session.outcomes.iter().filter(|o| o.failed).count();

    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        widgets::card(ui, theme, 12.0, |ui| {
            ui.horizontal(|ui| {
                widgets::chip(ui, theme, mode.label(), theme.accent.c());
                if let Some(secs) = remaining {
                    widgets::chip(ui, theme, &format!("{secs} s"), theme.warn.c());
                }
            });
            ui.add_space(6.0);
            widgets::section_label(ui, theme, "Current line");
            ui.label(
                RichText::new(format!("{eco} {line_name}"))
                    .font(fonts::heading(14.0))
                    .color(theme.text.c()),
            );
            ui.label(
                RichText::new(format!("{rep_name}  ply {ply} of {total_plies}"))
                    .font(fonts::prose(11.5))
                    .color(theme.text_dim.c()),
            );
            ui.add_space(4.0);
            if deviation_pending && state.deviation_work.is_none() {
                let message = state
                    .deviation_error
                    .clone()
                    .unwrap_or_else(|| "Waiting for the coach verdict.".to_string());
                ui.label(
                    RichText::new(message)
                        .font(fonts::prose(11.5))
                        .color(theme.warn.c()),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if widgets::button(ui, theme, "Retry verdict", ButtonKind::Secondary).clicked()
                    {
                        pending.retry = true;
                    }
                    if widgets::button(ui, theme, "Continue without grading", ButtonKind::Ghost)
                        .clicked()
                    {
                        pending.give_up = true;
                    }
                });
            } else if state.deviation_work.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Coach is grading your deviation…")
                            .font(fonts::prose(11.5))
                            .color(theme.text_dim.c()),
                    );
                });
            } else if let Some(san) = expected_san.as_ref() {
                let text = if state.hint_shown {
                    format!("Hint: {san}")
                } else {
                    "Play the book move.".to_string()
                };
                ui.label(
                    RichText::new(text)
                        .font(fonts::prose(11.5))
                        .color(if state.hint_shown {
                            theme.accent.c()
                        } else {
                            theme.text_dim.c()
                        }),
                );
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if matches!(mode, TrainerMode::Drill)
                    && !deviation_pending
                    && widgets::button(ui, theme, "Hint", ButtonKind::Ghost).clicked()
                {
                    pending.hint = true;
                }
                if !deviation_pending
                    && widgets::button(ui, theme, "Retry", ButtonKind::Ghost).clicked()
                {
                    pending.retry = true;
                }
                if widgets::button(ui, theme, "Give up", ButtonKind::Ghost).clicked() {
                    pending.give_up = true;
                }
                if widgets::button(ui, theme, "End session", ButtonKind::Ghost).clicked() {
                    pending.stop_session = true;
                }
            });
            if matches!(mode, TrainerMode::Learn)
                && widgets::button(ui, theme, "Next move", ButtonKind::Primary).clicked()
            {
                pending.learn_next = true;
            }
            ui.add_space(8.0);
            widgets::section_label(ui, theme, "Rate recall (1 to 5)");
            ui.horizontal(|ui| {
                for quality in 1u8..=5 {
                    let label = quality.to_string();
                    if widgets::button(ui, theme, &label, ButtonKind::Secondary).clicked() {
                        pending.rate = Some(quality);
                    }
                }
            });
            ui.label(
                RichText::new(
                    "1 to 2 fails and schedules the line now, 3 is hesitant, 4 correct, 5 easy.",
                )
                .font(fonts::prose(10.5))
                .color(theme.text_dim.c()),
            );
            if state.lines.is_empty() {
                return;
            }
            if finished {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!(
                        "Session finished: {outcomes} reviewed, {failed} failed."
                    ))
                    .font(fonts::prose(11.5))
                    .color(theme.text_dim.c()),
                );
            }
        });
    });

    if let Some((verdict, fen)) = state.last_verdict.clone() {
        ui.add_space(widgets::GAP);
        draw_verdict(ui, theme, &verdict, &fen);
    }
}

fn draw_verdict(
    ui: &mut Ui,
    theme: &crate::theme::Theme,
    verdict: &DeviationVerdict,
    fen_before: &str,
) {
    let colour = match verdict.class {
        crate::learn::trainer::VerdictClass::Playable => theme.good.c(),
        crate::learn::trainer::VerdictClass::Inaccurate => theme.warn.c(),
        crate::learn::trainer::VerdictClass::Refuted => theme.bad.c(),
    };
    widgets::card(ui, theme, 12.0, |ui| {
        ui.horizontal(|ui| {
            widgets::chip(ui, theme, verdict.class.label(), colour);
            ui.label(
                RichText::new(format!("Lost {:.1} win%", verdict.win_loss * 100.0))
                    .font(fonts::prose(11.0))
                    .color(theme.text_dim.c()),
            );
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new(verdict.headline.clone())
                .font(fonts::prose(12.0))
                .color(theme.text.c()),
        );
        if !verdict.pv.is_empty() {
            let pv_text = uci_line_to_san(fen_before, &verdict.pv);
            ui.label(
                RichText::new(format!("Line: {pv_text}"))
                    .font(fonts::mono(11.0))
                    .color(theme.text_dim.c()),
            );
        }
    });
}

fn uci_line_to_san(fen: &str, pv: &[String]) -> String {
    let mut game = match Game::from_fen(fen) {
        Ok(g) => g,
        Err(_) => return pv.join(" "),
    };
    let mut parts = Vec::new();
    for uci in pv {
        match game.play_uci(uci) {
            Ok(entry) => parts.push(entry.san.clone()),
            Err(_) => break,
        }
    }
    if parts.is_empty() {
        pv.join(" ")
    } else {
        parts.join(" ")
    }
}

fn apply_pending(app: &mut App, state: &mut TrainingUi, pending: Pending, now: i64) {
    let profile = app.active_profile;
    if pending.switch_to_build {
        state.workspace = Workspace::Build;
    }
    if let Some(band) = pending.band
        && state.explorer_band != band
    {
        state.explorer_band = band;
        state.explorer_key = None;
    }
    if pending.explorer_reset {
        state.history.clear();
        state.future.clear();
    }
    if pending.explorer_back
        && let Some(uci) = state.history.pop()
    {
        state.future.push(uci);
    }
    if let Some(mv) = pending.explorer_move {
        state.history.push(mv);
        state.future.clear();
    }
    if let Some(row) = pending.family {
        if state.workspace == Workspace::Explore {
            state.history = row.moves.clone();
            state.future.clear();
        } else {
            state.family = Some(row);
        }
    }
    if let Some(id) = pending.preview_line {
        state.preview_line = Some(id);
    }
    if pending.learn_next {
        let advanced = state.session.as_mut().is_some_and(|s| s.step_learn(now));
        if advanced {
            state.hint_shown = false;
            persist_session_cards(app, state, profile, now);
        }
    }

    // Board move first so drill submissions see the current session.
    if let Some(action) = pending.board_action {
        apply_board_action(app, state, action, now);
    }

    if pending.build
        && let Some(family) = state.family.clone()
    {
        let colour = state.colour;
        let band = state.build_band;
        let depth = state.build_depth.round().clamp(6.0, 20.0) as usize;
        let moves = family.moves.clone();
        let name = family.name.clone();
        let eco = family.eco.clone();
        state.build_job = Some(app.db_job(move |db| {
            let mut req = BuildRequest::new(colour, &name, &moves);
            req.eco = Some(eco.as_str());
            req.band = band;
            req.max_depth = depth;
            let built = build_repertoire(&req, &|hash| {
                db.opening_stats(hash, band).unwrap_or_default()
            });
            Ok(built)
        }));
    }
    if pending.save
        && let Some(built) = state.built.clone()
        && state.save_job.is_none()
    {
        let name = format!("{} {}", built.family, built.colour.label());
        let colour = built.colour.key().to_string();
        let inputs: Vec<RepertoireLineInput> = built
            .lines
            .iter()
            .filter(|l| !l.moves.is_empty())
            .map(|l| RepertoireLineInput {
                moves: l.moves.clone(),
                eco: l.eco.clone(),
                name: l.name.clone(),
            })
            .collect();
        state.save_job = Some(app.db_job(move |db| {
            let id = db
                .create_repertoire(profile, &name, &colour)
                .map_err(|e| format!("Could not create the repertoire: {e}"))?;
            let count = db
                .replace_repertoire_lines(profile, id, &inputs)
                .map_err(|e| format!("Could not store the repertoire lines: {e}"))?;
            Ok((id, count))
        }));
    }
    if (pending.export_pgn || pending.export_course)
        && state.export_job.is_none()
        && let Some(built) = state.built.clone()
    {
        let pgn = pending.export_pgn;
        let default_name = format!(
            "{}-{}.{}",
            slug(&built.family),
            built.colour.key(),
            if pgn { "pgn" } else { "course.json" }
        );
        let dialog = rfd::FileDialog::new().set_file_name(default_name.clone());
        let path = if pgn {
            dialog.add_filter("PGN", &["pgn"]).save_file()
        } else {
            dialog.add_filter("Chesstle course", &["json"]).save_file()
        };
        if let Some(path) = path {
            state.export_job = Some(app.io_job(move || {
                let body = if pgn {
                    export_pgn(&built)
                } else {
                    export_course_manifest(&built)
                };
                std::fs::write(&path, body)
                    .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
                Ok(path.display().to_string())
            }));
        }
    }
    if pending.import_pack
        && state.import_pack_job.is_none()
        && let Some(path) = rfd::FileDialog::new()
            .add_filter("Opening pack", &["sqlite", "db"])
            .pick_file()
    {
        state.import_pack_job = Some(app.db_job(move |db| {
            let n = db
                .import_opening_pack(&path)
                .map_err(|e| format!("Could not import the pack: {e}"))?;
            let info = db.opening_pack_info().ok().flatten();
            Ok((
                info,
                format!("Imported {n} positions from the opening pack."),
            ))
        }));
    }
    if pending.start_session {
        state.workspace = Workspace::Train;
        start_session(app, state, now);
    }
    if pending.stop_session {
        stop_session(app, state, now);
    }
    if pending.hint
        && let Some(session) = state.session.as_mut()
    {
        if state.hint_shown {
            state.hint_shown = false;
        } else if session.hint().is_some() {
            state.hint_shown = true;
            state.hint_key = Some((session.current, session.ply));
        }
    }
    if pending.retry
        && let Some(session) = state.session.as_mut()
    {
        if session.deviation.is_some() && state.deviation_work.is_none() {
            // Retry the engine verdict for the pending deviation.
            let pending_dev = session.deviation.clone();
            state.deviation_error = None;
            if let Some(pending_dev) = pending_dev {
                start_deviation(app, state, pending_dev);
            }
        } else if session.retry_current() {
            state.hint_shown = false;
            state.last_verdict = None;
            state.deviation_error = None;
            state.tick_accum = 0.0;
            if state.deviation_work.take().is_some() {
                app.engine.stop(EngineRole::Coach);
            }
        }
    }
    if pending.give_up
        && let Some(session) = state.session.as_mut()
    {
        if session.deviation.is_some() && state.deviation_work.is_none() {
            session.dismiss_deviation();
            state.deviation_error = None;
        } else if session.deviation.is_some() {
            session.dismiss_deviation();
            state.deviation_work = None;
            app.engine.stop(EngineRole::Coach);
        } else {
            session.fail_current(now);
            state.hint_shown = false;
            persist_session_cards(app, state, profile, now);
        }
    }
    if let Some(quality) = pending.rate
        && let Some(session) = state.session.as_mut()
        && session.rate_current(quality, now)
    {
        state.hint_shown = false;
        persist_session_cards(app, state, profile, now);
    }
}

fn apply_board_action(app: &mut App, state: &mut TrainingUi, action: BoardAction, now: i64) {
    match action {
        BoardAction::Promote { from, to } => {
            state.board.pending_promotion = Some((from, to));
        }
        BoardAction::Move {
            from,
            to,
            promotion,
        } => {
            let game = state.current_game();
            let Some(mv) = game.find_move(from, to, promotion) else {
                return;
            };
            let uci = crate::chess_core::move_to_uci(mv);
            match state.workspace {
                Workspace::Explore => {
                    state.history.push(uci);
                    state.future.clear();
                }
                Workspace::Train => {
                    // Learn steps with the keyboard; only Drill and Test grade moves.
                    let playable = state
                        .session
                        .as_ref()
                        .is_some_and(|s| s.is_active() && !matches!(s.mode, TrainerMode::Learn));
                    if playable {
                        submit_trainer_move(app, state, &uci, now);
                    }
                }
                Workspace::Build => {}
            }
        }
    }
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

fn pct(part: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        part as f64 * 100.0 / total as f64
    }
}

fn wdl_bar(ui: &mut Ui, theme: &crate::theme::Theme, stats: &OpeningStats) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 10.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(2), theme.text.with_alpha(18));
    if stats.games == 0 {
        return;
    }
    let total = stats.games as f32;
    let segments = [
        (stats.white_wins as f32 / total, theme.good.c()),
        (stats.draws as f32 / total, theme.text_dim.c()),
        (stats.black_wins as f32 / total, theme.bad.c()),
    ];
    let mut x = rect.left();
    for (fraction, colour) in segments {
        let seg_w = rect.width() * fraction;
        if seg_w > 0.0 {
            let seg =
                egui::Rect::from_min_size(egui::pos2(x, rect.top()), vec2(seg_w, rect.height()));
            ui.painter()
                .rect_filled(seg, CornerRadius::same(2), colour.gamma_multiply(0.85));
            x += seg_w;
        }
    }
}

fn eval_white_cp(eval: &CachedEval) -> i32 {
    let white_to_move = eval.fen.split_whitespace().nth(1) == Some("w");
    let score = match eval.mate {
        Some(n) => Score::Mate(n),
        None => Score::Cp(eval.cp),
    };
    score.white_cp(white_to_move)
}

fn eval_text(eval: &CachedEval) -> String {
    match eval.mate {
        Some(n) => {
            let white_to_move = eval.fen.split_whitespace().nth(1) == Some("w");
            let white = if white_to_move { n } else { -n };
            if white > 0 {
                format!("M{white}")
            } else {
                format!("-M{}", -white)
            }
        }
        None => format!("{:+.2}", eval_white_cp(eval) as f32 / 100.0),
    }
}

fn due_label(card: &SrsCard, now: i64) -> String {
    match card.due_at {
        None => "New".to_string(),
        Some(due) if due <= now => "Due now".to_string(),
        Some(due) => {
            let secs = due - now;
            if secs < 3600 {
                format!("Due in {} min", (secs + 59) / 60)
            } else if secs < DAY_SECS {
                format!("Due in {} h", (secs + 3599) / 3600)
            } else {
                format!("Due in {} d", (secs + DAY_SECS - 1) / DAY_SECS)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Route;
    use crate::app::test_support::test_app;

    #[test]
    fn drawing_the_training_screen_is_stable_across_frames() {
        let mut app = test_app();
        app.route = Route::Training;
        let ctx = app.ctx.clone();
        for _ in 0..3 {
            let out = ctx.run_ui(Default::default(), |ui| draw(&mut app, ui));
            out.drop_without_applying_deltas();
        }
        assert!(app.training.is_some());
    }

    #[test]
    fn file_backed_seeding_keeps_worker_jobs_until_they_finish() {
        let path =
            std::env::temp_dir().join(format!("ct-training-seed-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let _suspend = crate::ui_thread::suspend_ui_thread();
            crate::data::Db::open(&path).expect("file db");
        }
        let mut app = test_app();
        app.db_path = path.clone();
        app.route = Route::Training;
        let ctx = app.ctx.clone();
        let out = ctx.run_ui(Default::default(), |ui| draw(&mut app, ui));
        out.drop_without_applying_deltas();
        let state = app.training.as_ref().expect("training state");
        assert!(
            state.library.is_some() || state.library_job.is_some(),
            "the library job must stay tracked while it runs on the worker pool"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !app.training.as_ref().is_some_and(|s| s.perf_ready()) {
            assert!(
                std::time::Instant::now() < deadline,
                "training screen did not finish seeding on a file-backed database"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
            let out = ctx.run_ui(Default::default(), |ui| draw(&mut app, ui));
            out.drop_without_applying_deltas();
        }
        let state = app.training.as_ref().expect("training state");
        assert!(state.library.is_some());
        assert!(state.pack_info.is_some(), "{:?}", state.pack_error);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn due_labels_cover_new_due_and_future_cards() {
        let now = 1_700_000_000;
        let mut card = SrsCard::default();
        assert_eq!(due_label(&card, now), "New");
        card.due_at = Some(now - 10);
        assert_eq!(due_label(&card, now), "Due now");
        card.due_at = Some(now + 30 * 60);
        assert_eq!(due_label(&card, now), "Due in 30 min");
        card.due_at = Some(now + 3 * 3600);
        assert_eq!(due_label(&card, now), "Due in 3 h");
        card.due_at = Some(now + 2 * DAY_SECS + 5);
        assert_eq!(due_label(&card, now), "Due in 3 d");
    }

    #[test]
    fn uci_pv_is_shown_in_san_from_the_deviation_position() {
        let fen = Game::new().fen();
        let line = uci_line_to_san(&fen, &["e2e4".into(), "e7e5".into(), "g1f3".into()]);
        assert_eq!(line, "e4 e5 Nf3");
    }
}
