//! Screen 7: Puzzles (Step 11, F32 and F54).
//!
//! Standard mode only: unlimited offline puzzles from the bundled Lichess
//! bank, filterable by theme, rating band and opening tag, with a personal
//! Elo-style rating, a streak counter, per-theme accuracy, band mastery from
//! the F43 curriculum and personalised mistake puzzles built from reviewed
//! games (F54).
//!
//! Every database read, selection, pack import and record runs in a worker
//! job. The screen only draws state that has already arrived and submits the
//! player's board moves through the pure [`PuzzlePlay`] engine.

use egui::{Align, CornerRadius, Layout, RichText, Sense, Stroke, Ui, pos2, vec2};
use shakmaty::{Color as PieceColour, Role, Square};

use crate::app::App;
use crate::assets::{fonts, icons};
use crate::assets::pieces::PieceArt;
use crate::data::format_date;
use crate::data::mistakes::{MistakePuzzle, MistakeSource};
#[cfg(test)]
use crate::data::puzzles::PackMeta;
use crate::data::puzzles::{
    BandMastery, MasteryConfig, PuzzleProfile, PuzzleQuery, PuzzleSummary, ThemeStats,
};
use crate::jobs::Job;
use crate::learn::puzzles::{
    BAND_LABELS, DailyResult, PlayStatus, PuzzlePlay, RUSH_SECONDS, RushScore, RushState,
    band_bounds, band_for_rating, band_label,
};
use crate::learn::tactics;
use crate::theme::{
    PUZZLE_CTRL_GAP, PUZZLE_CTRL_H, PUZZLE_FOOTER_GAP, PUZZLE_MARK, PUZZLE_MARK_GAP,
    PUZZLE_MARK_ICON, PUZZLE_PROGRESS_H, PUZZLE_SECTION_GAP, PUZZLE_STAT_GAP, PUZZLE_STAT_H,
    PUZZLE_STAT_ICON, PUZZLE_STAT_ICON_GAP, PUZZLE_STAT_PAD_X, PUZZLE_STAT_SIZE,
    SPLIT_FOOTER_GAP, SPLIT_FOOTER_H, SPLIT_SECTION_GAP, SPLIT_SMALL_SIZE, Theme,
};
use crate::ui::board::{self, BoardAction, BoardOverlay, BoardState, Mode};
use crate::ui::split;
use crate::ui::widgets::{self, ButtonKind};

/// One background import of the bundled puzzle pack.
pub type PuzzleImportJob = Job<Result<Option<crate::data::puzzles::PackImport>, String>>;

/// Keyboard actions the shared shortcut handler routes here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PuzzleKey {
    Hint,
    Solution,
    Retry,
    Next,
}

/// Which F33 puzzle mode the screen is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PuzzleMode {
    Standard,
    Rush,
    Daily,
}

/// Data loaded from the database for one visit or after one write.
struct BankData {
    profile: PuzzleProfile,
    summary: PuzzleSummary,
    recent: Vec<bool>,
    theme_stats: Vec<ThemeStats>,
    bank_count: i64,
    mistake_count: i64,
    pack_label: String,
    pack_sample: bool,
    band: Vec<BandMastery>,
    rush_180: Vec<RushScore>,
    rush_300: Vec<RushScore>,
    daily_result: Option<DailyResult>,
}

/// Result of building one mistake session step on the worker.
struct MistakeStep {
    queue: Vec<MistakePuzzle>,
    index: usize,
    puzzle_id: Option<i64>,
    play: Option<Box<PuzzlePlay>>,
    source: Option<MistakeSource>,
    note: Option<String>,
}

/// Screen state kept across frames and route changes.
pub struct PuzzlesUi {
    loaded: bool,
    loading: bool,
    error: Option<String>,
    data_key: Option<(u64, i64, Option<String>)>,

    profile: PuzzleProfile,
    summary: PuzzleSummary,
    recent: Vec<bool>,
    theme_stats: Vec<ThemeStats>,
    bank_count: i64,
    mistake_count: i64,
    pack_label: String,
    pack_sample: bool,
    band: Vec<BandMastery>,
    rush_180: Vec<RushScore>,
    rush_300: Vec<RushScore>,
    daily_result: Option<DailyResult>,

    // F33 mode state.
    mode: PuzzleMode,
    rush_seconds: u32,
    rush: Option<RushState>,
    rush_excluded: Vec<String>,
    rush_saved: bool,
    rush_last_tick: Option<std::time::Instant>,
    daily_day: String,

    // Filters. `band_filter` is a band index 0..3 or None for every rating.
    theme: Option<String>,
    band_filter: Option<usize>,
    opening: String,
    opening_applied: String,

    // Active puzzle.
    play: Option<Box<PuzzlePlay>>,
    recorded: bool,
    hint: Option<String>,
    solution: Vec<String>,
    feedback: Option<String>,
    board: BoardState,
    flip: bool,
    pieces: PieceArt,
    pieces_rev: Option<u64>,
    started_at: i64,
    want_next: bool,

    // Personalised mistake session (F54).
    mistake_active: bool,
    mistake_queue: Vec<MistakePuzzle>,
    mistake_index: usize,
    mistake_puzzle_id: Option<i64>,
    mistake_source: Option<MistakeSource>,
    mistake_note: Option<String>,
    request_mistakes: Option<Option<String>>,
    request_mistake_single: Option<i64>,

    data_job: Option<Job<Result<BankData, String>>>,
    next_job: Option<Job<Result<Option<Box<PuzzlePlay>>, String>>>,
    mistake_job: Option<Job<Result<MistakeStep, String>>>,
}

impl Default for PuzzlesUi {
    fn default() -> Self {
        Self {
            loaded: false,
            loading: false,
            error: None,
            data_key: None,
            profile: PuzzleProfile::default(),
            summary: PuzzleSummary::default(),
            recent: Vec::new(),
            theme_stats: Vec::new(),
            bank_count: 0,
            mistake_count: 0,
            pack_label: String::new(),
            pack_sample: false,
            band: Vec::new(),
            rush_180: Vec::new(),
            rush_300: Vec::new(),
            daily_result: None,
            mode: PuzzleMode::Standard,
            rush_seconds: RUSH_SECONDS[0],
            rush: None,
            rush_excluded: Vec::new(),
            rush_saved: true,
            rush_last_tick: None,
            daily_day: String::new(),
            theme: None,
            band_filter: None,
            opening: String::new(),
            opening_applied: String::new(),
            play: None,
            recorded: false,
            hint: None,
            solution: Vec::new(),
            feedback: None,
            board: BoardState::default(),
            flip: false,
            pieces: PieceArt::new(),
            pieces_rev: None,
            started_at: 0,
            want_next: false,
            mistake_active: false,
            mistake_queue: Vec::new(),
            mistake_index: 0,
            mistake_puzzle_id: None,
            mistake_source: None,
            mistake_note: None,
            request_mistakes: None,
            request_mistake_single: None,
            data_job: None,
            next_job: None,
            mistake_job: None,
        }
    }
}

impl PuzzlesUi {
    /// Start a puzzle from a pathway node: theme key (optional) and band.
    pub fn start_from_pathway(&mut self, theme: Option<String>, band: Option<usize>) {
        self.theme = theme;
        self.band_filter = band.map(|b| b.min(BAND_LABELS.len() - 1));
        self.opening.clear();
        self.opening_applied.clear();
        self.mistake_active = false;
        self.mistake_source = None;
        self.mistake_note = None;
        self.play = None;
        self.recorded = false;
        self.hint = None;
        self.solution.clear();
        self.feedback = None;
        self.board.clear();
        self.want_next = true;
        self.loaded = false;
        self.data_key = None;
    }

    /// Queue a mistake session filtered by one theme (Pathway Map node).
    pub fn request_mistake_theme(&mut self, theme: Option<String>) {
        self.request_mistakes = Some(theme);
    }

    /// Queue a mistake session for one specific puzzle (Today plan item).
    pub fn request_mistake_puzzle(&mut self, puzzle_id: i64) {
        self.request_mistake_single = Some(puzzle_id);
        self.request_mistakes = Some(None);
    }

    /// Drop cached totals so the next visit reloads them (after a pack import
    /// or a profile recompute).
    pub fn invalidate(&mut self) {
        self.loaded = false;
        self.data_key = None;
    }

    /// Harness-only: true once bank totals and the active puzzle have loaded
    /// with no worker job in flight.
    pub(crate) fn perf_ready(&self) -> bool {
        self.loaded
            && self.data_job.is_none()
            && self.next_job.is_none()
            && self.mistake_job.is_none()
    }

    /// Harness-only: number of puzzles in the local bank.
    pub(crate) fn perf_bank_count(&self) -> i64 {
        self.bank_count
    }

    fn sync_pieces(&mut self, app: &App) {
        board::sync_pieces(&mut self.pieces, &mut self.pieces_rev, app);
    }

