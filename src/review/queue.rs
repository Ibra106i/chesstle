//! The background review queue.
//!
//! A queue is a list of stored games to grade with the local engine, one after
//! another, while the player does something else. Everything about it is
//! durable: the list lives in `review_queue`, a game that was mid-review when
//! the app closed comes back as `pending`, and a game already reviewed with the
//! same engine and settings is marked done instead of graded a second time.
//!
//! The runner does no I/O with the engine. Each [`QueueRunner::tick`] returns a
//! [`QueueAction`] saying what the screen should do next: issue this search, or
//! stop the engine because the player paused. That keeps every decision here
//! testable without a Stockfish process.
//!
//! Low-CPU mode (F25) is a budget, not a second code path: one position at a
//! time, a depth cap instead of a time budget, and pausing drops the
//! outstanding search so the engine goes idle immediately.

use crate::data::Db;
use crate::data::library::{QueueItem, QueueState};
use crate::engine::{AnalyzeRequest, EngineEvent, EngineInfo, EngineRole};
use crate::review::pipeline::{ReviewConfig, ReviewOutcome, ReviewRun, RunState, SearchBudget};

/// Where the runner is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    /// Nothing is running; the queue may still hold games.
    #[default]
    Idle,
    Running,
    Paused,
    /// Every queued game has been dealt with.
    Finished,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Phase::Idle => "Idle",
            Phase::Running => "Running",
            Phase::Paused => "Paused",
            Phase::Finished => "Finished",
        }
    }

    /// Whether the runner is holding the coach engine.
    pub fn is_active(self) -> bool {
        matches!(self, Phase::Running | Phase::Paused)
    }
}

/// What the screen should do about the engine after a tick.
#[derive(Clone, Debug, PartialEq)]
pub enum QueueAction {
    /// Nothing to do this frame.
    None,
    /// Send this search to the coach engine, then call [`QueueRunner::began`]
    /// with the id the engine manager allocated.
    Analyze(AnalyzeRequest),
}

/// The last game the queue finished, for the completion readout.
#[derive(Clone, Debug, PartialEq)]
pub struct CompletedGame {
    pub title: String,
    pub accuracy_white: Option<f64>,
    pub accuracy_black: Option<f64>,
    pub depth: Option<u32>,
    pub engine: String,
    /// True when an existing review at these settings was used instead of a
    /// fresh search.
    pub cached: bool,
}

/// Low-CPU default depth when the profile has no cap of its own.
pub const LOW_CPU_DEPTH: u32 = 10;

/// The search budget a queue should use.
///
/// In low-CPU mode the pass is capped by depth rather than time: a depth cap is
/// what makes the work bounded on a slow machine, and it makes the pass identity
/// honest about being a different pass.
pub fn queue_budget(config: &ReviewConfig, low_cpu: bool, depth_cap: u32) -> SearchBudget {
    if low_cpu {
        let depth = if depth_cap > 0 {
            depth_cap
        } else {
            LOW_CPU_DEPTH
        };
        SearchBudget::Depth(depth.clamp(4, 30))
    } else {
        config.budget
    }
}

/// One review at a time, with the queue's state kept in the database.
#[derive(Default)]
pub struct QueueRunner {
    pub phase: Phase,
    pub run: Option<ReviewRun>,
    /// The `review_queue` row being reviewed.
    pub current_item: Option<i64>,
    /// The game that row points at, so a failure can be reported by game.
    pub current_game: Option<i64>,
    /// The settings this batch started with, used for every game in it.
    pub config: Option<ReviewConfig>,
    pub low_cpu: bool,
    pub depth_cap: u32,
    /// A queue row this batch is limited to, for "review just this one". It is
    /// consumed by the next selection, so the limit applies exactly once.
    pub focus: Option<i64>,
    /// True when the batch is that one game: it ends when the row does.
    pub single: bool,
    /// Games skipped because their review already existed at these settings.
    pub cached_skips: usize,
    pub last: Option<CompletedGame>,
    /// The most recent thing that went wrong, kept for the failure report.
    pub error: Option<String>,
}

impl QueueRunner {
    pub fn new(low_cpu: bool, depth_cap: u32) -> Self {
        Self {
            low_cpu,
            depth_cap,
            ..Self::default()
        }
    }

    /// Begin a batch. The queue rows themselves decide what to review.
    #[cfg(test)]
    pub fn start(&mut self, db: &Db, profile: i64) -> Result<(), String> {
        let counts = db.queue_counts(profile).map_err(|e| e.to_string())?;
        if counts.pending + counts.running == 0 {
            return Err(if counts.total() == 0 {
                "The queue is empty. Add games from the library first.".into()
            } else {
                "Every queued game has already been reviewed or marked done.".into()
            });
        }
        self.phase = Phase::Running;
        self.error = None;
        self.cached_skips = 0;
        self.last = None;
        self.focus = None;
        self.single = false;
        self.config = Some(self.queued_config(db, profile));
        Ok(())
    }

    /// Review one queued game and stop there (F24).
    ///
    /// The row is put back to `pending` first, so a game that previously failed
    /// or was marked done at other settings is genuinely retried rather than
    /// skipped by its old state.
    #[cfg(test)]
    pub fn start_one(&mut self, db: &Db, profile: i64, item_id: i64) -> Result<(), String> {
        let item = db
            .queue_item(profile, item_id)
            .map_err(|e| e.to_string())?
            .ok_or("That game is no longer in the queue.")?;
        db.set_queue_state(profile, item.id, QueueState::Pending, None)
            .map_err(|e| format!("could not reset the queue row: {e}"))?;
        self.phase = Phase::Running;
        self.error = None;
        self.cached_skips = 0;
        self.last = None;
        self.focus = Some(item.id);
        self.single = true;
        self.config = Some(self.queued_config(db, profile));
        Ok(())
    }

    /// The profile's review settings with the queue's budget applied.
    fn queued_config(&self, db: &Db, profile: i64) -> ReviewConfig {
        let mut config = ReviewConfig::load(db, profile);
        config.budget = queue_budget(&config, self.low_cpu, self.depth_cap);
        config
    }

