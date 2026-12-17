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

use egui::{Align, Layout, RichText, Ui, vec2};
use shakmaty::{Color as PieceColour, Role, Square};

use crate::app::App;
use crate::app::shell::page_header;
use crate::assets::fonts;
use crate::assets::pieces::PieceArt;
use crate::data::format_date;
use crate::data::mistakes::{MistakePuzzle, MistakeSource};
#[cfg(test)]
use crate::data::puzzles::PackMeta;
use crate::data::puzzles::{
    BandMastery, MasteryConfig, PuzzleProfile, PuzzleQuery, PuzzleSummary, ThemeStats,
};
use crate::jobs::Job;
use crate::learn::puzzles::{BAND_LABELS, PlayStatus, PuzzlePlay, band_bounds, band_label};
use crate::learn::tactics;
use crate::theme::Theme;
use crate::ui::board::{self, BoardAction, BoardOverlay, BoardState, Mode};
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

/// Data loaded from the database for one visit or after one write.
struct BankData {
    profile: PuzzleProfile,
    summary: PuzzleSummary,
    theme_stats: Vec<ThemeStats>,
    bank_count: i64,
    mistake_count: i64,
    pack_label: String,
    pack_sample: bool,
    band: Vec<BandMastery>,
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
    theme_stats: Vec<ThemeStats>,
    bank_count: i64,
    mistake_count: i64,
    pack_label: String,
    pack_sample: bool,
    band: Vec<BandMastery>,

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
            theme_stats: Vec::new(),
            bank_count: 0,
            mistake_count: 0,
            pack_label: String::new(),
            pack_sample: false,
            band: Vec::new(),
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
            want_next: true,
            mistake_active: false,
            mistake_queue: Vec::new(),
            mistake_index: 0,
            mistake_puzzle_id: None,
            mistake_source: None,
            mistake_note: None,
            request_mistakes: None,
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
            && (self.play.is_some() || self.feedback.is_some() || self.error.is_some())
    }

    /// Harness-only: number of puzzles in the local bank.
    pub(crate) fn perf_bank_count(&self) -> i64 {
        self.bank_count
    }

    fn sync_pieces(&mut self, app: &App) {
        if self.pieces_rev != Some(app.pieces_revision) {
            self.pieces.set_sources(app.pieces_custom.clone());
            self.pieces_rev = Some(app.pieces_revision);
        }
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
                    self.theme_stats = data.theme_stats;
                    self.bank_count = data.bank_count;
                    self.mistake_count = data.mistake_count;
                    self.pack_label = data.pack_label;
                    self.pack_sample = data.pack_sample;
                    self.band = data.band;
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
            Ok(BankData {
                profile: profile_row,
                summary,
                theme_stats,
                bank_count,
                mistake_count,
                pack_label,
                pack_sample,
                band,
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

    fn begin_mistake(&mut self, app: &mut App, theme: Option<String>) {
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
        let duration =
            Some((crate::data::now() - self.started_at).clamp(0, i64::from(u32::MAX)) as u32);
        if self.mistake_active {
            if let Some(id) = self.mistake_puzzle_id {
                app.spawn_db_bg(move |db| {
                    let _ = db.review_mistake_puzzle(profile, id, solved, crate::data::now());
                });
            }
        } else {
            let puzzle_id = play.record.id.clone();
            app.spawn_db_bg(move |db| {
                let mastery = db.mastery_config(profile);
                let _ = db.record_puzzle_result(
                    profile,
                    &puzzle_id,
                    solved,
                    attempted.as_deref(),
                    duration,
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
    hint: bool,
    solution: bool,
    retry: bool,
    next: bool,
    open_review: Option<(i64, usize)>,
    exit_mistake: bool,
    filters_changed: bool,
    apply_opening: bool,
}

/// Draw the Puzzles screen.
pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    app.ensure_puzzle_pack();
    let theme = app.theme().clone().with_board_skin(app.board_skin);
    let animate = !app.perf.reduced_motion;
    let importing = app.puzzle_import_job.is_some();

    let mut state = std::mem::take(&mut app.puzzles_ui);
    state.sync_pieces(app);
    state.pump();

    // A prepared mistake request from Insights (F31 handoff to F54).
    if let Some(request) = app.mistake_request.take() {
        if request.is_empty() {
            state.mistake_active = false;
            state.feedback =
                Some("No reviewed problem moves to practise yet. Review a game first.".into());
        } else {
            state.begin_mistake(app, None);
        }
    }
    if let Some(theme_filter) = state.request_mistakes.take() {
        state.begin_mistake(app, theme_filter);
    }

    state.ensure_data(app);
    state.pump();

    // Auto-start the first puzzle once the bank has rows and the screen is
    // idle. Selection is a worker job, so this never blocks the frame.
    if state.want_next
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

    page_header(
        ui,
        &theme,
        "Puzzles",
        "Standard mode. Unlimited offline puzzles, rated to your level.",
        |ui| {
            let label = if !state.pack_label.is_empty() {
                state.pack_label.clone()
            } else if state.bank_count > 0 {
                "Offline bank".to_string()
            } else {
                "Bank empty".to_string()
            };
            widgets::chip(ui, &theme, &label, theme.text_dim.c());
            if state.mistake_active {
                widgets::chip(ui, &theme, "Mistake session", theme.warn.c());
            }
        },
    );

    if let Some(error) = state.error.clone() {
        widgets::card(ui, &theme, 14.0, |ui| {
            ui.label(
                RichText::new(error)
                    .font(fonts::prose(12.5))
                    .color(theme.bad.c()),
            );
        });
        ui.add_space(widgets::GAP);
    }

    if importing && state.bank_count == 0 {
        widgets::card(ui, &theme, 18.0, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Importing the offline puzzle bank. This happens once.")
                        .font(fonts::prose(12.5))
                        .color(theme.text.c()),
                );
            });
        });
        ui.add_space(widgets::GAP);
    } else if state.loaded && state.bank_count == 0 && !importing {
        widgets::card(ui, &theme, 18.0, |ui| {
            widgets::section_label(ui, &theme, "No puzzles yet");
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "The puzzle bank is empty. Build the packed puzzle file with tools/build_puzzle_pack.rs and place it in assets/puzzles/lichess_db_puzzle.sqlite.",
                )
                .font(fonts::prose(12.0))
                .color(theme.text_dim.c()),
            );
        });
        ui.add_space(widgets::GAP);
    }

    if state.mistake_active || state.mistake_note.is_some() {
        draw_mistake_banner(&mut state, &mut pending, &theme, ui);
        ui.add_space(widgets::GAP);
    }

    let total_w = ui.available_width();
    if total_w >= 860.0 {
        let board_w = (total_w * 0.56).clamp(340.0, 600.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(board_w, 0.0), Layout::top_down(Align::Min), |ui| {
                draw_board_card(&mut state, &theme, ui, &mut pending, animate);
            });
            ui.add_space(widgets::GAP);
            ui.vertical(|ui| {
                draw_side_cards(&mut state, &theme, ui, &mut pending);
            });
        });
    } else {
        draw_board_card(&mut state, &theme, ui, &mut pending, animate);
        ui.add_space(widgets::GAP);
        draw_side_cards(&mut state, &theme, ui, &mut pending);
    }

    ui.add_space(widgets::GAP);
    draw_theme_accuracy(&state, &theme, ui);

    // Apply the actions collected while drawing.
    if let Some(action) = pending.board_action.take() {
        state.apply_board_action(app, action);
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
        } else {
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
    if state.want_next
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
    state.pump();

    let open_review = pending.open_review.take();
    app.puzzles_ui = state;
    if let Some((game_id, ply)) = open_review {
        crate::ui::screens::insights::open_source(app, ui.ctx(), game_id, ply);
    }
}