    fn query(&self) -> PuzzleQuery {
        let (min_rating, max_rating) = match self.band_filter {
            Some(band) => band_bounds(band),
            None => (
                crate::data::puzzles::MIN_PUZZLE_RATING,
                crate::data::puzzles::MAX_PUZZLE_RATING,
            ),
        };
        let opening = self.opening.trim();
        PuzzleQuery {
            theme: self.theme.clone(),
            opening: (!opening.is_empty()).then(|| opening.to_string()),
            min_rating,
            max_rating,
        }
    }

    fn pump(&mut self) {
        if let Some(job) = self.data_job.as_mut()
            && let Some(result) = job.poll()
        {
            self.data_job = None;
            self.loading = false;
            match result {
                Ok(data) => {
                    self.profile = data.profile;
                    self.summary = data.summary;
                    self.recent = data.recent;
                    self.theme_stats = data.theme_stats;
                    self.bank_count = data.bank_count;
                    self.mistake_count = data.mistake_count;
                    self.pack_label = data.pack_label;
                    self.pack_sample = data.pack_sample;
                    self.band = data.band;
                    self.rush_180 = data.rush_180;
                    self.rush_300 = data.rush_300;
                    self.daily_result = data.daily_result;
                    self.loaded = true;
                    self.error = None;
                }
                Err(e) => {
                    self.error = Some(e);
                    self.loaded = false;
                }
            }
        }
        if let Some(job) = self.next_job.as_mut()
            && let Some(result) = job.poll()
        {
            self.next_job = None;
            match result {
                Ok(Some(play)) => self.setup_play(*play),
                Ok(None) => {
                    self.play = None;
                    self.feedback = Some(
                        "No puzzles match these filters. Try another theme or widen the rating."
                            .into(),
                    );
                }
                Err(e) => {
                    self.play = None;
                    self.feedback = Some(format!("Could not load a puzzle: {e}"));
                }
            }
        }
        if let Some(job) = self.mistake_job.as_mut()
            && let Some(result) = job.poll()
        {
            self.mistake_job = None;
            match result {
                Ok(step) => self.apply_mistake_step(step),
                Err(e) => {
                    self.mistake_active = false;
                    self.mistake_note = Some(format!("Could not load the mistake session: {e}"));
                }
            }
        }
    }

    fn apply_mistake_step(&mut self, step: MistakeStep) {
        self.mistake_queue = step.queue;
        self.mistake_index = step.index;
        self.mistake_puzzle_id = step.puzzle_id;
        self.mistake_source = step.source;
        self.mistake_note = step.note;
        if let Some(play) = step.play {
            self.setup_play(*play);
        } else {
            self.play = None;
            self.mistake_active = false;
        }
    }

    fn setup_play(&mut self, play: PuzzlePlay) {
        if self.mode == PuzzleMode::Rush && !self.rush_excluded.contains(&play.record.id) {
            self.rush_excluded.push(play.record.id.clone());
        }
        self.flip = play.game.turn() == PieceColour::Black;
        self.play = Some(Box::new(play));
        self.recorded = false;
        self.hint = None;
        self.solution.clear();
        self.feedback = None;
        self.board.clear();
        self.started_at = crate::data::now();
    }

    fn ensure_data(&mut self, app: &mut App) {
        if self.data_job.is_some() {
            return;
        }
        let rev = crate::data::mutation_generation();
        let key = (rev, app.active_profile, self.theme.clone());
        if self.data_key.as_ref() == Some(&key) {
            return;
        }
        self.data_key = Some(key);
        self.loading = true;
        let profile = app.active_profile;
        let theme = self.theme.clone();
        let job = app.db_job(move |db| {
            let profile_row = db
                .ensure_puzzle_profile(profile)
                .map_err(|e| format!("Could not load your puzzle profile: {e}"))?;
            let summary = db
                .puzzle_summary(profile)
                .map_err(|e| format!("Could not read puzzle totals: {e}"))?;
            let recent = db
                .puzzle_recent_results(profile, 10)
                .map_err(|e| format!("Could not read recent puzzle results: {e}"))?;
            let theme_stats = db
                .puzzle_theme_stats(profile)
                .map_err(|e| format!("Could not read theme accuracy: {e}"))?;
            let bank_count = db
                .puzzle_count()
                .map_err(|e| format!("Could not count the puzzle bank: {e}"))?;
            let mistake_count = db
                .mistake_puzzle_count(profile)
                .map_err(|e| format!("Could not count your mistake puzzles: {e}"))?;
            let mastery: MasteryConfig = db.mastery_config(profile);
            let band = match &theme {
                Some(t) => db
                    .band_mastery(profile, t, mastery)
                    .map_err(|e| format!("Could not read band mastery: {e}"))?,
                None => Vec::new(),
            };
            let mut pack_label = db
                .get_setting(profile, "puzzles.pack_label")
                .ok()
                .flatten()
                .unwrap_or_default();
            let mut pack_sample = db
                .get_setting(profile, "puzzles.pack_sample")
                .ok()
                .flatten()
                .is_some_and(|v| v == "1");
            if pack_label.is_empty()
                && let Some(path) = crate::data::puzzles::find_bundled_pack()
                && let Ok(meta) = crate::data::puzzles::read_pack_meta(&path)
            {
                pack_label = meta.label.clone();
                pack_sample = meta.is_sample();
                let _ = db.set_setting(profile, "puzzles.pack_label", &pack_label);
                let _ = db.set_setting(
                    profile,
                    "puzzles.pack_sample",
                    if pack_sample { "1" } else { "0" },
                );
            }
            let today = crate::data::format_date(crate::data::now());
            let daily_band =
                band_for_rating(profile_row.rating.clamp(0, i64::from(u32::MAX)) as u32);
            let daily_result = db
                .daily_result(profile, &today, daily_band)
                .map_err(|e| format!("Could not read the Daily result: {e}"))?;
            let rush_180 = db
                .rush_high_scores(profile, 180, 5)
                .map_err(|e| format!("Could not read Rush scores: {e}"))?;
            let rush_300 = db
                .rush_high_scores(profile, 300, 5)
                .map_err(|e| format!("Could not read Rush scores: {e}"))?;
            Ok(BankData {
                profile: profile_row,
                summary,
                recent,
                theme_stats,
                bank_count,
                mistake_count,
                pack_label,
                pack_sample,
                band,
                rush_180,
                rush_300,
                daily_result,
            })
        });
        self.data_job = Some(job);
    }

    fn spawn_next(&mut self, app: &mut App) {
        if self.next_job.is_some() {
            return;
        }
        let profile = app.active_profile;
        let query = self.query();
        let now = crate::data::now();
        let job = app.db_job(move |db| {
            let record = db
                .select_puzzle(profile, &query, now)
                .map_err(|e| format!("Could not select a puzzle: {e}"))?;
            match record {
                Some(record) => {
                    let play = PuzzlePlay::start(record)?;
                    Ok(Some(Box::new(play)))
                }
                None => Ok(None),
            }
        });
        self.next_job = Some(job);
    }

    fn switch_mode(&mut self, app: &mut App, new_mode: PuzzleMode) {
        if new_mode == self.mode {
            return;
        }
        self.mode = new_mode;
        self.mistake_active = false;
        self.mistake_note = None;
        self.play = None;
        self.recorded = false;
        self.hint = None;
        self.solution.clear();
        self.feedback = None;
        self.board.clear();
        self.next_job = None;
        match new_mode {
            PuzzleMode::Standard => {
                self.want_next = true;
            }
            PuzzleMode::Rush => {
                self.begin_rush(app);
            }
            PuzzleMode::Daily => {
                self.begin_daily(app);
            }
        }
    }

    /// Harness-only: switch to Rush mode without a pointer click.
    pub(crate) fn perf_begin_rush(&mut self, app: &mut App) {
        self.switch_mode(app, PuzzleMode::Rush);
    }

    /// Harness-only: switch to Daily mode without a pointer click.
    pub(crate) fn perf_begin_daily(&mut self, app: &mut App) {
        self.switch_mode(app, PuzzleMode::Daily);
    }

    fn begin_rush(&mut self, app: &mut App) {
        self.mistake_active = false;
        self.mistake_note = None;
        self.play = None;
        self.recorded = false;
        self.hint = None;
        self.solution.clear();
        self.feedback = None;
        self.board.clear();
        self.rush = Some(RushState::new(
            self.rush_seconds,
            self.profile.rating as f64,
        ));
        self.rush_excluded.clear();
        self.rush_saved = false;
        self.rush_last_tick = Some(std::time::Instant::now());
        self.want_next = false;
        self.spawn_rush_next(app);
    }

    fn spawn_rush_next(&mut self, app: &mut App) {
        if self.next_job.is_some() {
            return;
        }
        let Some(rush) = self.rush.as_ref() else {
            return;
        };
        if rush.finished {
            return;
        }
        let target = rush.target_rating();
        let exclude = self.rush_excluded.clone();
        let job = app.db_job(move |db| {
            let record = db
                .select_rush_puzzle(target, &exclude)
                .map_err(|e| format!("Could not select a Rush puzzle: {e}"))?;
            match record {
                Some(record) => Ok(Some(Box::new(PuzzlePlay::start(record)?))),
                None => Ok(None),
            }
        });
        self.next_job = Some(job);
    }