    /// Pause, dropping the outstanding search so the engine goes idle.
    ///
    /// Returns whether a search was actually outstanding: the screen only needs
    /// to send a stop when there was one.
    pub fn pause(&mut self) -> bool {
        if self.phase != Phase::Running {
            return false;
        }
        self.phase = Phase::Paused;
        match self.run.as_mut() {
            Some(run) if run.is_waiting() => {
                run.pause();
                true
            }
            _ => false,
        }
    }

    /// Resume after a pause. The current game continues from the same position.
    pub fn resume(&mut self) {
        if self.phase == Phase::Paused {
            self.phase = Phase::Running;
        }
    }

    /// Stop the batch.
    ///
    /// A game that was being reviewed goes back to `pending`, not `failed`: it
    /// was stopped, not reviewed badly, so the queue offers it again next time.
    #[cfg(test)]
    pub fn cancel(&mut self, db: &Db, profile: i64) -> bool {
        let stop = self.run.as_ref().is_some_and(ReviewRun::is_waiting);
        if let Some(item) = self.current_item {
            let _ = db.set_queue_state(
                profile,
                item,
                QueueState::Pending,
                Some("Stopped before this game was finished."),
            );
        }
        self.run = None;
        self.current_item = None;
        self.current_game = None;
        self.focus = None;
        self.single = false;
        self.phase = Phase::Idle;
        stop
    }

    /// The game in flight, for the interface's title line.
    pub fn current_title(&self) -> Option<String> {
        self.run.as_ref().map(|run| run.title.clone())
    }

    /// Progress through the current game, 0.0–1.0.
    pub fn current_progress(&self) -> Option<f32> {
        self.run.as_ref().map(ReviewRun::progress)
    }

    /// Feed the engine's events into the current pass without touching the
    /// database. The app calls this on the interface thread; the database
    /// decisions that follow run on the queue's worker.
    pub fn feed_events(&mut self, events: &[EngineEvent]) {
        if self.phase != Phase::Running {
            return;
        }
        let coach_events: Vec<&EngineEvent> = events
            .iter()
            .filter(|event| event.role() == EngineRole::Coach)
            .collect();
        let Some(run) = self.run.as_mut() else {
            return;
        };
        let mut failed: Option<String> = None;
        for event in coach_events {
            match event {
                EngineEvent::Info { id, info, .. } => {
                    run.feed(*id, info);
                }
                EngineEvent::BestMove { id, .. } => {
                    if run.request_id() == Some(*id) {
                        run.finished(*id);
                    }
                }
                EngineEvent::Cancelled { id, .. } if run.request_id() == Some(*id) => {
                    // A stop the runner did not ask for: hold the position
                    // rather than failing the game.
                    run.pause();
                }
                EngineEvent::Crashed { message, .. } | EngineEvent::Failed { message, .. }
                    if run.is_waiting() =>
                {
                    failed = Some(message.clone());
                }
                _ => {}
            }
        }
        if let Some(message) = failed {
            run.fail(message);
        }
        run.settle_decided();
    }

    /// Advance the queue by one step.
    ///
    /// Called once per frame. The runner feeds the engine's events into the
    /// current pass, persists a finished pass, picks the next game when the last
    /// one is done, and asks for the next search.
    pub fn tick(
        &mut self,
        db: &mut Db,
        profile: i64,
        engine: Option<&EngineInfo>,
        events: &[EngineEvent],
    ) -> QueueAction {
        if self.phase != Phase::Running {
            return QueueAction::None;
        }
        let coach_events: Vec<&EngineEvent> = events
            .iter()
            .filter(|event| event.role() == EngineRole::Coach)
            .collect();

        // 1. Feed what the engine already said about the current game.
        let mut persist = false;
        if let Some(run) = self.run.as_mut() {
            let mut failed: Option<String> = None;
            for event in coach_events {
                match event {
                    EngineEvent::Info { id, info, .. } => {
                        run.feed(*id, info);
                    }
                    EngineEvent::BestMove { id, .. } => {
                        if run.request_id() == Some(*id) {
                            run.finished(*id);
                        }
                    }
                    EngineEvent::Cancelled { id, .. } if run.request_id() == Some(*id) => {
                        // A stop the runner did not ask for: hold the position
                        // rather than failing the game.
                        run.pause();
                    }
                    EngineEvent::Crashed { message, .. } | EngineEvent::Failed { message, .. }
                        if run.is_waiting() =>
                    {
                        failed = Some(message.clone());
                    }
                    _ => {}
                }
            }
            if let Some(message) = failed {
                run.fail(message);
            }
            run.settle_decided();
            if run.state == RunState::Done && run.outcome.is_some() {
                persist = true;
            }
        }

        // 2. Store a finished pass and move its row to done.
        if persist {
            self.finish_current(db, profile);
        }

        // 3. A failed pass is reported against its row and the batch moves on.
        if self
            .run
            .as_ref()
            .is_some_and(|run| matches!(run.state, RunState::Failed | RunState::Cancelled))
        {
            let reason = self
                .run
                .as_ref()
                .and_then(|run| run.error.clone())
                .unwrap_or_else(|| "the pass did not finish".into());
            if let Some(item) = self.current_item {
                let _ = db.set_queue_state(profile, item, QueueState::Failed, Some(&reason));
            }
            self.error = Some(reason);
            self.run = None;
            self.current_item = None;
            self.current_game = None;
        }

        // 4. Pick the next game, skipping ones already reviewed at these
        //    settings and reporting ones that cannot be replayed.
        while self.run.is_none() {
            // A one-game batch is over as soon as its row is dealt with.
            if self.single && self.focus.is_none() {
                self.single = false;
                self.phase = Phase::Finished;
                return QueueAction::None;
            }
            let item = if let Some(id) = self.focus {
                match db.queue_item(profile, id) {
                    Ok(item) => item,
                    Err(e) => {
                        self.error = Some(format!("could not read the queue: {e}"));
                        self.phase = Phase::Idle;
                        return QueueAction::None;
                    }
                }
            } else {
                match db.next_queue_item(profile) {
                    Ok(item) => item,
                    Err(e) => {
                        self.error = Some(format!("could not read the queue: {e}"));
                        self.phase = Phase::Idle;
                        return QueueAction::None;
                    }
                }
            };
            let Some(item) = item else {
                self.focus = None;
                self.single = false;
                self.phase = Phase::Finished;
                return QueueAction::None;
            };
            match self.begin_game(db, profile, engine, &item) {
                Begin::Started => {
                    self.focus = None;
                    break;
                }
                Begin::Skipped => {
                    self.focus = None;
                    continue;
                }
                // No engine yet: keep the focus so the same row is tried again
                // once the engine reports ready.
                Begin::NoEngine => return QueueAction::None,
            }
        }

        // 5. Ask for the next search, unless one is outstanding.
        let Some(run) = self.run.as_mut() else {
            return QueueAction::None;
        };
        if run.is_waiting() {
            return QueueAction::None;
        }
        run.settle_decided();
        if run.state == RunState::Done && run.outcome.is_some() {
            self.finish_current(db, profile);
            return QueueAction::None;
        }
        match run.next_request() {
            Some(request) => QueueAction::Analyze(request),
            None => QueueAction::None,
        }
    }