fn draw_mistake_banner(state: &mut PuzzlesUi, pending: &mut Pending, theme: &Theme, ui: &mut Ui) {
    widgets::card(ui, theme, 16.0, |ui| {
        ui.horizontal_wrapped(|ui| {
            widgets::section_label(ui, theme, "Practice my mistakes");
            if state.mistake_active && !state.mistake_queue.is_empty() {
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
        });
        ui.add_space(6.0);
        if let Some(note) = state.mistake_note.clone() {
            ui.label(
                RichText::new(note)
                    .font(fonts::prose(12.0))
                    .color(theme.text_dim.c()),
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
            ui.label(
                RichText::new(format!(
                    "{} vs {} · move {} · {}",
                    source.white, source.black, move_no, date
                ))
                .font(fonts::prose(12.0))
                .color(theme.text.c()),
            );
            ui.add_space(8.0);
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
            ui.label(
                RichText::new("This puzzle comes from one of your reviewed games.")
                    .font(fonts::prose(12.0))
                    .color(theme.text_dim.c()),
            );
            ui.add_space(6.0);
            if widgets::button(ui, theme, "Exit session", ButtonKind::Ghost).clicked() {
                pending.exit_mistake = true;
            }
        }
    });
}

fn draw_board_card(
    state: &mut PuzzlesUi,
    theme: &Theme,
    ui: &mut Ui,
    pending: &mut Pending,
    animate: bool,
) {
    widgets::card(ui, theme, 14.0, |ui| {
        let Some(play) = state.play.as_ref() else {
            widgets::section_label(ui, theme, "Puzzle board");
            ui.add_space(8.0);
            let message = state.feedback.clone().unwrap_or_else(|| {
                if state.loading || state.next_job.is_some() || state.mistake_job.is_some() {
                    "Loading a puzzle.".to_string()
                } else if state.bank_count == 0 {
                    "The puzzle board fills once the bank is ready.".to_string()
                } else {
                    "Pick a theme or band and press Next puzzle.".to_string()
                }
            });
            ui.label(
                RichText::new(message)
                    .font(fonts::prose(12.5))
                    .color(theme.text_dim.c()),
            );
            return;
        };

        ui.horizontal_wrapped(|ui| {
            widgets::chip(
                ui,
                theme,
                &format!("Rating {}", play.record.rating),
                theme.text_dim.c(),
            );
            for t in play.record.themes.iter().take(3) {
                widgets::chip(ui, theme, t, theme.accent.c());
            }
            if let Some(opening) = play.record.opening_tags.first()
                && !opening.trim().is_empty()
            {
                ui.label(
                    RichText::new(opening)
                        .font(fonts::prose(11.0))
                        .color(theme.text_dim.c()),
                );
            }
        });
        ui.add_space(8.0);

        let side = (ui.available_width() - 8.0).min(520.0);
        let overlay = overlay_for(play, state.hint.as_deref(), animate);
        let mode = if play.status == PlayStatus::Playing {
            Mode::Play {
                player: play.game.turn(),
            }
        } else {
            Mode::Locked
        };
        ui.horizontal(|ui| {
            let pad = ((ui.available_width() - side) * 0.5).max(0.0);
            ui.add_space(pad);
            let (_, action) = board::show(
                ui,
                theme,
                &mut state.pieces,
                &play.game,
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

        if let Some((from, to)) = state.board.pending_promotion {
            let colour = play.game.turn();
            ui.add_space(4.0);
            let mut chosen = None;
            ui.horizontal(|ui| {
                widgets::section_label(ui, theme, "Promote to");
                chosen = board::promotion_picker(ui, theme, &mut state.pieces, colour, 42.0);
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

        ui.add_space(8.0);
        let status = play.status;
        let next_label = if state.mistake_active {
            "Next mistake"
        } else {
            "Next puzzle"
        };
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, theme, "Hint", ButtonKind::Secondary).clicked() {
                pending.hint = true;
            }
            if widgets::button(ui, theme, "Solution", ButtonKind::Ghost).clicked() {
                pending.solution = true;
            }
            if widgets::button(ui, theme, "Retry", ButtonKind::Ghost).clicked() {
                pending.retry = true;
            }
            if widgets::button(ui, theme, next_label, ButtonKind::Primary).clicked() {
                pending.next = true;
            }
            if widgets::button(ui, theme, "Flip", ButtonKind::Ghost).clicked() {
                state.flip = !state.flip;
            }
        });
        ui.add_space(6.0);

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
            ui.label(RichText::new(text).font(fonts::prose(12.5)).color(colour));
        }
        if !state.solution.is_empty() {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("Solution: {}", state.solution.join(" ")))
                    .font(fonts::mono(11.5))
                    .color(theme.text_dim.c()),
            );
        }
    });
}

fn draw_side_cards(state: &mut PuzzlesUi, theme: &Theme, ui: &mut Ui, pending: &mut Pending) {
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Your training");
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("{}", state.profile.rating))
                    .font(fonts::heading(24.0))
                    .color(theme.text.c()),
            );
            ui.label(
                RichText::new("puzzle rating")
                    .font(fonts::prose(11.5))
                    .color(theme.text_dim.c()),
            );
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            widgets::chip(
                ui,
                theme,
                &format!("Streak {}", state.profile.streak),
                theme.accent.c(),
            );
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
    });

    ui.add_space(widgets::GAP);
    widgets::card(ui, theme, 18.0, |ui| {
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
        let mut band_idx = state.band_filter.map(|b| b + 1).unwrap_or(0);
        let options = [
            "Any rating",
            BAND_LABELS[0],
            BAND_LABELS[1],
            BAND_LABELS[2],
            BAND_LABELS[3],
        ];
        let band_changed = widgets::segmented(
            ui,
            theme,
            egui::Id::unique("puzzle-band-filter"),
            &options,
            &mut band_idx,
        );
        if band_changed {
            state.band_filter = (band_idx > 0).then(|| band_idx - 1);
        }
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
    });
}

fn draw_theme_accuracy(state: &PuzzlesUi, theme: &Theme, ui: &mut Ui) {
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Theme accuracy");
        ui.add_space(8.0);
        if state.theme_stats.is_empty() {
            ui.label(
                RichText::new(
                    "Solve puzzles to build accuracy per tactical theme. The same figures feed Insights.",
                )
                .font(fonts::prose(12.0))
                .color(theme.text_dim.c()),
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
    });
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