    fn begin_daily(&mut self, app: &mut App) {
        self.mistake_active = false;
        self.mistake_note = None;
        self.play = None;
        self.recorded = false;
        self.hint = None;
        self.solution.clear();
        self.feedback = None;
        self.board.clear();
        self.want_next = false;
        let day = crate::data::format_date(crate::data::now());
        self.daily_day = day.clone();
        let rating = self.profile.rating.max(0) as u32;
        let band = band_for_rating(rating);
        let job = app.db_job(move |db| {
            let record = db
                .select_daily_puzzle(&day, band)
                .map_err(|e| format!("Could not load the Daily puzzle: {e}"))?;
            match record {
                Some(record) => Ok(Some(Box::new(PuzzlePlay::start(record)?))),
                None => Ok(None),
            }
        });
        self.next_job = Some(job);
    }

    fn finish_rush(&mut self, app: &mut App) {
        if self.rush_saved {
            return;
        }
        self.rush_saved = true;
        let Some(rush) = self.rush.clone() else {
            return;
        };
        let profile = app.active_profile;
        app.spawn_db_bg(move |db| {
            let _ = db.save_rush_score(
                profile,
                rush.total_ms.max(0) as u32 / 1000,
                rush.score,
                rush.puzzles,
                rush.strikes,
            );
        });
        self.loaded = false;
        self.data_key = None;
        self.next_job = None;
    }

    fn tick_rush(&mut self, app: &mut App) {
        if self.mode != PuzzleMode::Rush || self.rush_saved {
            return;
        }
        let now = std::time::Instant::now();
        let elapsed = self
            .rush_last_tick
            .map(|last| now.duration_since(last).as_millis() as i64)
            .unwrap_or(0);
        self.rush_last_tick = Some(now);
        let finished = if let Some(rush) = self.rush.as_mut() {
            rush.tick(elapsed);
            rush.finished
        } else {
            false
        };
        if finished {
            self.finish_rush(app);
        }
    }

    fn begin_mistake(&mut self, app: &mut App, theme: Option<String>, only: Option<i64>) {
        if self.mistake_job.is_some() {
            return;
        }
        self.mistake_active = true;
        self.play = None;
        self.recorded = false;
        self.hint = None;
        self.solution.clear();
        self.feedback = None;
        self.board.clear();
        self.mistake_note = None;
        self.mistake_source = None;
        self.mistake_queue.clear();
        self.mistake_index = 0;
        self.mistake_puzzle_id = None;
        self.want_next = false;
        let profile = app.active_profile;
        let job = app.db_job(move |db| {
            let now = crate::data::now();
            let due = db
                .due_mistake_puzzles(profile, now)
                .map_err(|e| format!("Could not read due mistake puzzles: {e}"))?;
            let all = db
                .mistake_puzzles(profile)
                .map_err(|e| format!("Could not read mistake puzzles: {e}"))?;
            let due_ids: std::collections::HashSet<i64> = due.iter().map(|p| p.id).collect();
            let mut queue: Vec<MistakePuzzle> = all
                .into_iter()
                .filter(|p| match theme.as_deref() {
                    Some(t) => p.themes.iter().any(|x| x == t),
                    None => true,
                })
                .collect();
            queue.sort_by_key(|p| !due_ids.contains(&p.id));
            if let Some(id) = only {
                queue.retain(|p| p.id == id);
            }
            if queue.is_empty() {
                return Ok(MistakeStep {
                    queue,
                    index: 0,
                    puzzle_id: None,
                    play: None,
                    source: None,
                    note: Some(
                        "No mistake puzzles yet. Review a game so the profile can build them."
                            .into(),
                    ),
                });
            }
            mistake_step(db, profile, queue, 0)
        });
        self.mistake_job = Some(job);
    }

    fn spawn_next_mistake(&mut self, app: &mut App) {
        if self.mistake_job.is_some() {
            return;
        }
        let next_index = self.mistake_index + 1;
        if next_index >= self.mistake_queue.len() {
            self.mistake_active = false;
            self.play = None;
            self.mistake_source = None;
            self.mistake_puzzle_id = None;
            self.mistake_note = Some("Mistake session complete.".into());
            self.feedback = None;
            return;
        }
        let profile = app.active_profile;
        let queue = self.mistake_queue.clone();
        let job = app.db_job(move |db| mistake_step(db, profile, queue, next_index));
        self.mistake_job = Some(job);
    }

    fn record_if_needed(&mut self, app: &mut App) {
        if self.recorded {
            return;
        }
        let Some(play) = self.play.as_ref() else {
            return;
        };
        if play.status == PlayStatus::Playing {
            return;
        }
        self.recorded = true;
        let profile = app.active_profile;
        let solved = play.status == PlayStatus::Solved;
        let attempted = play.attempted_move.clone();
        let duration = (crate::data::now() - self.started_at).clamp(0, i64::from(u32::MAX)) as u32;
        if self.mistake_active {
            if let Some(id) = self.mistake_puzzle_id {
                app.spawn_db_bg(move |db| {
                    let _ = db.review_mistake_puzzle(profile, id, solved, crate::data::now());
                });
            }
        } else if self.mode == PuzzleMode::Rush {
            let finished = if let Some(rush) = self.rush.as_mut() {
                rush.answer(solved);
                rush.finished
            } else {
                false
            };
            if finished {
                self.finish_rush(app);
            }
        } else if self.mode == PuzzleMode::Daily {
            let day = self.daily_day.clone();
            let puzzle_id = play.record.id.clone();
            let rating = self.profile.rating.max(0) as u32;
            let band = band_for_rating(rating);
            app.spawn_db_bg(move |db| {
                let _ = db.save_daily_result(profile, &day, band, &puzzle_id, solved, duration);
            });
            self.loaded = false;
            self.data_key = None;
        } else {
            let puzzle_id = play.record.id.clone();
            app.spawn_db_bg(move |db| {
                let mastery = db.mastery_config(profile);
                let _ = db.record_puzzle_result(
                    profile,
                    &puzzle_id,
                    solved,
                    attempted.as_deref(),
                    Some(duration),
                    crate::data::now(),
                    mastery,
                );
            });
        }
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
                let uci = squares_uci(from, to, promotion);
                self.board.pending_promotion = None;
                self.submit_move(app, &uci);
            }
        }
    }

    fn submit_move(&mut self, app: &mut App, uci: &str) {
        let Some(play) = self.play.as_mut() else {
            return;
        };
        let outcome = play.submit(uci);
        match outcome {
            crate::learn::puzzles::MoveOutcome::Illegal => {
                self.feedback = Some("That move is not legal here.".into());
                self.board.cancel_interaction();
            }
            crate::learn::puzzles::MoveOutcome::Wrong => {
                self.feedback = Some("Not the move. Try again or show the solution.".into());
                self.hint = None;
                self.board.cancel_interaction();
                self.record_if_needed(app);
            }
            crate::learn::puzzles::MoveOutcome::Correct { solved } => {
                if let Some((from, to)) = play.last_move {
                    self.board.last_move = Some((from, to));
                }
                self.hint = None;
                if solved {
                    self.feedback = Some("Solved.".into());
                    self.record_if_needed(app);
                } else {
                    self.feedback = Some("Correct. Keep going.".into());
                }
            }
            crate::learn::puzzles::MoveOutcome::NotPlaying => {}
        }
    }

    fn apply_hint(&mut self) {
        let Some(play) = self.play.as_mut() else {
            return;
        };
        if let Some(uci) = play.hint_uci() {
            self.feedback = Some(format!("Hint: {uci}"));
            self.hint = Some(uci);
        }
    }

    fn apply_solution(&mut self, app: &mut App) {
        let Some(play) = self.play.as_mut() else {
            return;
        };
        let line = play.reveal();
        if line.is_empty() {
            return;
        }
        for uci in &line {
            if play.game.play_uci(uci).is_ok()
                && let Some(entry) = play.game.last_entry()
            {
                let from = crate::chess_core::move_from(entry.mv);
                let to = crate::chess_core::move_to(entry.mv);
                if let (Some(from), Some(to)) = (from, to) {
                    play.last_move = Some((from, to));
                }
            }
        }
        if let Some((from, to)) = play.last_move {
            self.board.last_move = Some((from, to));
        }
        self.hint = None;
        self.feedback = Some("Solution shown.".into());
        self.solution = line;
        self.record_if_needed(app);
    }

    fn apply_retry(&mut self) {
        let Some(play) = self.play.as_mut() else {
            return;
        };
        play.retry();
        self.recorded = false;
        self.hint = None;
        self.solution.clear();
        self.feedback = Some("Try again.".into());
        self.board.clear();
        self.started_at = crate::data::now();
    }

    /// Route a keyboard shortcut into the screen.
    pub fn handle_key(&mut self, app: &mut App, key: PuzzleKey) {
        match key {
            PuzzleKey::Hint => self.apply_hint(),
            PuzzleKey::Solution => self.apply_solution(app),
            PuzzleKey::Retry => self.apply_retry(),
            PuzzleKey::Next => {
                if self.mistake_active {
                    self.spawn_next_mistake(app);
                } else {
                    self.want_next = true;
                    self.spawn_next(app);
                }
            }
        }
    }
}