    /// Record the engine's id for the search the runner just asked for.
    pub fn began(&mut self, id: u64) {
        if let Some(run) = self.run.as_mut() {
            run.began(id);
        }
    }

    /// Store the finished run and mark its queue row done.
    fn finish_current(&mut self, db: &mut Db, profile: i64) {
        let Some(outcome) = self.run.as_ref().and_then(|run| run.outcome.clone()) else {
            return;
        };
        let done = persist_finished(db, profile, self.current_item, &outcome);
        if let Some(last) = done.last {
            self.last = Some(last);
        }
        if let Some(error) = done.error {
            self.error = Some(error);
        }
        self.run = None;
        self.current_item = None;
        self.current_game = None;
    }

    /// Start the next queued game, or explain why it was skipped.
    fn begin_game(
        &mut self,
        db: &Db,
        profile: i64,
        engine: Option<&EngineInfo>,
        item: &QueueItem,
    ) -> Begin {
        let Some(engine) = engine else {
            return Begin::NoEngine;
        };
        let config = self
            .config
            .clone()
            .unwrap_or_else(|| self.queued_config(db, profile));
        match begin_game_work(db, profile, engine, &config, item) {
            BeginWork::Started(run) => {
                self.run = Some(*run);
                self.current_item = Some(item.id);
                self.current_game = Some(item.game_id);
                Begin::Started
            }
            BeginWork::Skipped { cached, error } => {
                if cached {
                    self.cached_skips += 1;
                }
                if let Some(error) = error {
                    self.error = Some(error);
                }
                Begin::Skipped
            }
            BeginWork::NoEngine { error } => {
                if let Some(error) = error {
                    self.error = Some(error);
                }
                Begin::NoEngine
            }
        }
    }
}

enum Begin {
    Started,
    /// This row is finished (cached, unreplayable); try the next one.
    Skipped,
    /// No engine yet, or the cache could not be read. Keep the row pending.
    NoEngine,
}

/// What one attempt to start a queued row produced, with every database read
/// and PGN replay already done. Shared by the synchronous test path and the
/// worker path used by the running app.
enum BeginWork {
    Started(Box<ReviewRun>),
    Skipped { cached: bool, error: Option<String> },
    NoEngine { error: Option<String> },
}

fn begin_game_work(
    db: &Db,
    profile: i64,
    engine: &EngineInfo,
    config: &ReviewConfig,
    item: &QueueItem,
) -> BeginWork {
    // A game already graded with this engine and budget is not graded
    // again: the stored pass is the answer and the row is marked done.
    let identity = config.identity(engine);
    match db.reviewed_at(profile, item.game_id, &identity) {
        Ok(true) => {
            let _ = db.set_queue_state(
                profile,
                item.id,
                QueueState::Done,
                Some("Already reviewed with these settings."),
            );
            return BeginWork::Skipped {
                cached: true,
                error: None,
            };
        }
        Ok(false) => {}
        Err(e) => {
            return BeginWork::NoEngine {
                error: Some(format!("could not check the review cache: {e}")),
            };
        }
    }

    let pgn = match db.game_pgn(profile, item.game_id) {
        Ok(Some(pgn)) => pgn,
        Ok(None) => {
            let note = "the game's PGN is missing from storage";
            let _ = db.set_queue_state(profile, item.id, QueueState::Failed, Some(note));
            return BeginWork::Skipped {
                cached: false,
                error: Some(format!("{}: {note}", item.title())),
            };
        }
        Err(e) => {
            let note = format!("could not read the game: {e}");
            let _ = db.set_queue_state(profile, item.id, QueueState::Failed, Some(&note));
            return BeginWork::Skipped {
                cached: false,
                error: Some(format!("{}: {note}", item.title())),
            };
        }
    };

    let mut run = match ReviewRun::from_pgn(item.game_id, &pgn, config.clone()) {
        Ok(run) => run,
        Err(e) => {
            // A game the rules engine cannot replay is reported against its
            // row rather than retried forever.
            let note = format!("the game could not be replayed: {e}");
            let _ = db.set_queue_state(profile, item.id, QueueState::Failed, Some(&note));
            return BeginWork::Skipped {
                cached: false,
                error: Some(format!("{}: {note}", item.title())),
            };
        }
    };
    run.attach_engine(engine.clone());
    let _ = db.set_queue_state(profile, item.id, QueueState::Running, None);
    BeginWork::Started(Box::new(run))
}

/// Everything a worker needs to pick and load the next queued game.
pub struct NextRequest {
    pub profile: i64,
    pub engine: EngineInfo,
    /// The batch configuration, or `None` to load it from the profile.
    pub config: Option<ReviewConfig>,
    pub low_cpu: bool,
    pub depth_cap: u32,
    pub focus: Option<i64>,
    pub single: bool,
}