/// Build a mistake session step on the worker.
fn mistake_step(
    db: &crate::data::Db,
    profile: i64,
    queue: Vec<MistakePuzzle>,
    index: usize,
) -> Result<MistakeStep, String> {
    let Some(puzzle) = queue.get(index) else {
        return Ok(MistakeStep {
            queue,
            index,
            puzzle_id: None,
            play: None,
            source: None,
            note: Some("Mistake session complete.".into()),
        });
    };
    let puzzle_id = puzzle.id;
    let id = format!("mistake-{puzzle_id}");
    let play = PuzzlePlay::start_single(
        &puzzle.fen,
        &puzzle.solution_move,
        puzzle.accepted_moves(),
        puzzle.themes.clone(),
        puzzle.rating,
        &id,
    )?;
    let source = db
        .mistake_source(profile, puzzle.source_game_id)
        .map_err(|e| format!("Could not read the source game: {e}"))?;
    Ok(MistakeStep {
        queue,
        index,
        puzzle_id: Some(puzzle_id),
        play: Some(Box::new(play)),
        source,
        note: None,
    })
}

fn square_name(square: Square) -> String {
    let file = (b'a' + square.file() as u8) as char;
    let rank = square.rank() as u8 + 1;
    format!("{file}{rank}")
}

fn squares_uci(from: Square, to: Square, promotion: Option<Role>) -> String {
    let mut text = format!("{}{}", square_name(from), square_name(to));
    if let Some(role) = promotion {
        text.push(match role {
            Role::Knight => 'n',
            Role::Bishop => 'b',
            Role::Rook => 'r',
            _ => 'q',
        });
    }
    text
}

fn hint_squares(play: &PuzzlePlay, hint: Option<&str>) -> Option<(Square, Square)> {
    let uci = hint?;
    let mv = crate::chess_core::parse_uci(play.game.position(), uci)?;
    Some((
        crate::chess_core::move_from(mv)?,
        crate::chess_core::move_to(mv)?,
    ))
}

fn overlay_for(play: &PuzzlePlay, hint: Option<&str>, animate: bool) -> BoardOverlay {
    let mut overlay = BoardOverlay {
        animate,
        ..BoardOverlay::default()
    };
    if let Some((from, to)) = hint_squares(play, hint) {
        overlay.arrow = Some((from, to));
    }
    overlay
}

/// Run a keyboard shortcut from the shared handler.
pub fn handle_shortcut(app: &mut App, key: PuzzleKey) {
    let mut state = std::mem::take(&mut app.puzzles_ui);
    state.handle_key(app, key);
    state.pump();
    app.puzzles_ui = state;
}

/// Flip the active puzzle board (F shortcut).
pub fn flip_active(app: &mut App) {
    app.puzzles_ui.flip = !app.puzzles_ui.flip;
}

/// Cancel a board selection (Escape).
pub fn cancel_board_interaction(app: &mut App) {
    app.puzzles_ui.board.cancel_interaction();
}

/// Current puzzle FEN for Ctrl+C.
pub fn current_fen(app: &App) -> Option<String> {
    app.puzzles_ui.play.as_ref().map(|play| play.game.fen())
}

#[derive(Default)]
struct Pending {
    board_action: Option<BoardAction>,
    mode_change: Option<PuzzleMode>,
    solve: bool,
    hint: bool,
    solution: bool,
    retry: bool,
    next: bool,
    open_review: Option<(i64, usize)>,
    exit_mistake: bool,
    filters_changed: bool,
    apply_opening: bool,
    rush_seconds_change: Option<u32>,
    restart_rush: bool,
    reload_daily: bool,
}

fn mode_description(mode: PuzzleMode) -> &'static str {
    match mode {
        PuzzleMode::Standard => "Standard mode. Unlimited offline puzzles, rated to your level.",
        PuzzleMode::Rush => "Rush mode. Three or five minutes, three strikes, rising difficulty.",
        PuzzleMode::Daily => {
            "Daily puzzle. The same position for everyone in your rating band today."
        }
    }
}

/// Draw the Puzzles screen.
pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    app.ensure_puzzle_pack();
    let theme = app.theme().clone();
    let board_theme = app.board_theme();
    let animate = !app.perf.reduced_motion;
    let importing = app.puzzle_import_job.is_some();

    let mut state = std::mem::take(&mut app.puzzles_ui);
    state.sync_pieces(app);
    state.pump();
    state.tick_rush(app);
    if state.mode == PuzzleMode::Rush && state.rush.as_ref().is_some_and(|rush| !rush.finished) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
    }

    // A prepared mistake request from Insights (F31 handoff to F54).
    if let Some(request) = app.mistake_request.take() {
        if request.is_empty() {
            state.mistake_active = false;
            state.feedback =
                Some("No reviewed problem moves to practise yet. Review a game first.".into());
        } else {
            state.begin_mistake(app, None, None);
        }
    }
    if let Some(theme_filter) = state.request_mistakes.take() {
        let only = state.request_mistake_single.take();
        state.begin_mistake(app, theme_filter, only);
    }

    state.ensure_data(app);
    state.pump();

    // Start a puzzle when a pathway handoff, keyboard Next or the green
    // Solve Puzzles button asked for one. Opening Puzzles from the rail stays
    // idle with the start position on the board.
    if state.mode == PuzzleMode::Standard
        && state.want_next
        && state.loaded
        && state.bank_count > 0
        && state.play.is_none()
        && state.next_job.is_none()
        && state.mistake_job.is_none()
        && !state.mistake_active
        && state.mistake_note.is_none()
    {
        state.want_next = false;
        state.spawn_next(app);
        state.pump();
    }

    let mut pending = Pending::default();

    let window = ui.ctx().content_rect();
    let area = ui.available_rect_before_wrap();
    let geo = split::geometry(window, area);

    // Left: shared live-size board, always exactly the split board side.
    let mut board_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("puzzles-board")
            .max_rect(geo.board_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    board_ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    if let Some(play) = state.play.as_ref() {
        let overlay = overlay_for(play, state.hint.as_deref(), animate);
        let mode = if play.status == PlayStatus::Playing {
            Mode::Play {
                player: play.game.turn(),
            }
        } else {
            Mode::Locked
        };
        let (_, action) = board::show(
            &mut board_ui,
            &board_theme,
            &mut state.pieces,
            &play.game,
            state.flip,
            geo.board_side,
            &mut state.board,
            &overlay,
            mode,
        );
        if let Some(action) = action {
            pending.board_action = Some(action);
        }
    } else {
        let game = crate::chess_core::Game::new();
        let overlay = BoardOverlay::default();
        let _ = board::show(
            &mut board_ui,
            &board_theme,
            &mut state.pieces,
            &game,
            false,
            geo.board_side,
            &mut state.board,
            &overlay,
            Mode::Locked,
        );
    }

    // Right: one side panel, matching the live panel surface and width.
    if !geo.collapsed {
        split::panel(ui, &theme, geo.panel_rect, "puzzles-panel", |pui, _inner| {
            draw_panel(pui, &theme, &mut state, &mut pending, importing);
        });
    }

    // Apply the actions collected while drawing.
    if let Some(action) = pending.board_action.take() {
        state.apply_board_action(app, action);
    }
    if let Some(new_mode) = pending.mode_change.take() {
        state.switch_mode(app, new_mode);
    }
    if pending.solve {
        state.mistake_active = false;
        state.mistake_note = None;
        state.mistake_source = None;
        state.mistake_puzzle_id = None;
        state.feedback = None;
        state.play = None;
        state.board.clear();
        state.want_next = true;
    }
    if pending.hint {
        state.apply_hint();
    }
    if pending.apply_opening {
        state.opening_applied = state.opening.trim().to_string();
        state.play = None;
        state.recorded = false;
        state.hint = None;
        state.solution.clear();
        state.feedback = None;
        state.board.clear();
        state.want_next = true;
        state.mistake_active = false;
        state.mistake_note = None;
    }
    if pending.filters_changed {
        state.play = None;
        state.recorded = false;
        state.hint = None;
        state.solution.clear();
        state.feedback = None;
        state.board.clear();
        state.want_next = true;
        state.mistake_active = false;
        state.mistake_note = None;
    }
    if pending.solution {
        state.apply_solution(app);
    }
    if pending.retry {
        state.apply_retry();
    }
    if pending.next {
        if state.mistake_active {
            state.spawn_next_mistake(app);
        } else if state.mode == PuzzleMode::Rush {
            state.spawn_rush_next(app);
        } else if state.mode == PuzzleMode::Standard {
            state.want_next = true;
            state.spawn_next(app);
        }
    }
    if pending.exit_mistake {
        state.mistake_active = false;
        state.mistake_source = None;
        state.mistake_note = None;
        state.play = None;
        state.board.clear();
        state.want_next = true;
    }
    if let Some(seconds) = pending.rush_seconds_change {
        state.rush_seconds = seconds;
        if state.mode == PuzzleMode::Rush {
            state.begin_rush(app);
        }
    }
    if pending.restart_rush && state.mode == PuzzleMode::Rush {
        state.begin_rush(app);
    }
    if pending.reload_daily && state.mode == PuzzleMode::Daily {
        state.begin_daily(app);
    }
    if state.want_next
        && state.mode == PuzzleMode::Standard
        && state.loaded
        && state.bank_count > 0
        && state.play.is_none()
        && state.next_job.is_none()
        && state.mistake_job.is_none()
        && !state.mistake_active
    {
        state.want_next = false;
        state.spawn_next(app);
    }
    if state.mode == PuzzleMode::Rush
        && state.recorded
        && state.rush.as_ref().is_some_and(|rush| !rush.finished)
        && state
            .play
            .as_ref()
            .is_some_and(|play| play.status != PlayStatus::Playing)
        && state.next_job.is_none()
    {
        state.spawn_rush_next(app);
    }
    state.pump();

    let open_review = pending.open_review.take();
    app.puzzles_ui = state;
    if let Some((game_id, ply)) = open_review {
        crate::ui::screens::insights::open_source(app, ui.ctx(), game_id, ply);
    }
}