/// What a worker found when looking for the next game.
pub enum LoadNext {
    Started {
        run: Box<ReviewRun>,
        item: i64,
        game: i64,
        skipped: usize,
        error: Option<String>,
    },
    /// The batch has no more rows to start.
    Finished {
        skipped: usize,
        error: Option<String>,
    },
    /// The queue could not be read; the batch is left idle.
    Idle {
        skipped: usize,
        error: Option<String>,
    },
    /// No engine yet or the review cache could not be read: keep the focus
    /// so the same row is tried again.
    NoEngine {
        skipped: usize,
        error: Option<String>,
    },
}

/// Pick the next queued game, skipping cached or unreplayable rows, and build
/// its review run. Runs on a worker connection in the app and directly in the
/// in-memory test path.
pub fn load_next_game(db: &Db, request: &NextRequest) -> LoadNext {
    let mut skipped = 0usize;
    let mut error: Option<String> = None;
    let mut focus = request.focus;
    let single = request.single;
    if single && focus.is_none() {
        return LoadNext::Finished { skipped, error };
    }
    let config = request.config.clone().unwrap_or_else(|| {
        let mut config = ReviewConfig::load(db, request.profile);
        config.budget = queue_budget(&config, request.low_cpu, request.depth_cap);
        config
    });
    loop {
        let item = if let Some(id) = focus {
            match db.queue_item(request.profile, id) {
                Ok(item) => item,
                Err(e) => {
                    return LoadNext::Idle {
                        skipped,
                        error: Some(format!("could not read the queue: {e}")),
                    };
                }
            }
        } else {
            match db.next_queue_item(request.profile) {
                Ok(item) => item,
                Err(e) => {
                    return LoadNext::Idle {
                        skipped,
                        error: Some(format!("could not read the queue: {e}")),
                    };
                }
            }
        };
        let Some(item) = item else {
            return LoadNext::Finished { skipped, error };
        };
        match begin_game_work(db, request.profile, &request.engine, &config, &item) {
            BeginWork::Started(run) => {
                return LoadNext::Started {
                    run,
                    item: item.id,
                    game: item.game_id,
                    skipped,
                    error,
                };
            }
            BeginWork::Skipped {
                cached,
                error: row_error,
            } => {
                if cached {
                    skipped += 1;
                }
                if row_error.is_some() {
                    error = row_error;
                }
                // The focus row was consumed; continue with the rest of the
                // queue (or finish, when this was a one-game batch).
                if single {
                    return LoadNext::Finished { skipped, error };
                }
                focus = None;
            }
            BeginWork::NoEngine { error: row_error } => {
                if row_error.is_some() {
                    error = row_error;
                }
                return LoadNext::NoEngine { skipped, error };
            }
        }
    }
}

/// Result of storing a finished review pass on a worker.
pub struct FinishedPass {
    pub last: Option<CompletedGame>,
    pub error: Option<String>,
}

/// Persist a finished pass and mark its queue row done, exactly as the
/// synchronous [`QueueRunner::finish_current`] does.
pub fn persist_finished(
    db: &mut Db,
    profile: i64,
    item: Option<i64>,
    outcome: &ReviewOutcome,
) -> FinishedPass {
    match outcome.persist(db, profile) {
        Ok(_) => {
            if let Some(item) = item {
                let _ = db.set_queue_state(profile, item, QueueState::Done, None);
            }
            FinishedPass {
                last: Some(completed(outcome)),
                error: None,
            }
        }
        Err(e) => {
            let note = format!("could not save the review: {e}");
            if let Some(item) = item {
                let _ = db.set_queue_state(profile, item, QueueState::Failed, Some(&note));
            }
            FinishedPass {
                last: None,
                error: Some(note),
            }
        }
    }
}

/// Mark the failed row (if any) against its queue entry.
pub fn mark_row_failed(db: &Db, profile: i64, item: Option<i64>, reason: &str) {
    if let Some(item) = item {
        let _ = db.set_queue_state(profile, item, QueueState::Failed, Some(reason));
    }
}

fn completed(outcome: &ReviewOutcome) -> CompletedGame {
    CompletedGame {
        title: outcome.title.clone(),
        accuracy_white: outcome.accuracy.white,
        accuracy_black: outcome.accuracy.black,
        depth: outcome.depth,
        engine: format!("{} {}", outcome.engine_name, outcome.engine_version)
            .trim()
            .to_string(),
        cached: false,
    }
}