fn draw_panel(
    ui: &mut Ui,
    theme: &Theme,
    state: &mut PuzzlesUi,
    pending: &mut Pending,
    importing: bool,
) {
    split::panel_header(ui, theme, "route-puzzles", "Puzzles");
    ui.add_space(SPLIT_SECTION_GAP);

    draw_stats_row(ui, theme, state);
    ui.add_space(PUZZLE_SECTION_GAP);

    split::bubble(ui, theme, "route-puzzles", mode_description(state.mode));
    ui.add_space(PUZZLE_SECTION_GAP);

    draw_progress_summary(ui, theme, state);
    ui.add_space(PUZZLE_SECTION_GAP);

    let footer_h = footer_height(state);
    let scroll_h = (ui.available_height() - footer_h - SPLIT_FOOTER_GAP).max(120.0);
    let width = ui.available_width();
    ui.allocate_ui_with_layout(vec2(width, scroll_h), Layout::top_down(Align::Min), |ui| {
        egui::ScrollArea::vertical()
            .id_salt("puzzles-panel-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                draw_scroll(ui, theme, state, pending, importing);
            });
    });
    ui.add_space(SPLIT_FOOTER_GAP);
    draw_footer(ui, theme, state, pending);
}

/// Idle stat chips under the panel header: rating and streak (flame + count).
fn draw_stats_row(ui: &mut Ui, theme: &Theme, state: &PuzzlesUi) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = PUZZLE_STAT_GAP;
        let rating = stat_chip(
            ui,
            theme,
            None,
            &format!("Rating {}", state.profile.rating),
            theme.text.c(),
            theme.text_dim.c(),
        );
        rating.on_hover_text("Puzzle rating");
        let (streak_colour, flame_colour) = if state.profile.streak > 0 {
            (theme.text.c(), theme.accent.c())
        } else {
            (theme.text_dim.c(), theme.text_dim.c())
        };
        let streak = stat_chip(
            ui,
            theme,
            Some("flame"),
            &state.profile.streak.to_string(),
            streak_colour,
            flame_colour,
        );
        streak.on_hover_text("Current streak");
    });
}

fn stat_chip(
    ui: &mut Ui,
    theme: &Theme,
    icon: Option<&str>,
    text: &str,
    text_colour: egui::Color32,
    icon_colour: egui::Color32,
) -> egui::Response {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), fonts::heading(PUZZLE_STAT_SIZE), text_colour);
    let icon_w = if icon.is_some() {
        PUZZLE_STAT_ICON + PUZZLE_STAT_ICON_GAP
    } else {
        0.0
    };
    let width = galley.size().x + icon_w + PUZZLE_STAT_PAD_X * 2.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, PUZZLE_STAT_H), Sense::hover());
    let cr = CornerRadius::same((theme.radius.clamp(0.0, 10.0) as u8).min(10));
    let painter = ui.painter();
    painter.rect_filled(rect, cr, theme.surface_2.c());
    painter.rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, theme.border.c()),
        egui::StrokeKind::Inside,
    );
    let mut left = rect.left() + PUZZLE_STAT_PAD_X;
    if let Some(name) = icon {
        let icon_rect = egui::Rect::from_center_size(
            pos2(left + PUZZLE_STAT_ICON * 0.5, rect.center().y),
            vec2(PUZZLE_STAT_ICON, PUZZLE_STAT_ICON),
        );
        icons::paint(ui, name, icon_rect, icon_colour);
        left += PUZZLE_STAT_ICON + PUZZLE_STAT_ICON_GAP;
    }
    ui.painter().galley(
        pos2(left, rect.center().y - galley.size().y * 0.5),
        galley,
        text_colour,
    );
    response
}

/// Progress toward the next rating band, or the last ten results once the
/// top band has no next goal left to climb.
fn draw_progress_summary(ui: &mut Ui, theme: &Theme, state: &PuzzlesUi) {
    let rating = state.profile.rating.max(0) as u32;
    let band = band_for_rating(rating);
    if band + 1 < BAND_LABELS.len() {
        let (lo, _) = band_bounds(band);
        let next_lo = band_bounds(band + 1).0;
        let frac = if next_lo > lo {
            (rating.saturating_sub(lo) as f32) / ((next_lo - lo) as f32)
        } else {
            1.0
        };
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Next band · {}", band_label(band + 1)))
                    .font(fonts::prose(SPLIT_SMALL_SIZE))
                    .color(theme.text_dim.c()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{rating} / {next_lo}"))
                        .font(fonts::mono(10.5))
                        .color(theme.text_dim.c()),
                );
            });
        });
        ui.add_space(4.0);
        widgets::progress(ui, theme, frac.clamp(0.0, 1.0), PUZZLE_PROGRESS_H);
    } else {
        draw_recent_strip(ui, theme, &state.recent);
    }
}

fn draw_recent_strip(ui: &mut Ui, theme: &Theme, recent: &[bool]) {
    ui.label(
        RichText::new("Last 10")
            .font(fonts::prose(SPLIT_SMALL_SIZE))
            .color(theme.text_dim.c()),
    );
    ui.add_space(4.0);
    if recent.is_empty() {
        ui.label(
            RichText::new("No attempts yet")
                .font(fonts::prose(SPLIT_SMALL_SIZE))
                .color(theme.text_dim.c()),
        );
        return;
    }
    let start = recent.len().saturating_sub(10);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = PUZZLE_MARK_GAP;
        for solved in &recent[start..] {
            let (rect, response) =
                ui.allocate_exact_size(vec2(PUZZLE_MARK, PUZZLE_MARK), Sense::hover());
            let radius = CornerRadius::same((PUZZLE_MARK * 0.3).round() as u8);
            if *solved {
                ui.painter().rect_filled(rect, radius, theme.good.c());
                let icon_rect = egui::Rect::from_center_size(
                    rect.center(),
                    vec2(PUZZLE_MARK_ICON, PUZZLE_MARK_ICON),
                );
                icons::paint(ui, "check", icon_rect, theme.on_accent());
            } else {
                ui.painter().rect_filled(rect, radius, theme.surface_2.c());
                ui.painter().rect_stroke(
                    rect,
                    radius,
                    Stroke::new(1.0, theme.bad.c()),
                    egui::StrokeKind::Inside,
                );
                let icon_rect = egui::Rect::from_center_size(
                    rect.center(),
                    vec2(PUZZLE_MARK_ICON, PUZZLE_MARK_ICON),
                );
                icons::paint(ui, "result-loss", icon_rect, theme.bad.c());
            }
            let _ = response.on_hover_text(if *solved { "Solved" } else { "Not solved" });
        }
    });
}