/// Search info a test can hand to a run without an engine process.
#[cfg(test)]
pub fn fake_info(score_cp: i32, uci: &str, depth: u32) -> crate::engine::SearchInfo {
    crate::engine::SearchInfo {
        depth,
        seldepth: depth,
        multipv: 1,
        score: Some(crate::engine::Score::Cp(score_cp)),
        pv: vec![uci.to_string()],
        nodes: 1000,
        nps: 100_000,
        time_ms: 10,
        hashfull: 0,
        tbhits: 0,
        is_bound: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::library::InsertOutcome;
    use crate::import::{ImportedGame, Platform, TimeClass};
    use shakmaty::Color;
    use std::path::PathBuf;

    fn info() -> EngineInfo {
        EngineInfo {
            name: "Stockfish".into(),
            author: "The Stockfish developers".into(),
            options: Vec::new(),
            path: PathBuf::from("/nonexistent/stockfish"),
            bundled: false,
        }
    }

    fn game(url: &str) -> ImportedGame {
        ImportedGame {
            external_id: url.rsplit('/').next().unwrap_or("1").into(),
            url: url.into(),
            white: "Me".into(),
            black: "Them".into(),
            white_elo: Some(1500),
            black_elo: Some(1500),
            result: "1-0".into(),
            time_control: Some("600".into()),
            eco: None,
            opening: None,
            played_at: Some(1_700_000_000),
            rated: true,
            time_class: Some(TimeClass::Rapid),
            variant: None,
            pgn: "[Event \"Test\"]\n[White \"Me\"]\n[Black \"Them\"]\n[Result \"1-0\"]\n\
                  [TimeControl \"600\"]\n\n1. e4 e5 1-0"
                .into(),
            player: Some(Color::White),
        }
    }

    fn setup(n: usize) -> (Db, i64, Vec<i64>) {
        let db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("Me", "").unwrap();
        let account = db.link_account(profile, Platform::Lichess, "Me").unwrap();
        let mut ids = Vec::new();
        for i in 0..n {
            let url = format!("https://lichess.org/queue{i:04}");
            if let InsertOutcome::Added(id) = db
                .insert_imported_game(profile, account, Platform::Lichess, &game(&url))
                .unwrap()
            {
                ids.push(id);
            }
        }
        db.enqueue_games(profile, &ids).unwrap();
        (db, profile, ids)
    }

    /// The events one MultiPV-3 search produces: three lines (including the
    /// played moves of the fixture game), then the best move.
    fn answer(id: u64, uci: &str, depth: u32) -> Vec<EngineEvent> {
        let mut events = Vec::new();
        for (slot, line) in [(1, uci), (2, "e7e5"), (3, "e2e4")] {
            let mut info = fake_info(20, line, depth);
            info.multipv = slot;
            events.push(EngineEvent::Info {
                role: EngineRole::Coach,
                id,
                info,
            });
        }
        events.push(EngineEvent::BestMove {
            role: EngineRole::Coach,
            id,
            mv: uci.into(),
            ponder: None,
        });
        events
    }

    #[test]
    fn a_low_cpu_budget_is_a_depth_cap() {
        let config = ReviewConfig::default();
        assert_eq!(
            queue_budget(&config, true, 0),
            SearchBudget::Depth(LOW_CPU_DEPTH)
        );
        assert_eq!(queue_budget(&config, true, 8), SearchBudget::Depth(8));
        // Absurd caps are clamped rather than handed to the engine.
        assert_eq!(queue_budget(&config, true, 999), SearchBudget::Depth(30));
        // Normal mode keeps the profile's own budget.
        assert_eq!(queue_budget(&config, false, 8), config.budget);
    }

    #[test]
    fn starting_an_empty_queue_says_so() {
        let (db, profile, _) = setup(0);
        let mut runner = QueueRunner::new(false, 0);
        let err = runner.start(&db, profile).unwrap_err();
        assert!(err.contains("empty"), "{err}");
        assert_eq!(runner.phase, Phase::Idle);
    }

    #[test]
    fn the_runner_walks_a_game_to_a_stored_review() {
        let (mut db, profile, ids) = setup(1);
        let engine = info();
        let mut runner = QueueRunner::new(false, 0);
        runner.start(&db, profile).unwrap();
        assert_eq!(runner.phase, Phase::Running);

        // The first tick picks the game and asks for the opening position.
        let action = runner.tick(&mut db, profile, Some(&engine), &[]);
        let QueueAction::Analyze(request) = action else {
            panic!("expected the first search, got {action:?}");
        };
        let first_fen = runner.run.as_ref().unwrap().fens[0].clone();
        assert_eq!(
            request.fen, first_fen,
            "the game starts from its own position"
        );
        assert_eq!(runner.current_game, Some(ids[0]));

        // Two plies means three positions: before e4, after e4, after e5.
        for id in 1..=3u64 {
            let mv = runner
                .run
                .as_ref()
                .and_then(|run| run.moves.first().map(|m| m.uci.clone()))
                .unwrap_or_else(|| "e2e4".into());
            runner.began(id);
            let events = answer(id, &mv, 12);
            let action = runner.tick(&mut db, profile, Some(&engine), &events);
            if id < 3 {
                assert!(matches!(action, QueueAction::Analyze(_)), "step {id}");
            }
        }

        assert!(runner.run.is_none(), "the pass was stored");
        assert_eq!(runner.phase, Phase::Finished);
        let counts = db.queue_counts(profile).unwrap();
        assert_eq!(counts.done, 1);
        let review = db.latest_review(profile, ids[0]).unwrap().unwrap();
        assert!(review.accuracy_white.is_some());
        assert!(review.settings_hash.contains("movetime=700"));
        assert_eq!(runner.last.as_ref().unwrap().title, "Me vs Them");
    }

    #[test]
    fn a_game_already_reviewed_is_marked_done_without_searching() {
        let (mut db, profile, ids) = setup(1);
        let engine = info();
        let config = ReviewConfig::load(&db, profile);
        let identity = config.identity(&engine);
        let name = engine.name.clone();
        db.save_review(
            profile,
            ids[0],
            &crate::data::ReviewInput {
                engine_name: &name,
                engine_version: "19",
                nnue: None,
                settings_hash: &identity,
                accuracy_white: Some(80.0),
                accuracy_black: Some(70.0),
                depth: Some(12),
                thresholds: None,
                accuracy_config: None,
                moves: Vec::new(),
            },
        )
        .unwrap();

        let mut runner = QueueRunner::new(false, 0);
        runner.start(&db, profile).unwrap();
        let action = runner.tick(&mut db, profile, Some(&engine), &[]);
        assert_eq!(action, QueueAction::None, "nothing was searched");
        assert_eq!(runner.phase, Phase::Finished);
        assert_eq!(runner.cached_skips, 1);
        let counts = db.queue_counts(profile).unwrap();
        assert_eq!(counts.done, 1);
        let item = &db.queue(profile).unwrap()[0];
        assert_eq!(item.state, QueueState::Done);
        assert!(
            item.note
                .as_deref()
                .unwrap_or_default()
                .contains("Already reviewed"),
            "{:?}",
            item.note
        );
    }

    #[test]
    fn pausing_drops_the_search_and_resuming_asks_the_same_position_again() {
        let (mut db, profile, _) = setup(1);
        let engine = info();
        let mut runner = QueueRunner::new(false, 0);
        runner.start(&db, profile).unwrap();
        let QueueAction::Analyze(_) = runner.tick(&mut db, profile, Some(&engine), &[]) else {
            panic!("expected a search");
        };
        runner.began(7);
        assert!(runner.run.as_ref().unwrap().is_waiting());

        assert!(runner.pause(), "a search was outstanding");
        assert_eq!(runner.phase, Phase::Paused);
        assert!(!runner.run.as_ref().unwrap().is_waiting());
        // A paused runner asks for nothing, so the engine stays idle.
        assert_eq!(
            runner.tick(&mut db, profile, Some(&engine), &[]),
            QueueAction::None
        );

        runner.resume();
        let action = runner.tick(&mut db, profile, Some(&engine), &[]);
        let QueueAction::Analyze(request) = action else {
            panic!("expected the position to be asked again");
        };
        assert_eq!(
            request.fen,
            runner.run.as_ref().unwrap().fens[0],
            "resume must not skip a position"
        );
    }

    #[test]
    fn cancelling_returns_the_unfinished_game_to_pending() {
        let (mut db, profile, ids) = setup(1);
        let engine = info();
        let mut runner = QueueRunner::new(false, 0);
        runner.start(&db, profile).unwrap();
        let QueueAction::Analyze(_) = runner.tick(&mut db, profile, Some(&engine), &[]) else {
            panic!("expected a search");
        };
        runner.began(3);
        assert!(runner.cancel(&db, profile), "the engine must be stopped");
        assert_eq!(runner.phase, Phase::Idle);
        let item = &db.queue(profile).unwrap()[0];
        assert_eq!(item.state, QueueState::Pending);
        assert!(
            item.note.as_deref().unwrap_or_default().contains("Stopped"),
            "{:?}",
            item.note
        );
        // Nothing was stored for the game.
        assert!(db.latest_review(profile, ids[0]).unwrap().is_none());
    }

    #[test]
    fn a_game_that_cannot_be_replayed_fails_without_stopping_the_batch() {
        let (mut db, profile, ids) = setup(2);
        // Replace the first game's PGN with something the rules cannot replay.
        db.conn()
            .execute(
                "UPDATE games SET pgn = '[White \"Me\"]\n\n1. e9 e5 *' WHERE id = ?1",
                rusqlite::params![ids[0]],
            )
            .unwrap();

        let engine = info();
        let mut runner = QueueRunner::new(false, 0);
        runner.start(&db, profile).unwrap();
        let action = runner.tick(&mut db, profile, Some(&engine), &[]);
        // The bad game is reported and the runner is already on the second.
        assert!(matches!(action, QueueAction::Analyze(_)), "{action:?}");
        assert!(runner.error.is_some());
        let counts = db.queue_counts(profile).unwrap();
        assert_eq!(counts.failed, 1);
        assert_eq!(counts.running, 1);
        assert_eq!(db.queue_failures(profile).unwrap().len(), 1);
        assert_eq!(runner.current_game, Some(ids[1]));
    }

    #[test]
    fn a_crashed_engine_fails_the_current_game_and_moves_on() {
        let (mut db, profile, _) = setup(2);
        let engine = info();
        let mut runner = QueueRunner::new(false, 0);
        runner.start(&db, profile).unwrap();
        let QueueAction::Analyze(_) = runner.tick(&mut db, profile, Some(&engine), &[]) else {
            panic!("expected a search");
        };
        runner.began(11);
        let events = vec![EngineEvent::Crashed {
            role: EngineRole::Coach,
            message: "engine exited".into(),
        }];
        let action = runner.tick(&mut db, profile, Some(&engine), &events);
        assert!(
            matches!(action, QueueAction::Analyze(_)),
            "next game starts"
        );
        let counts = db.queue_counts(profile).unwrap();
        assert_eq!(counts.failed, 1);
        assert!(
            runner
                .error
                .as_deref()
                .unwrap_or_default()
                .contains("engine exited"),
            "{:?}",
            runner.error
        );
    }

    #[test]
    fn an_unavailable_engine_leaves_the_queue_waiting() {
        let (mut db, profile, _) = setup(1);
        let mut runner = QueueRunner::new(false, 0);
        runner.start(&db, profile).unwrap();
        assert_eq!(
            runner.tick(&mut db, profile, None, &[]),
            QueueAction::None,
            "no engine means no analysis, not a failure"
        );
        assert_eq!(runner.phase, Phase::Running);
        let counts = db.queue_counts(profile).unwrap();
        assert_eq!(counts.pending, 1);
        assert_eq!(counts.failed, 0);
    }

    #[test]
    fn low_cpu_mode_changes_the_pass_identity() {
        let (mut db, profile, _) = setup(1);
        let engine = info();
        let mut runner = QueueRunner::new(true, 9);
        runner.start(&db, profile).unwrap();
        let config = runner.config.clone().unwrap();
        assert_eq!(config.budget, SearchBudget::Depth(9));
        assert!(config.identity(&engine).contains("depth=9"));
        // And the tick asks for a real search at that identity.
        let action = runner.tick(&mut db, profile, Some(&engine), &[]);
        let QueueAction::Analyze(request) = action else {
            panic!("expected a search");
        };
        assert_eq!(request.depth, Some(9));
        assert_eq!(request.movetime_ms, None);
    }

    #[test]
    fn a_queue_survives_a_restart_mid_game() {
        let (mut db, profile, ids) = setup(2);
        let engine = info();
        let mut runner = QueueRunner::new(false, 0);
        runner.start(&db, profile).unwrap();
        let QueueAction::Analyze(_) = runner.tick(&mut db, profile, Some(&engine), &[]) else {
            panic!("expected a search");
        };
        runner.began(21);
        // The app closes here. On the next launch the row is running, so it is
        // reset to pending and the queue offers it again.
        assert_eq!(db.reset_running_queue(profile).unwrap(), 1);
        let mut fresh = QueueRunner::new(false, 0);
        fresh.start(&db, profile).unwrap();
        let action = fresh.tick(&mut db, profile, Some(&engine), &[]);
        let QueueAction::Analyze(request) = action else {
            panic!("the interrupted game is offered again");
        };
        assert_eq!(request.fen, fresh.run.as_ref().unwrap().fens[0]);
        assert_eq!(
            fresh.current_game,
            Some(ids[0]),
            "the same game, not the next"
        );
    }

    #[test]
    fn reviewing_one_game_leaves_the_others_pending() {
        let (mut db, profile, ids) = setup(3);
        let engine = info();
        let queue = db.queue(profile).unwrap();
        // Pick the last row: a batch would have started at the first one, so
        // this proves the focus is honoured rather than the queue order.
        let picked = queue.last().unwrap().clone();
        let mut runner = QueueRunner::new(false, 0);
        runner.start_one(&db, profile, picked.id).unwrap();
        assert_eq!(runner.phase, Phase::Running);
        assert!(runner.single);

        let QueueAction::Analyze(_) = runner.tick(&mut db, profile, Some(&engine), &[]) else {
            panic!("expected a search");
        };
        assert_eq!(
            runner.current_game,
            Some(ids[2]),
            "the picked game, not the first"
        );

        for id in 1..=3u64 {
            runner.began(id);
            let events = answer(id, "e2e4", 12);
            runner.tick(&mut db, profile, Some(&engine), &events);
        }

        assert_eq!(runner.phase, Phase::Finished, "one game ends the batch");
        let counts = db.queue_counts(profile).unwrap();
        assert_eq!(counts.done, 1);
        assert_eq!(counts.pending, 2, "the rest were left alone");
        assert!(db.latest_review(profile, ids[2]).unwrap().is_some());
        assert!(db.latest_review(profile, ids[0]).unwrap().is_none());
    }

    #[test]
    fn reviewing_a_row_that_is_gone_is_refused() {
        let (db, profile, _) = setup(1);
        let mut runner = QueueRunner::new(false, 0);
        let err = runner.start_one(&db, profile, 9_999).unwrap_err();
        assert!(err.contains("no longer"), "{err}");
        assert_eq!(runner.phase, Phase::Idle);
    }

    /// CPU clock ticks (utime + stime) burned so far by Stockfish processes
    /// that are direct children of this test process, read from /proc.
    #[cfg(target_os = "linux")]
    fn stockfish_cpu_ticks() -> u64 {
        let me = std::process::id();
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return 0;
        };
        let mut ticks = 0;
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_str().and_then(|s| s.parse::<u32>().ok()).is_none() {
                continue;
            }
            let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else {
                continue;
            };
            let Some(open) = stat.find('(') else { continue };
            let Some(close) = stat.rfind(')') else {
                continue;
            };
            if &stat[open + 1..close] != "stockfish" {
                continue;
            }
            // After the command: state(0) ppid(1) ... utime(11) stime(12).
            let fields: Vec<&str> = stat[close + 1..].split_whitespace().collect();
            let ppid = fields
                .get(1)
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0);
            if ppid != me {
                continue;
            }
            let utime: u64 = fields.get(11).and_then(|v| v.parse().ok()).unwrap_or(0);
            let stime: u64 = fields.get(12).and_then(|v| v.parse().ok()).unwrap_or(0);
            ticks += utime + stime;
        }
        ticks
    }

    /// Live verification of the queue against the real bundled Stockfish and
    /// a scratch database filled by the live import test. Skips itself unless
    /// `CT_LIVE_DB` names that database and Stockfish is installed.
    ///
    /// It reviews one real imported game in low-CPU mode (one thread, depth
    /// cap 8), pauses mid-search and reads the engine's own CPU time from
    /// /proc to prove the pause released the processor within a second, resumes
    /// the same position, lets the game finish, and finally asks for the same
    /// game again to prove the stored pass is reused rather than re-searched.
    ///
    /// ```text
    /// CT_LIVE_DB=/tmp/ct-live/chesstrainer/chess-trainer.sqlite \
    ///   cargo test review::queue::tests::live_queue -- --ignored --nocapture
    /// ```
    #[cfg(target_os = "linux")]
    #[test]
    fn live_queue_pauses_releases_cpu_resumes_and_finishes() {
        use crate::engine::{EngineManager, EngineMode, EngineOptions};
        use std::time::{Duration, Instant};

        let Ok(path) = std::env::var("CT_LIVE_DB") else {
            eprintln!("CT_LIVE_DB not set (run live_import first); skipping live queue check");
            return;
        };
        let path = std::path::PathBuf::from(path);
        let mut db = Db::open(&path).expect("scratch database");
        let profile = db
            .profiles()
            .unwrap()
            .first()
            .map(|p| p.id)
            .expect("the scratch database has a profile");
        let item = db
            .queue(profile)
            .unwrap()
            .into_iter()
            .find(|i| i.state == QueueState::Pending)
            .expect("a pending queued game (run live_import first)");
        eprintln!(
            "queue row {} (game {}): {}",
            item.id,
            item.game_id,
            item.title()
        );

        let Some(binary) = crate::engine::discover() else {
            eprintln!("no Stockfish installed; skipping the live queue check");
            return;
        };
        eprintln!("engine binary: {}", binary.path.display());
        let mut engine = EngineManager::start(
            Some(binary),
            EngineMode::Single,
            EngineOptions::coach(64, 1),
        );
        let handshake = Instant::now();
        let mut info: Option<EngineInfo> = None;
        while handshake.elapsed() < Duration::from_secs(20) {
            let _ = engine.poll();
            if info.is_none() {
                info = engine.engine_info().cloned();
            }
            if info.is_some() && engine.is_ready(EngineRole::Coach) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let info = info.expect("Stockfish completed its handshake");
        eprintln!("engine: {} (bundled: {})", info.name, info.bundled);
        assert!(info.name.starts_with("Stockfish"), "{}", info.name);

        let depth_cap = 8;
        let mut runner = QueueRunner::new(true, depth_cap);
        runner.start_one(&db, profile, item.id).unwrap();
        let config = runner.config.clone().unwrap();
        assert_eq!(config.budget, SearchBudget::Depth(depth_cap));
        let identity = config.identity(&info);
        eprintln!("pass identity: {identity}");
        assert!(
            identity.contains(&format!("depth={depth_cap}")),
            "low-CPU mode is a depth pass, got {identity}"
        );

        let mut events: Vec<EngineEvent> = Vec::new();
        let mut asked = 0u32;
        // Feed events in, act on what the runner asks for, and report whether a
        // search was sent so the caller can count them.
        let tick = |db: &mut Db,
                    runner: &mut QueueRunner,
                    engine: &mut EngineManager,
                    events: &mut Vec<EngineEvent>|
         -> bool {
            events.extend(engine.poll());
            let action = runner.tick(db, profile, Some(&info), events);
            events.clear();
            if let QueueAction::Analyze(request) = action {
                let id = engine
                    .analyze(EngineRole::Coach, request)
                    .expect("Stockfish accepts the search");
                runner.began(id);
                return true;
            }
            false
        };

        // Let it search for 400 ms, keeping the queue fed, and measure the CPU
        // the engine burned doing it.
        let burn_start = stockfish_cpu_ticks();
        let window = Instant::now();
        while window.elapsed() < Duration::from_millis(400) {
            if tick(&mut db, &mut runner, &mut engine, &mut events) {
                asked += 1;
            }
            assert_eq!(
                runner.phase,
                Phase::Running,
                "the game finished before it could be paused"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        // Make sure a search is outstanding at the moment of pausing.
        while !runner.run.as_ref().is_some_and(ReviewRun::is_waiting) {
            if tick(&mut db, &mut runner, &mut engine, &mut events) {
                asked += 1;
            }
        }
        let burning = stockfish_cpu_ticks().saturating_sub(burn_start);
        eprintln!("CPU while searching: {burning} ticks in ~400 ms ({asked} searches)");
        assert!(
            burning >= 5,
            "the engine was not actually searching: {burning} ticks"
        );

        // ---- Pause: the search is dropped and CPU must fall quickly ----------
        assert!(
            runner.pause(),
            "a running batch with a search outstanding pauses"
        );
        engine.stop(EngineRole::Coach);
        assert_eq!(runner.phase, Phase::Paused);
        // Within a second the stop must have taken effect; leave the engine
        // time to emit Cancelled, then measure idle CPU over the next 400 ms.
        std::thread::sleep(Duration::from_millis(800));
        let drain = engine.poll();
        assert_eq!(
            runner.tick(&mut db, profile, Some(&info), &drain),
            QueueAction::None,
            "a paused runner asks for nothing"
        );
        let idle_start = stockfish_cpu_ticks();
        std::thread::sleep(Duration::from_millis(400));
        let idle_burn = stockfish_cpu_ticks().saturating_sub(idle_start);
        eprintln!("CPU while paused: {idle_burn} ticks in 400 ms");
        assert!(
            idle_burn <= 2,
            "pause did not release the CPU: {idle_burn} ticks in 400 ms"
        );
        assert_eq!(runner.phase, Phase::Paused);
        assert_eq!(
            db.queue_item(profile, item.id).unwrap().unwrap().state,
            QueueState::Running,
            "the game in flight is held, not failed or finished"
        );
        let held_next = runner.run.as_ref().map(|run| run.next);
        assert!(
            held_next.is_some(),
            "the paused run keeps its place in the game"
        );

        // ---- Resume: the same position is asked again and the game finishes --
        runner.resume();
        let resumed = Instant::now();
        let mut last_next = held_next;
        while runner.phase == Phase::Running {
            if tick(&mut db, &mut runner, &mut engine, &mut events) {
                asked += 1;
            }
            if let Some(next) = runner.run.as_ref().map(|run| run.next) {
                last_next = Some(next);
            }
            if resumed.elapsed() > Duration::from_secs(240) {
                panic!(
                    "queue did not finish one game in 240 s (at position {:?})",
                    last_next
                );
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            runner.phase,
            Phase::Finished,
            "one-game batch ends after it"
        );
        assert_eq!(runner.error, None);

        let row = db.queue_item(profile, item.id).unwrap().unwrap();
        assert_eq!(row.state, QueueState::Done);
        let review = db
            .latest_review(profile, item.game_id)
            .unwrap()
            .expect("the pass was stored");
        eprintln!(
            "stored review: {} {} · hash {} · depth {:?} · white {:?} black {:?}",
            review.engine_name,
            review.engine_version,
            review.settings_hash,
            review.depth,
            review.accuracy_white,
            review.accuracy_black
        );
        assert!(review.engine_name.starts_with("Stockfish"));
        assert_eq!(review.settings_hash, identity);
        assert!(
            review.engine_version.starts_with("19"),
            "{}",
            review.engine_version
        );
        assert_eq!(review.depth, Some(depth_cap));
        assert!(db.reviewed_at(profile, item.game_id, &identity).unwrap());
        let last = runner.last.clone().expect("the completed card is filled");
        assert!(!last.cached);
        assert!(
            last.accuracy_white.is_some() || last.accuracy_black.is_some(),
            "a review without an accuracy is not a finished review"
        );

        // ---- The same game again: the stored pass is reused, not re-searched -
        runner.start_one(&db, profile, item.id).unwrap();
        events.extend(engine.poll());
        let replay = runner.tick(&mut db, profile, Some(&info), &events);
        events.clear();
        assert_eq!(replay, QueueAction::None, "no search may be issued");
        assert_eq!(runner.phase, Phase::Finished);
        assert_eq!(runner.cached_skips, 1);
        let row = db.queue_item(profile, item.id).unwrap().unwrap();
        assert_eq!(row.state, QueueState::Done);
        assert_eq!(
            row.note.as_deref(),
            Some("Already reviewed with these settings.")
        );
        let again = db.latest_review(profile, item.game_id).unwrap().unwrap();
        assert_eq!(again.id, review.id, "no second review row was written");

        engine.shutdown();
        eprintln!(
            "LIVE QUEUE OK: {} reviewed at depth {depth_cap} after {asked} searches and reused",
            item.title()
        );
    }
}