fn draw_scroll(
    ui: &mut Ui,
    theme: &Theme,
    state: &mut PuzzlesUi,
    pending: &mut Pending,
    importing: bool,
) {
    let mut mode_idx = match state.mode {
        PuzzleMode::Standard => 0usize,
        PuzzleMode::Rush => 1,
        PuzzleMode::Daily => 2,
    };
    if widgets::segmented(
        ui,
        theme,
        egui::Id::unique("puzzle-mode"),
        &["Standard", "Rush", "Daily"],
        &mut mode_idx,
    ) {
        let new_mode = match mode_idx {
            1 => PuzzleMode::Rush,
            2 => PuzzleMode::Daily,
            _ => PuzzleMode::Standard,
        };
        pending.mode_change = Some(new_mode);
    }
    ui.add_space(PUZZLE_SECTION_GAP);

    if let Some(error) = state.error.clone() {
        ui.add(
            egui::Label::new(
                RichText::new(error)
                    .font(fonts::prose(12.5))
                    .color(theme.bad.c()),
            )
            .wrap(),
        );
        ui.add_space(PUZZLE_SECTION_GAP);
    }

    if importing && state.bank_count == 0 {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.add_space(8.0);
            ui.add(
                egui::Label::new(
                    RichText::new("Importing the offline puzzle bank. This happens once.")
                        .font(fonts::prose(12.5))
                        .color(theme.text.c()),
                )
                .wrap(),
            );
        });
        ui.add_space(PUZZLE_SECTION_GAP);
    } else if state.loaded && state.bank_count == 0 && !importing {
        widgets::section_label(ui, theme, "No puzzles yet");
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "The puzzle bank is empty. Build the packed puzzle file with tools/build_puzzle_pack.rs and place it in assets/puzzles/lichess_db_puzzle.sqlite.",
                )
                .font(fonts::prose(12.0))
                .color(theme.text_dim.c()),
            )
            .wrap(),
        );
        ui.add_space(PUZZLE_SECTION_GAP);
    }

    if state.play.is_none()
        && let Some(feedback) = state.feedback.clone()
    {
        ui.add(
            egui::Label::new(
                RichText::new(feedback)
                    .font(fonts::prose(12.5))
                    .color(theme.text_dim.c()),
            )
            .wrap(),
        );
        ui.add_space(PUZZLE_SECTION_GAP);
    }

    if state.play.is_some() {
        draw_active_status(ui, theme, state, pending);
        ui.add_space(PUZZLE_SECTION_GAP);
    }
    if state.mistake_active || state.mistake_note.is_some() {
        draw_mistake_section(ui, theme, state, pending);
        ui.add_space(PUZZLE_SECTION_GAP);
    }
    if state.mode != PuzzleMode::Standard {
        draw_mode_section(ui, theme, state, pending);
        ui.add_space(PUZZLE_SECTION_GAP);
        widgets::divider(ui, theme);
        ui.add_space(PUZZLE_SECTION_GAP);
    }
    draw_training_section(ui, theme, state);
    ui.add_space(PUZZLE_SECTION_GAP);
    widgets::divider(ui, theme);
    ui.add_space(PUZZLE_SECTION_GAP);
    draw_filters_section(ui, theme, state, pending);
    ui.add_space(PUZZLE_SECTION_GAP);
    widgets::divider(ui, theme);
    ui.add_space(PUZZLE_SECTION_GAP);
    draw_theme_accuracy_section(ui, theme, state);
}

fn draw_active_status(
    ui: &mut Ui,
    theme: &Theme,
    state: &mut PuzzlesUi,
    pending: &mut Pending,
) {
    let Some(play) = state.play.as_ref() else {
        return;
    };
    let status = play.status;
    let rating = play.record.rating;
    let themes: Vec<String> = play.record.themes.iter().take(3).cloned().collect();
    let opening = play
        .record
        .opening_tags
        .first()
        .cloned()
        .unwrap_or_default();
    let turn = play.game.turn();
    let promo = state.board.pending_promotion;

    ui.horizontal_wrapped(|ui| {
        if state.mode == PuzzleMode::Rush
            && let Some(rush) = state.rush.as_ref()
        {
            let secs = rush.remaining_ms / 1000;
            widgets::chip(
                ui,
                theme,
                &format!("{:02}:{:02}", secs / 60, secs % 60),
                if rush.remaining_ms <= 30_000 {
                    theme.bad.c()
                } else {
                    theme.accent.c()
                },
            );
            widgets::chip(ui, theme, &format!("Score {}", rush.score), theme.text.c());
            widgets::chip(
                ui,
                theme,
                &format!(
                    "Strikes {}/{}",
                    rush.strikes,
                    crate::learn::puzzles::RUSH_STRIKES
                ),
                theme.warn.c(),
            );
        } else if state.mode == PuzzleMode::Daily {
            widgets::chip(ui, theme, "Daily", theme.accent.c());
        }
        widgets::chip(
            ui,
            theme,
            &format!("Rating {rating}"),
            theme.text_dim.c(),
        );
        for t in &themes {
            widgets::chip(ui, theme, t, theme.accent.c());
        }
        if !opening.trim().is_empty() {
            ui.label(
                RichText::new(opening)
                    .font(fonts::prose(11.0))
                    .color(theme.text_dim.c()),
            );
        }
    });
    ui.add_space(8.0);

    if let Some((from, to)) = promo {
        let mut chosen = None;
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Promote to");
            chosen = board::promotion_picker(ui, theme, &mut state.pieces, turn, 42.0);
        });
        if let Some(role) = chosen {
            state.board.pending_promotion = None;
            pending.board_action = Some(BoardAction::Move {
                from,
                to,
                promotion: Some(role),
            });
        }
        ui.add_space(8.0);
    }

    let feedback = state.feedback.clone().or_else(|| match status {
        PlayStatus::Playing => Some("Find the best move for the side to play.".to_string()),
        PlayStatus::Solved => Some("Solved.".to_string()),
        PlayStatus::Failed => Some("Not solved yet. Retry or show the solution.".to_string()),
    });
    if let Some(text) = feedback {
        let colour = match status {
            PlayStatus::Solved => theme.good.c(),
            PlayStatus::Failed => theme.bad.c(),
            PlayStatus::Playing => theme.text.c(),
        };
        ui.add(
            egui::Label::new(RichText::new(text).font(fonts::prose(12.5)).color(colour)).wrap(),
        );
    }
    if !state.solution.is_empty() {
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                RichText::new(format!("Solution: {}", state.solution.join(" ")))
                    .font(fonts::mono(11.5))
                    .color(theme.text_dim.c()),
            )
            .wrap(),
        );
    }
}

fn draw_mistake_section(
    ui: &mut Ui,
    theme: &Theme,
    state: &mut PuzzlesUi,
    pending: &mut Pending,
) {
    widgets::section_label(ui, theme, "Practice my mistakes");
    if state.mistake_active && !state.mistake_queue.is_empty() {
        ui.add_space(4.0);
        widgets::chip(
            ui,
            theme,
            &format!(
                "{} of {}",
                (state.mistake_index + 1).min(state.mistake_queue.len()),
                state.mistake_queue.len()
            ),
            theme.accent.c(),
        );
    }
    ui.add_space(4.0);
    if let Some(note) = state.mistake_note.clone() {
        ui.add(
            egui::Label::new(
                RichText::new(note)
                    .font(fonts::prose(12.0))
                    .color(theme.text_dim.c()),
            )
            .wrap(),
        );
        return;
    }
    if let Some(source) = state.mistake_source.as_ref() {
        let date = source
            .played_at
            .map(format_date)
            .unwrap_or_else(|| "date unknown".into());
        let move_no = state
            .mistake_queue
            .get(state.mistake_index)
            .map(|p| p.source_ply / 2 + 1)
            .unwrap_or(1);
        ui.add(
            egui::Label::new(
                RichText::new(format!(
                    "{} vs {} · move {} · {}",
                    source.white, source.black, move_no, date
                ))
                .font(fonts::prose(12.0))
                .color(theme.text.c()),
            )
            .wrap(),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let game_id = source.game_id;
            let ply = state
                .mistake_queue
                .get(state.mistake_index)
                .map(|p| p.source_ply)
                .unwrap_or(0);
            if widgets::button(ui, theme, "Open in Review", ButtonKind::Secondary).clicked() {
                pending.open_review = Some((game_id, ply));
            }
            if widgets::button(ui, theme, "Exit session", ButtonKind::Ghost).clicked() {
                pending.exit_mistake = true;
            }
        });
    } else {
        ui.add(
            egui::Label::new(
                RichText::new("This puzzle comes from one of your reviewed games.")
                    .font(fonts::prose(12.0))
                    .color(theme.text_dim.c()),
            )
            .wrap(),
        );
        ui.add_space(6.0);
        if widgets::button(ui, theme, "Exit session", ButtonKind::Ghost).clicked() {
            pending.exit_mistake = true;
        }
    }
}

fn draw_mode_section(
    ui: &mut Ui,
    theme: &Theme,
    state: &mut PuzzlesUi,
    pending: &mut Pending,
) {
    if state.mode == PuzzleMode::Rush {
        widgets::section_label(ui, theme, "Rush");
        ui.add_space(8.0);
        let mut idx = if state.rush_seconds == 300 { 1 } else { 0 };
        if widgets::segmented(
            ui,
            theme,
            egui::Id::unique("rush-seconds"),
            &["3 minutes", "5 minutes"],
            &mut idx,
        ) {
            pending.rush_seconds_change = Some(if idx == 1 { 300 } else { 180 });
        }
        ui.add_space(8.0);
        if let Some(rush) = state.rush.as_ref() {
            let secs = rush.remaining_ms / 1000;
            ui.horizontal_wrapped(|ui| {
                widgets::chip(
                    ui,
                    theme,
                    &format!("{:02}:{:02}", secs / 60, secs % 60),
                    if rush.remaining_ms <= 30_000 {
                        theme.bad.c()
                    } else {
                        theme.accent.c()
                    },
                );
                widgets::chip(ui, theme, &format!("Score {}", rush.score), theme.text.c());
                widgets::chip(
                    ui,
                    theme,
                    &format!("Target {}", rush.target_rating().round() as u32),
                    theme.text_dim.c(),
                );
            });
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "Strikes {}/{} · starts at rating minus {} and climbs {} per solve.",
                        rush.strikes,
                        crate::learn::puzzles::RUSH_STRIKES,
                        crate::learn::puzzles::RUSH_START_OFFSET as u32,
                        crate::learn::puzzles::RUSH_RAMP_PER_SOLVE as u32
                    ))
                    .font(fonts::prose(11.0))
                    .color(theme.text_dim.c()),
                )
                .wrap(),
            );
            if rush_saved_label(rush) {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Run finished. Score saved to your profile.")
                        .font(fonts::prose(11.5))
                        .color(theme.good.c()),
                );
            }
        }
        ui.add_space(8.0);
        if widgets::button(ui, theme, "Restart Rush", ButtonKind::Secondary).clicked() {
            pending.restart_rush = true;
        }
        ui.add_space(10.0);
        widgets::divider(ui, theme);
        ui.add_space(8.0);
        widgets::section_label(ui, theme, "High scores");
        ui.add_space(4.0);
        let scores = if state.rush_seconds == 300 {
            &state.rush_300
        } else {
            &state.rush_180
        };
        if scores.is_empty() {
            ui.label(
                RichText::new("No Rush scores yet for this time control.")
                    .font(fonts::prose(11.5))
                    .color(theme.text_dim.c()),
            );
        } else {
            for (i, score) in scores.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{}. {}", i + 1, score.score))
                            .font(fonts::mono(11.5))
                            .color(theme.text.c()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} puzzles · {} strikes",
                                score.puzzles, score.strikes
                            ))
                            .font(fonts::mono(10.0))
                            .color(theme.text_dim.c()),
                        );
                    });
                });
            }
        }
    } else {
        widgets::section_label(ui, theme, "Daily puzzle");
        ui.add_space(8.0);
        let day = if state.daily_day.is_empty() {
            crate::data::format_date(crate::data::now())
        } else {
            state.daily_day.clone()
        };
        let band = band_for_rating(state.profile.rating.max(0) as u32);
        ui.label(
            RichText::new(format!("{} · {}", day, band_label(band)))
                .font(fonts::heading(14.0))
                .color(theme.text.c()),
        );
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Deterministic by date and rating band: every player in the same band sees this position today.",
                )
                .font(fonts::prose(11.0))
                .color(theme.text_dim.c()),
            )
            .wrap(),
        );
        ui.add_space(8.0);
        if let Some(result) = state.daily_result.as_ref()
            && result.day == day
        {
            widgets::chip(
                ui,
                theme,
                if result.solved {
                    "Solved today"
                } else {
                    "Attempted today"
                },
                if result.solved {
                    theme.good.c()
                } else {
                    theme.warn.c()
                },
            );
        } else {
            widgets::chip(ui, theme, "Not completed yet", theme.text_dim.c());
        }
        ui.add_space(8.0);
        if widgets::button(ui, theme, "Reload Daily", ButtonKind::Secondary).clicked() {
            pending.reload_daily = true;
        }
    }
}

fn rush_saved_label(rush: &RushState) -> bool {
    rush.finished
}

fn draw_training_section(ui: &mut Ui, theme: &Theme, state: &PuzzlesUi) {
    widgets::section_label(ui, theme, "Your training");
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        widgets::chip(
            ui,
            theme,
            &format!("Best {}", state.profile.best_streak),
            theme.text_dim.c(),
        );
        if let Some(acc) = state.summary.accuracy() {
            widgets::chip(ui, theme, &format!("{acc:.0}% solved"), theme.good.c());
        } else {
            widgets::chip(ui, theme, "No attempts yet", theme.text_dim.c());
        }
        if state.mistake_count > 0 {
            widgets::chip(
                ui,
                theme,
                &format!("{} mistake puzzles", state.mistake_count),
                theme.warn.c(),
            );
        }
    });
    ui.add_space(4.0);
    ui.label(
        RichText::new(format!(
            "{} attempts across the offline bank",
            state.summary.attempts
        ))
        .font(fonts::prose(11.5))
        .color(theme.text_dim.c()),
    );
}

fn draw_filters_section(
    ui: &mut Ui,
    theme: &Theme,
    state: &mut PuzzlesUi,
    pending: &mut Pending,
) {
    widgets::section_label(ui, theme, "Filters");
    ui.add_space(8.0);
    let mut theme_changed = false;
    ui.label(
        RichText::new("Theme")
            .font(fonts::prose(11.5))
            .color(theme.text_dim.c()),
    );
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if widgets::button(
            ui,
            theme,
            "All themes",
            if state.theme.is_none() {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
        )
        .clicked()
        {
            state.theme = None;
            theme_changed = true;
        }
        for option in tactics::themes() {
            let selected = state.theme.as_deref() == Some(option.lichess.as_str());
            if widgets::button(
                ui,
                theme,
                &option.title,
                if selected {
                    ButtonKind::Secondary
                } else {
                    ButtonKind::Ghost
                },
            )
            .clicked()
                && !selected
            {
                state.theme = Some(option.lichess.clone());
                theme_changed = true;
            }
        }
    });
    ui.add_space(10.0);

    ui.label(
        RichText::new("Rating band")
            .font(fonts::prose(11.5))
            .color(theme.text_dim.c()),
    );
    ui.add_space(4.0);
    let current_band = state.band_filter;
    let band_options: [(&str, Option<usize>); 5] = [
        ("Any rating", None),
        (BAND_LABELS[0], Some(0)),
        (BAND_LABELS[1], Some(1)),
        (BAND_LABELS[2], Some(2)),
        (BAND_LABELS[3], Some(3)),
    ];
    let mut band_changed = false;
    ui.horizontal_wrapped(|ui| {
        for (label, value) in band_options {
            let selected = current_band == value;
            if widgets::button(
                ui,
                theme,
                label,
                if selected {
                    ButtonKind::Secondary
                } else {
                    ButtonKind::Ghost
                },
            )
            .clicked()
                && !selected
            {
                state.band_filter = value;
                band_changed = true;
            }
        }
    });
    ui.add_space(10.0);

    ui.label(
        RichText::new("Opening tag")
            .font(fonts::prose(11.5))
            .color(theme.text_dim.c()),
    );
    ui.add_space(4.0);
    let row_w = ui.available_width();
    ui.horizontal(|ui| {
        let field_w = (row_w - 84.0).max(80.0);
        let response = widgets::text_field_sized(
            ui,
            theme,
            &mut state.opening,
            "e.g. italian game",
            false,
            field_w,
        );
        if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            pending.apply_opening = true;
        }
        if widgets::button(ui, theme, "Apply", ButtonKind::Ghost).clicked() {
            pending.apply_opening = true;
        }
    });

    if theme_changed || band_changed {
        pending.filters_changed = true;
    }

    if !state.band.is_empty() {
        ui.add_space(12.0);
        widgets::divider(ui, theme);
        ui.add_space(10.0);
        widgets::section_label(
            ui,
            theme,
            &format!(
                "Band mastery: {}",
                state.theme.as_deref().unwrap_or("theme")
            ),
        );
        ui.add_space(4.0);
        for band in &state.band {
            let state_text = if band.mastered {
                "Mastered"
            } else if band.unlocked {
                if band.attempts > 0 {
                    "In progress"
                } else {
                    "Available"
                }
            } else {
                "Locked"
            };
            let colour = if band.mastered {
                theme.good.c()
            } else if band.unlocked {
                theme.accent.c()
            } else {
                theme.text_dim.c()
            };
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(band_label(band.band))
                        .font(fonts::prose(11.5))
                        .color(theme.text.c()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let detail = match band.accuracy {
                        Some(acc) => {
                            format!("{state_text} {acc:.0}% ({} tries)", band.attempts)
                        }
                        None => state_text.to_string(),
                    };
                    ui.label(RichText::new(detail).font(fonts::mono(10.5)).color(colour));
                });
            });
            ui.add_space(4.0);
            let fraction = band.recent.iter().filter(|solved| **solved).count() as f32
                / band.recent.len().max(1) as f32;
            widgets::progress(ui, theme, fraction, 4.0);
            ui.add_space(4.0);
        }
    }
}

fn draw_theme_accuracy_section(ui: &mut Ui, theme: &Theme, state: &PuzzlesUi) {
    widgets::section_label(ui, theme, "Theme accuracy");
    ui.add_space(8.0);
    if state.theme_stats.is_empty() {
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Solve puzzles to build accuracy per tactical theme. The same figures feed Insights.",
                )
                .font(fonts::prose(12.0))
                .color(theme.text_dim.c()),
            )
            .wrap(),
        );
        return;
    }
    let max_rows = 12usize;
    for row in state.theme_stats.iter().take(max_rows) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&row.theme)
                    .font(fonts::prose(12.0))
                    .color(theme.text.c()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let acc = row.accuracy().unwrap_or(0.0);
                let colour = if acc >= 80.0 {
                    theme.good.c()
                } else if acc < 60.0 {
                    theme.bad.c()
                } else {
                    theme.text_dim.c()
                };
                ui.label(
                    RichText::new(format!(
                        "{:.0}% of {} ({} solved)",
                        acc, row.attempts, row.solved
                    ))
                    .font(fonts::mono(10.5))
                    .color(colour),
                );
            });
        });
        ui.add_space(4.0);
        let fraction = row
            .accuracy()
            .map(|a| (a / 100.0) as f32)
            .unwrap_or_default();
        widgets::progress(ui, theme, fraction, 4.0);
        ui.add_space(4.0);
    }
    if state.theme_stats.len() > max_rows {
        ui.label(
            RichText::new(format!(
                "{} more themes in Insights.",
                state.theme_stats.len() - max_rows
            ))
            .font(fonts::prose(11.0))
            .color(theme.text_dim.c()),
        );
    }
}

fn footer_height(state: &PuzzlesUi) -> f32 {
    if state.play.is_some() {
        match state.mode {
            PuzzleMode::Daily => PUZZLE_CTRL_H,
            _ => PUZZLE_CTRL_H + PUZZLE_FOOTER_GAP + SPLIT_FOOTER_H,
        }
    } else {
        SPLIT_FOOTER_H
    }
}

fn draw_footer(ui: &mut Ui, theme: &Theme, state: &mut PuzzlesUi, pending: &mut Pending) {
    let width = ui.available_width();
    if state.play.is_some() {
        let rush_over = state.rush.as_ref().is_some_and(|rush| rush.finished);
        let daily = state.mode == PuzzleMode::Daily;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = PUZZLE_CTRL_GAP;
            if !daily {
                if widgets::button(ui, theme, "Hint", ButtonKind::Secondary).clicked() {
                    pending.hint = true;
                }
                if widgets::button(ui, theme, "Solution", ButtonKind::Ghost).clicked() {
                    pending.solution = true;
                }
                if widgets::button(ui, theme, "Retry", ButtonKind::Ghost).clicked() {
                    pending.retry = true;
                }
            } else if widgets::button(ui, theme, "Reload", ButtonKind::Secondary).clicked() {
                pending.reload_daily = true;
            }
            if widgets::button(ui, theme, "Flip", ButtonKind::Ghost).clicked() {
                state.flip = !state.flip;
            }
        });
        if !daily {
            ui.add_space(PUZZLE_FOOTER_GAP);
            let label = if state.mode == PuzzleMode::Rush && rush_over {
                "New Rush"
            } else if state.mistake_active {
                "Next mistake"
            } else {
                "Next puzzle"
            };
            if widgets::wide_button(
                ui,
                theme,
                None,
                label,
                ButtonKind::Primary,
                width,
                SPLIT_FOOTER_H,
            )
            .clicked()
            {
                if state.mode == PuzzleMode::Rush && rush_over {
                    pending.restart_rush = true;
                } else {
                    pending.next = true;
                }
            }
        }
        return;
    }

    let loading = state.next_job.is_some() || state.mistake_job.is_some() || state.loading;
    if state.mode == PuzzleMode::Standard {
        if state.loaded && state.bank_count > 0 && !loading {
            if widgets::wide_button(
                ui,
                theme,
                Some("play"),
                "Solve Puzzles",
                ButtonKind::Primary,
                width,
                SPLIT_FOOTER_H,
            )
            .clicked()
            {
                pending.solve = true;
            }
        } else if loading {
            wide_disabled_button(ui, theme, "Loading…", width, SPLIT_FOOTER_H);
        } else {
            wide_disabled_button(ui, theme, "Solve Puzzles", width, SPLIT_FOOTER_H);
        }
    } else if loading {
        wide_disabled_button(ui, theme, "Loading…", width, SPLIT_FOOTER_H);
    } else if state.mode == PuzzleMode::Rush {
        if widgets::wide_button(
            ui,
            theme,
            None,
            "New Rush",
            ButtonKind::Primary,
            width,
            SPLIT_FOOTER_H,
        )
        .clicked()
        {
            pending.restart_rush = true;
        }
    } else {
        wide_disabled_button(ui, theme, "Daily puzzle", width, SPLIT_FOOTER_H);
    }
}

fn wide_disabled_button(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    width: f32,
    height: f32,
) -> egui::Response {
    let font = fonts::heading(13.0);
    let colour = theme.text_dim.c();
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, colour);
    let size = vec2(
        width.max(galley.size().x + 32.0),
        height.max(galley.size().y + 16.0),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let cr = CornerRadius::same(theme.radius.clamp(1.0, 24.0).round() as u8);
    ui.painter().rect_filled(rect, cr, theme.secondary.c());
    ui.painter().rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, theme.border.c()),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, colour);
    response
}

/// Small helper used by tests to inspect the loaded bank label.
#[cfg(test)]
pub fn pack_summary(meta: &PackMeta) -> String {
    if meta.is_sample() {
        format!("{} sample of {} puzzles", meta.rows, meta.matched)
    } else {
        format!("{} puzzles", meta.rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::puzzles::PuzzleRecord;

    fn puzzle_record(id: &str, rating: u32, themes: &[&str]) -> PuzzleRecord {
        PuzzleRecord {
            id: id.into(),
            fen: "4k3/8/8/8/8/8/4P3/4K3 b - - 0 1".into(),
            moves: vec!["e8d8".into(), "e2e4".into(), "d8c7".into(), "e4e5".into()],
            rating,
            rating_deviation: 60,
            popularity: 90,
            themes: themes.iter().map(|t| t.to_string()).collect(),
            opening_tags: Vec::new(),
            game_url: None,
        }
    }

    #[test]
    fn puzzles_board_matches_the_live_board_at_reference_windows() {
        use crate::theme::{RAIL_SLOT_W, board_side, live_layout};
        let windows = [
            (1366.0_f32, 768.0_f32),
            (1440.0, 900.0),
            (1818.0, 1075.0),
            (1859.0, 1128.0),
        ];
        for (w, h) in windows {
            let window = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
            let area = egui::Rect::from_min_max(pos2(RAIL_SLOT_W, 0.0), pos2(w, h));
            let geo = split::geometry(window, area);
            let (live_board, live_panel, collapsed) = live_layout(w, h);
            assert_eq!(geo.board_side, live_board, "puzzles board at {w}x{h}");
            assert_eq!(geo.board_side, board_side(w, h), "live board side at {w}x{h}");
            assert_eq!(geo.panel_w, live_panel, "puzzles panel at {w}x{h}");
            assert_eq!(geo.collapsed, collapsed, "collapse at {w}x{h}");
            assert_eq!(geo.board_rect.width(), geo.board_side);
            assert_eq!(geo.board_rect.height(), geo.board_side);
        }
    }

    #[test]
    fn pack_summary_marks_a_sample_clearly() {
        let mut meta = PackMeta {
            rows: 300_000,
            matched: 3_800_000,
            label: "SAMPLE lichess_db_puzzle.csv.zst".into(),
            ..Default::default()
        };
        assert!(pack_summary(&meta).contains("sample"));
        meta.label = "lichess_db_puzzle.csv".into();
        assert_eq!(pack_summary(&meta), "300000 puzzles");
    }

    #[test]
    fn start_from_pathway_sets_the_band_and_theme_filter() {
        let mut state = PuzzlesUi::default();
        state.start_from_pathway(Some("fork".into()), Some(2));
        assert_eq!(state.theme.as_deref(), Some("fork"));
        assert_eq!(state.band_filter, Some(2));
        let query = state.query();
        assert_eq!(query.theme.as_deref(), Some("fork"));
        assert_eq!(query.min_rating, 1600);
        assert_eq!(query.max_rating, 1999);
        state.start_from_pathway(None, None);
        assert_eq!(state.band_filter, None);
        let query = state.query();
        assert_eq!(query.min_rating, 400);
    }

    #[test]
    fn board_move_uci_includes_promotion_letter() {
        let e7 = Square::E7;
        let e8 = Square::E8;
        assert_eq!(squares_uci(e7, e8, None), "e7e8");
        assert_eq!(squares_uci(e7, e8, Some(Role::Knight)), "e7e8n");
        assert_eq!(squares_uci(e7, e8, Some(Role::Queen)), "e7e8q");
    }

    #[test]
    fn hint_arrow_resolves_on_the_current_position() {
        let play = PuzzlePlay::start(puzzle_record("p1", 1500, &["fork"])).expect("play");
        assert!(hint_squares(&play, Some("e2e4")).is_some());
        assert!(hint_squares(&play, Some("e2e5")).is_none());
        assert!(hint_squares(&play, None).is_none());
    }
}
