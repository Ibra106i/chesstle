//! Application state, navigation and startup wiring.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use tracing::{info, warn};

use crate::assets::fonts;
use crate::data::{Db, Profile};
use crate::engine::{EngineManager, EngineMode, EngineEvent, EngineOptions, EngineRole, StrengthPlan};
use crate::import::worker::SyncJob;
use crate::perf::Monitor;
use crate::session::{ColourChoice, Handicap, TimeControl};
use crate::sound::{SoundConfig, SoundPlayer};
use crate::theme::{BoardSkin, ThemeStore};
use crate::ui::screens::accounts::AccountsUi;
use crate::ui::screens::catalog::CatalogUi;
use crate::ui::screens::live_game::{LiveGameState, LiveStart};

pub mod events;
pub mod shell;
pub mod shot;

/// Every route the application can display. The twelve supplied designs come
/// first in reference order; the seven additional interfaces follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Route {
    Home,
    BotLadder,
    LiveGame,
    GameReview,
    Accounts,
    Insights,
    Puzzles,
    BotBuilder,
    Training,
    Settings,
    LiveGameWood,
    ThemeEditor,
    // Additional required interfaces.
    LearnHome,
    PathwayMap,
    CourseCreator,
    LessonPlayer,
    Calibration,
    ReviewQueue,
    /// Every imported Chess.com and Lichess game for the profile, listed like
    /// a game archive with a final-position thumbnail and a Review action.
    GameCatalog,
}

impl Route {
    /// Sidebar order exactly as drawn: the supplied routes with Game Catalog
    /// inserted next to Accounts, then the additional routes except the catalog.
    /// Ctrl+1..8 jump to the first eight of these.
    pub const SIDEBAR: [Route; 19] = [
        Route::Home,
        Route::BotLadder,
        Route::LiveGame,
        Route::GameReview,
        Route::Accounts,
        Route::GameCatalog,
        Route::Insights,
        Route::Puzzles,
        Route::BotBuilder,
        Route::Training,
        Route::Settings,
        Route::LiveGameWood,
        Route::ThemeEditor,
        Route::LearnHome,
        Route::PathwayMap,
        Route::CourseCreator,
        Route::LessonPlayer,
        Route::Calibration,
        Route::ReviewQueue,
    ];

    pub const SUPPLIED: [Route; 12] = [
        Route::Home,
        Route::BotLadder,
        Route::LiveGame,
        Route::GameReview,
        Route::Accounts,
        Route::Insights,
        Route::Puzzles,
        Route::BotBuilder,
        Route::Training,
        Route::Settings,
        Route::LiveGameWood,
        Route::ThemeEditor,
    ];

    pub const ADDITIONAL: [Route; 7] = [
        Route::LearnHome,
        Route::PathwayMap,
        Route::CourseCreator,
        Route::LessonPlayer,
        Route::Calibration,
        Route::ReviewQueue,
        Route::GameCatalog,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Route::Home => "Home",
            Route::BotLadder => "Bot Ladder",
            Route::LiveGame => "Live Game",
            Route::GameReview => "Game Review",
            Route::Accounts => "Accounts & Import",
            Route::Insights => "Insights",
            Route::Puzzles => "Puzzles",
            Route::BotBuilder => "Custom Bot Builder",
            Route::Training => "Opening & Endgame Training",
            Route::Settings => "Settings",
            Route::LiveGameWood => "Live Game · Wood",
            Route::ThemeEditor => "Theme Editor",
            Route::LearnHome => "Learn",
            Route::PathwayMap => "Pathway Map",
            Route::CourseCreator => "Course Creator",
            Route::LessonPlayer => "Lesson Player",
            Route::Calibration => "Calibration",
            Route::ReviewQueue => "Review Queue",
            Route::GameCatalog => "Game Catalog",
        }
    }

    pub fn eyebrow(self) -> &'static str {
        match self {
            Route::Home => "Dashboard",
            Route::BotLadder => "Opponents",
            Route::LiveGame => "Play",
            Route::GameReview => "Analysis",
            Route::Accounts => "Sync",
            Route::Insights => "Statistics",
            Route::Puzzles => "Training",
            Route::BotBuilder => "Create",
            Route::Training => "Academy",
            Route::Settings => "Preferences",
            Route::LiveGameWood => "Play",
            Route::ThemeEditor => "Appearance",
            Route::LearnHome => "Academy",
            Route::PathwayMap => "Academy",
            Route::CourseCreator => "Academy",
            Route::LessonPlayer => "Academy",
            Route::Calibration => "Engine",
            Route::ReviewQueue => "Analysis",
            Route::GameCatalog => "Library",
        }
    }

}

/// Performance configuration (F4). Values are persisted per profile and later
/// handed to the engine manager and the animation layer.
#[derive(Clone, Debug, PartialEq)]
pub struct PerfConfig {
    pub low_end_mode: bool,
    pub hash_mb: u32,
    pub threads: u32,
    pub depth_cap: u32,
    pub max_ram_mb: u32,
    pub animations: bool,
    pub reduced_motion: bool,
    pub repaint_on_demand: bool,
}

impl Default for PerfConfig {
    fn default() -> Self {
        Self {
            low_end_mode: false,
            hash_mb: 128,
            threads: 2,
            depth_cap: 0,
            max_ram_mb: 1024,
            animations: true,
            reduced_motion: false,
            repaint_on_demand: true,
        }
    }
}

impl PerfConfig {
    pub fn from_settings(db: &Db, profile: i64) -> Self {
        let mut cfg = Self::default();
        let get = |k: &str| db.get_setting(profile, k).ok().flatten();
        if let Some(v) = get("perf.low_end") {
            cfg.low_end_mode = v == "1";
        }
        if let Some(v) = get("perf.hash_mb").and_then(|v| v.parse().ok()) {
            cfg.hash_mb = v;
        }
        if let Some(v) = get("perf.threads").and_then(|v| v.parse().ok()) {
            cfg.threads = v;
        }
        if let Some(v) = get("perf.depth_cap").and_then(|v| v.parse().ok()) {
            cfg.depth_cap = v;
        }
        if let Some(v) = get("perf.max_ram_mb").and_then(|v| v.parse().ok()) {
            cfg.max_ram_mb = v;
        }
        if let Some(v) = get("perf.animations") {
            cfg.animations = v == "1";
        }
        if let Some(v) = get("perf.reduced_motion") {
            cfg.reduced_motion = v == "1";
        }
        if let Some(v) = get("perf.repaint_on_demand") {
            cfg.repaint_on_demand = v == "1";
        }
        if cfg.low_end_mode {
            // Low-end mode overrides individual budgets so the preset is coherent.
            cfg.hash_mb = cfg.hash_mb.min(32);
            cfg.threads = 1;
            cfg.animations = false;
        }
        cfg
    }

    pub fn save(&self, db: &Db, profile: i64) {
        let pairs = [
            ("perf.low_end", flag(self.low_end_mode)),
            ("perf.hash_mb", self.hash_mb.to_string()),
            ("perf.threads", self.threads.to_string()),
            ("perf.depth_cap", self.depth_cap.to_string()),
            ("perf.max_ram_mb", self.max_ram_mb.to_string()),
            ("perf.animations", flag(self.animations)),
            ("perf.reduced_motion", flag(self.reduced_motion)),
            ("perf.repaint_on_demand", flag(self.repaint_on_demand)),
        ];
        for (k, v) in pairs {
            if let Err(e) = db.set_setting(profile, k, &v) {
                warn!("failed to persist {k}: {e}");
            }
        }
    }
}

fn flag(b: bool) -> String {
    if b { "1" } else { "0" }.to_string()
}

/// The profile's bot think-delay choice, defaulting to Natural.
fn load_think_delay(db: &Db, profile: i64) -> crate::engine::ThinkDelay {
    db.get_setting(profile, "game.think_delay")
        .ok()
        .flatten()
        .and_then(|v| crate::engine::ThinkDelay::from_key(&v))
        .unwrap_or_default()
}

/// Where the app keeps its data. Falls back to a local directory if the OS
/// config path is unavailable, so the app still runs from a portable folder.
pub fn data_dir() -> PathBuf {
    directories::ProjectDirs::from("org", "chesstrainer", "ChessTrainer")
        .map(|d| d.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("data"))
}

/// Everything the setup sheet needs to start a game, and the last choices
/// made. Kept on the app so the sheet survives a route change and the same
/// preferences are offered next time.
#[derive(Clone, Debug)]
pub struct GameSetup {
    /// `None` is the full-strength engine.
    pub bot: Option<crate::data::ladder::Bot>,
    pub colour: ColourChoice,
    pub control: usize,
    pub handicap_enabled: bool,
    pub handicap_side: shakmaty::Color,
    pub queen: bool,
    pub rooks: u8,
    pub bishops: u8,
    pub knights: u8,
}

impl GameSetup {
    /// Load the profile's last time control, colour and handicap, with the
    /// opponent the caller asked for.
    pub fn load(db: &Db, profile: i64, bot: Option<crate::data::ladder::Bot>) -> Self {
        let get = |key: &str| db.get_setting(profile, key).ok().flatten();
        let colour = get("game.colour")
            .and_then(|v| ColourChoice::from_key(&v))
            .unwrap_or(ColourChoice::White);
        let control = get("game.control")
            .and_then(|v| TimeControl::from_key(&v))
            .map(|c| c.preset_index())
            .unwrap_or(0);
        let handicap: Handicap = get("game.handicap")
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        Self {
            bot,
            colour,
            control,
            handicap_enabled: !handicap.is_none(),
            handicap_side: handicap.side.unwrap_or(shakmaty::Color::White),
            queen: handicap.queen,
            rooks: handicap.rooks,
            bishops: handicap.bishops,
            knights: handicap.knights,
        }
    }

    pub fn save(&self, db: &Db, profile: i64) {
        let _ = db.set_setting(profile, "game.colour", self.colour.key());
        let _ = db.set_setting(profile, "game.control", &self.control().key());
        if let Ok(json) = serde_json::to_string(&self.handicap()) {
            let _ = db.set_setting(profile, "game.handicap", &json);
        }
    }

    pub fn control(&self) -> TimeControl {
        TimeControl::PRESETS
            .get(self.control)
            .map(|(_, c)| *c)
            .unwrap_or(TimeControl::PRESETS[0].1)
    }

    pub fn handicap(&self) -> Handicap {
        if !self.handicap_enabled {
            return Handicap::default();
        }
        Handicap {
            side: Some(self.handicap_side),
            queen: self.queen,
            rooks: self.rooks,
            bishops: self.bishops,
            knights: self.knights,
        }
        .normalise()
    }
}

pub struct App {
    pub db: Db,
    pub profiles: Vec<Profile>,
    pub active_profile: i64,
    pub profile_menu_open: bool,
    pub new_profile_name: String,
    pub rename_buffer: String,
    pub rename_seeded: bool,
    pub delete_confirm: Option<i64>,

    pub route: Route,
    pub themes: ThemeStore,
    pub perf: PerfConfig,
    /// Artificial pause before the bot searches: Off / Natural / Slow.
    pub bot_think_delay: crate::engine::ThinkDelay,
    pub monitor: Monitor,

    /// Stockfish identification, filled in by the live handshake.
    pub engine_status: EngineStatus,
    pub engine: EngineManager,
    /// Opponent and live-coach events, kept until the live screen consumes
    /// them even if the player is browsing another route when they arrive.
    pub live_events: Vec<EngineEvent>,
    /// Coach events belonging to the open Game Review screen.
    pub review_events: Vec<EngineEvent>,
    /// Coach events belonging to the background review queue.
    pub queue_events: Vec<EngineEvent>,
    /// Collapses engine info lines and rate-limits UI updates.
    engine_event_coalescer: crate::app::events::EngineEventCoalescer,
    /// The in-progress game, shared by Screen 3 and Screen 11.
    pub live: Option<LiveGameState>,
    /// Screen 4 and the review queue. Dropped on a profile switch, because
    /// every review it shows belongs to one profile.
    pub review: Option<crate::ui::screens::game_review::ReviewScreen>,
    /// The ladder bot currently being faced, if the game was launched from
    /// the ladder. `None` means the unconfigured full-strength opponent.
    pub opponent: Option<crate::data::ladder::Bot>,
    /// Calibration tool state: the chosen pairing and any running gauntlet.
    pub calibration: Option<crate::ui::screens::calibration::CalibrationState>,
    /// Custom bot builder state, kept so a half-finished bot survives a route
    /// change. Cleared when the profile changes.
    pub builder: Option<crate::ui::screens::bot_builder::BuilderState>,
    /// The new-game sheet, when it is open.
    pub setup: Option<GameSetup>,
    /// Board palette layered over the active theme.
    pub board_skin: BoardSkin,
    /// Real audio output through the system player.
    pub sound: SoundPlayer,
    /// An imported piece set, or `None` for the embedded Cburnett artwork.
    pub pieces_custom: Option<crate::assets::pieces::PieceSources>,
    /// Bumped whenever `pieces_custom` changes, so a cached board re-renders.
    pub pieces_revision: u64,

    /// Accounts & Import screen state: typing, filters and the unlink confirm.
    /// Kept on the app so a route change does not lose what was typed.
    pub accounts_ui: AccountsUi,
    /// Game Catalog screen state: loaded rows, filters, selection, favourites
    /// and the cached final positions of visible games.
    pub catalog_ui: CatalogUi,
    /// The background review queue. It lives here, not on its screen, so a
    /// batch keeps running while the player browses elsewhere.
    pub queue: crate::review::queue::QueueRunner,
    /// The running import, if any. One at a time, so a second account cannot
    /// compete with the first for bandwidth or for the database.
    pub sync_job: Option<SyncJob>,
    /// The database file, so the sync worker can open its own connection.
    pub db_path: PathBuf,

    pub toasts: Vec<(String, std::time::Instant, bool)>,
    pub show_shortcuts: bool,
    pub show_route_index: bool,
    /// F3 frame-time overlay.
    pub show_perf_overlay: bool,
    /// Rolling frame metrics for the overlay and the perf harness.
    pub perf_tracker: crate::perf::Tracker,
    /// Own ~30 steps/s hold-repeat state for navigation keys.
    pub key_repeat: crate::shortcuts::RepeatState,
    /// Wheel delta accumulated while the pointer is over the active board.
    pub wheel_accum: f32,
    editor: Option<crate::ui::screens::theme_editor::EditorState>,
    shot: Option<shot::Shotter>,
}

#[derive(Clone, Debug)]
pub enum EngineStatus {
    NotFound(String),
    Found { path: String, label: String },
}

impl App {
    pub fn boot(cc: &eframe::CreationContext<'_>) -> Result<Self> {
        fonts::install(&cc.egui_ctx);
        Self::build(&cc.egui_ctx)
    }

    /// Build the full application against a bare egui context. Shared by
    /// eframe boot and the scripted performance harness.
    pub fn build(egui_ctx: &egui::Context) -> Result<Self> {
        let db_path = data_dir().join("chess-trainer.sqlite");
        info!("database at {}", db_path.display());
        let db = Db::open(&db_path)?;

        let profiles = db.profiles()?;
        let active_profile = profiles
            .first()
            .map(|p| p.id)
            .unwrap_or_else(|| db.create_profile("Player", "Knight").unwrap_or(1));

        let saved = db.get_setting(active_profile, "ui.route").ok().flatten();
        let route = saved
            .and_then(|r| route_from_key(&r))
            .unwrap_or(Route::Home);

        // Seed the shipped ladder and its provisional rating map. Both are
        // idempotent: calibrated rows and edited bots are left alone.
        if let Err(e) = db.seed_rating_map().and_then(|_| db.seed_builtin_bots()) {
            warn!("could not seed the bot ladder: {e}");
        }

        let themes = load_themes(&db, active_profile);
        let perf = PerfConfig::from_settings(&db, active_profile);
        let bot_think_delay = load_think_delay(&db, active_profile);
        let board_skin = db
            .get_setting(active_profile, "board.skin")
            .ok()
            .flatten()
            .and_then(|v| BoardSkin::from_key(&v))
            .unwrap_or(BoardSkin::Theme);
        let sound = SoundPlayer::new(SoundConfig::load(&db, active_profile));
        let pieces_custom = load_piece_set(&db, active_profile);
        let (engine, engine_status) = start_engine(&perf);
        let queue = crate::review::queue::QueueRunner::new(perf.low_end_mode, perf.depth_cap);

        let app = Self {
            db,
            profiles,
            active_profile,
            profile_menu_open: false,
            new_profile_name: String::new(),
            rename_buffer: String::new(),
            rename_seeded: false,
            delete_confirm: None,
            route,
            themes,
            perf,
            bot_think_delay,
            monitor: Monitor::start(),
            engine_status,
            engine,
            live_events: Vec::new(),
            review_events: Vec::new(),
            queue_events: Vec::new(),
            engine_event_coalescer: crate::app::events::EngineEventCoalescer::new(),
            live: None,
            review: None,
            opponent: None,
            calibration: None,
            builder: None,
            setup: None,
            board_skin,
            sound,
            pieces_custom,
            pieces_revision: 0,
            accounts_ui: AccountsUi::default(),
            catalog_ui: CatalogUi::default(),
            queue,
            sync_job: None,
            db_path: db_path.clone(),
            toasts: Vec::new(),
            show_shortcuts: false,
            show_route_index: false,
            show_perf_overlay: std::env::var("CT_PERF_OVERLAY").is_ok_and(|v| v == "1"),
            perf_tracker: crate::perf::Tracker::new(),
            key_repeat: crate::shortcuts::RepeatState::default(),
            wheel_accum: 0.0,
            editor: None,
            shot: shot::Shotter::from_env(),
        };
        // A sync or a review that was mid-flight when the app last closed left
        // a row behind. Neither represents work still running: the sync is
        // closed as interrupted and the review row returns to pending, so the
        // queue offers the same game again rather than stranding it.
        if let Err(e) = app.db.close_stale_sync_runs(active_profile) {
            warn!("could not close interrupted sync runs: {e}");
        }
        if let Err(e) = app.db.reset_running_queue(active_profile) {
            warn!("could not reset an interrupted review queue: {e}");
        }
        app.themes.apply(egui_ctx);
        Ok(app)
    }

    pub fn theme(&self) -> &crate::theme::Theme {
        self.themes.current()
    }

    pub fn active_profile(&self) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == self.active_profile)
    }

    /// Open the setup sheet with a ladder bot chosen. The game itself starts
    /// only when the player presses Start, so colour and time control are real
    /// choices rather than defaults.
    pub fn play_bot(&mut self, bot: crate::data::ladder::Bot, ctx: &egui::Context) {
        self.open_game_setup(Some(bot), ctx);
    }

    pub fn open_game_setup(&mut self, bot: Option<crate::data::ladder::Bot>, ctx: &egui::Context) {
        self.setup = Some(GameSetup::load(&self.db, self.active_profile, bot));
        ctx.request_repaint();
    }

    /// Start the game described by the open setup sheet.
    pub fn start_setup_game(&mut self, ctx: &egui::Context) {
        let Some(setup) = self.setup.take() else {
            return;
        };
        setup.save(&self.db, self.active_profile);
        let mut rng = crate::engine::Rng::from_entropy();
        let colour = setup.colour.resolve(rng.next_f32());
        self.opponent = setup.bot.clone();
        for role in [EngineRole::Opponent, EngineRole::Coach] {
            self.engine.stop(role);
            self.engine.new_game(role);
        }
        self.live_events.clear();
        self.engine_event_coalescer.clear();
        self.live = Some(LiveGameState::started(LiveStart {
            colour,
            control: setup.control(),
            handicap: setup.handicap(),
        }));
        // Fix the identity now, while the opponent is known: a save later in
        // the session must archive the game under the name it was played
        // against, not under whatever the app is set to by then.
        let player = self
            .active_profile()
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Player".into());
        let opponent = self
            .opponent
            .as_ref()
            .map(|b| b.name.clone())
            .unwrap_or_else(|| {
                self.engine
                    .engine_info()
                    .map(|i| i.name.clone())
                    .unwrap_or_else(|| "Stockfish".into())
            });
        if let Some(state) = self.live.as_mut() {
            let (white, black) = match state.player_colour {
                shakmaty::Color::White => (player, opponent),
                shakmaty::Color::Black => (opponent, player),
            };
            let mut tags = crate::chess_core::PgnTags::with_players(white, black).dated();
            tags.time_control = state.control.pgn();
            if let Some(bot) = &self.opponent {
                tags.event = format!("Chess Trainer · {} band", bot.band().label());
            }
            state.pgn_tags = Some(tags);
        }
        self.navigate(Route::LiveGame, ctx);
        ctx.request_repaint();
    }

    /// The strength plan for the current opponent, and the bot id it belongs
    /// to. The engine's advertised range decides the band; when it advertises
    /// none, the shipped catalog top is the fallback weaken floor.
    pub fn opponent_plan(&self) -> (StrengthPlan, Option<i64>) {
        let info = self.engine.engine_info().cloned();
        let range = info.as_ref().and_then(|i| i.elo_range());
        let floor = match range {
            Some((min, _)) => min.clamp(0, u32::MAX as i64) as u32,
            None => crate::data::ladder::top_reference(),
        };
        match &self.opponent {
            Some(bot) => (
                StrengthPlan::for_persona(
                    bot.reference_elo,
                    &bot.personality,
                    range,
                    floor,
                    self.perf.hash_mb,
                ),
                Some(bot.id),
            ),
            None => (StrengthPlan::unlimited(self.perf.hash_mb), None),
        }
    }

    pub fn toast(&mut self, msg: impl Into<String>, error: bool) {
        self.toasts.push((msg.into(), std::time::Instant::now(), error));
    }

    /// Drive the background review queue.
    ///
    /// Ticked here rather than from its screen so a batch keeps working while
    /// the player browses. Two screens own the coach engine — the live game and
    /// the game review — and the queue yields to both instead of competing for
    /// the same process, because two searches on one engine would corrupt each
    /// other's results.
    fn pump_queue(&mut self) {
        use crate::review::queue::{Phase, QueueAction};
        let _span = tracing::trace_span!("queue_pump").entered();

        if self.queue.phase != Phase::Running {
            self.queue_events.clear();
            return;
        }
        if matches!(
            self.route,
            Route::LiveGame | Route::LiveGameWood | Route::GameReview
        ) {
            self.queue_events.clear();
            if self.queue.pause() {
                self.engine.stop(EngineRole::Coach);
            }
            return;
        }

        let info = self.engine.engine_info().cloned();
        if info.is_none() {
            if let Some(error) = self.engine.last_error() {
                let message = format!("The engine could not start, so the queue is waiting: {error}");
                self.queue.pause();
                self.queue.error = Some(message);
            }
            return;
        }

        let events = std::mem::take(&mut self.queue_events);
        let action = self
            .queue
            .tick(&mut self.db, self.active_profile, info.as_ref(), &events);
        if let QueueAction::Analyze(request) = action {
            match self.engine.analyze(EngineRole::Coach, request) {
                Some(id) => self.queue.began(id),
                None => {
                    // Without a live engine the queue would ask for the same
                    // search every frame; stop and say why instead.
                    self.queue.pause();
                    self.queue.error = Some(
                        "The engine is not running, so the queue stopped. Check Settings, then resume."
                            .into(),
                    );
                }
            }
        }
    }

    /// Pause the queue when another screen takes the coach engine.
    fn yield_engine_to(&mut self, route: Route) {
        let owns_coach = matches!(
            route,
            Route::LiveGame | Route::LiveGameWood | Route::GameReview
        );
        if owns_coach && self.queue.pause() {
            self.engine.stop(EngineRole::Coach);
        }
    }

    pub fn navigate(&mut self, route: Route, ctx: &egui::Context) {
        // A review pass owns the coach engine. Leaving the screen releases it
        // rather than leaving a search running with nobody reading the result.
        if route != self.route
            && matches!(self.route, Route::GameReview | Route::ReviewQueue)
            && !matches!(route, Route::GameReview | Route::ReviewQueue)
        {
            if let Some(mut screen) = self.review.take() {
                screen.leave(self);
                self.review = Some(screen);
            }
        }
        // The catalog reloads when it is entered again, so a finished import
        // or a fresh review shows up without restarting the application. Its
        // filters and favourites stay as they were left.
        if route == Route::GameCatalog && self.route != Route::GameCatalog {
            self.catalog_ui.loaded = false;
        }
        let changed = route != self.route;
        self.route = route;
        self.yield_engine_to(route);
        if changed {
            if let Err(e) = self
                .db
                .set_setting(self.active_profile, "ui.route", route_key(route))
            {
                warn!("could not persist route: {e}");
            }
        }
        ctx.memory_mut(|m| m.request_focus(egui::Id::NULL));
    }

    /// Switch the active profile and reload everything that is per-profile.
    pub fn switch_profile(&mut self, id: i64, ctx: &egui::Context) {
        if id == self.active_profile {
            return;
        }
        self.active_profile = id;
        self.perf = PerfConfig::from_settings(&self.db, id);
        self.bot_think_delay = load_think_delay(&self.db, id);
        self.themes = load_themes(&self.db, id);
        self.board_skin = self
            .db
            .get_setting(id, "board.skin")
            .ok()
            .flatten()
            .and_then(|v| BoardSkin::from_key(&v))
            .unwrap_or(BoardSkin::Theme);
        self.sound = SoundPlayer::new(SoundConfig::load(&self.db, id));
        self.pieces_custom = load_piece_set(&self.db, id);
        self.pieces_revision = self.pieces_revision.wrapping_add(1);
        if let Err(e) = self.db.set_setting(id, "profile.active", &id.to_string()) {
            warn!("persist active profile: {e}");
        }
        self.themes.apply(ctx);
        let binary = crate::engine::discover();
        self.engine
            .restart(binary.clone(), engine_mode(&self.perf), engine_options(&self.perf));
        self.engine_status = describe_engine(binary);
        self.live_events.clear();
        self.review_events.clear();
        self.queue_events.clear();
        self.engine_event_coalescer.clear();
        self.live = None;
        // Reviews are per profile: the open pass and the stored list both go.
        self.review = None;
        // A custom bot belongs to the profile that made it.
        self.opponent = None;
        // A gauntlet in flight belongs to the profile that started it.
        self.calibration = None;
        self.builder = None;
        self.setup = None;
        // An import belongs to the profile that started it. Cancelling is
        // responsive; the join happens off this thread so the window does not
        // freeze on an in-flight request. Whatever it already stored stays in
        // the old profile's library.
        if let Some(mut job) = self.sync_job.take() {
            job.cancel();
            std::thread::spawn(move || drop(job));
        }
        self.accounts_ui = AccountsUi::default();
        self.catalog_ui = CatalogUi::default();
        if let Err(e) = self.db.reset_running_queue(id) {
            warn!("could not reset the review queue: {e}");
        }
        // A batch belongs to the profile that built it.
        self.engine.stop(EngineRole::Coach);
        self.queue = crate::review::queue::QueueRunner::new(self.perf.low_end_mode, self.perf.depth_cap);
        self.profile_menu_open = false;
        self.rename_seeded = false;
        self.delete_confirm = None;
        ctx.request_repaint();
    }

    pub fn create_profile(&mut self, ctx: &egui::Context) -> Result<()> {
        let name = self.new_profile_name.trim().to_string();
        let fallback = format!("Player {}", self.profiles.len() + 1);
        let name = if name.is_empty() { fallback } else { name };
        let id = self.db.create_profile(&name, "Knight")?;
        self.profiles = self.db.profiles()?;
        self.new_profile_name.clear();
        self.switch_profile(id, ctx);
        info!("created profile {name} (id {id})");
        Ok(())
    }

    /// Drain engine events once per frame: react to failures, coalesce and
    /// rate-limit info updates, then route each event to its owner.
    fn poll_engine(&mut self) {
        const MAX_EVENTS_PER_FRAME: usize = 512;
        let _span = tracing::trace_span!("engine_drain").entered();
        let fresh = self.engine.poll_bounded(MAX_EVENTS_PER_FRAME);
        for event in &fresh {
            match event {
                EngineEvent::Ready { info, .. } => {
                    let label = match info.elo_range() {
                        Some((min, max)) => {
                            format!("{} · Elo {min}–{max}", info.name)
                        }
                        None => info.name.clone(),
                    };
                    let source = if info.bundled { "bundled" } else { "system" };
                    self.engine_status = EngineStatus::Found {
                        path: info.path.display().to_string(),
                        label: format!("{label} ({source})"),
                    };
                }
                EngineEvent::Crashed { message, .. } => {
                    self.toast(format!("Engine crashed: {message}"), true);
                }
                EngineEvent::Failed { message, .. } => {
                    self.toast(format!("Engine unavailable: {message}"), true);
                }
                EngineEvent::Recovered { .. } => {
                    self.toast("Engine recovered", false);
                }
                _ => {}
            }
        }
        let ready = self
            .engine_event_coalescer
            .accept(fresh, std::time::Instant::now());
        if ready
            .iter()
            .any(|event| matches!(event, EngineEvent::Info { .. }))
        {
            self.perf_tracker.record_engine_info();
        }
        for event in ready {
            self.route_engine_event(event);
        }
    }

    /// Send an event to the screen that owns its engine role. Opponent events
    /// always belong to the live game, even when another route is showing, so
    /// a reply that lands while browsing is never lost. Coach events belong to
    /// whichever screen currently owns the coach engine.
    fn route_engine_event(&mut self, event: EngineEvent) {
        match event.role() {
            EngineRole::Opponent => push_engine_event(&mut self.live_events, event),
            EngineRole::Coach => match self.route {
                Route::LiveGame | Route::LiveGameWood => {
                    push_engine_event(&mut self.live_events, event)
                }
                Route::GameReview => push_engine_event(&mut self.review_events, event),
                _ if self.queue.phase == crate::review::queue::Phase::Running => {
                    push_engine_event(&mut self.queue_events, event)
                }
                _ => {}
            },
        }
    }

    /// Drain the import worker once per frame.
    ///
    /// The worker reports progress continuously and one final outcome. The
    /// screen draws from `app.sync_job`, so this only has to notice the end and
    /// say what happened — the games are already in the database by then.
    fn poll_sync(&mut self) {
        let Some(job) = self.sync_job.as_mut() else {
            return;
        };
        let Some(result) = job.pump() else {
            return;
        };
        let username = job.username.clone();
        // The worker has reported, so its thread has already returned; joining
        // it here costs nothing.
        self.sync_job = None;
        match result {
            Ok(outcome) => {
                // One line from the outcome itself, so the toast cannot drift
                // from what the run actually counted.
                let mut text = format!("{username}: {}", outcome.summary());
                if outcome.malformed > 0 {
                    text.push_str(&format!(", {} unreadable", outcome.malformed));
                }
                self.toast(text, false);
                // Separate so a partial import reads as a warning, not as the
                // same failure colour as the whole import dying.
                if let Some(warning) = outcome.warning {
                    self.toast(warning, true);
                }
            }
            Err(e) => self.toast(format!("Import from {username} failed: {e}"), true),
        }
    }

    pub fn take_editor_state(&mut self) -> crate::ui::screens::theme_editor::EditorState {
        self.editor.take().unwrap_or_default()
    }
    pub fn store_editor_state(&mut self, state: crate::ui::screens::theme_editor::EditorState) {
        self.editor = Some(state);
    }

    fn tick_toasts(&mut self) {        let now = std::time::Instant::now();
        self.toasts.retain(|(_, t, _)| now.duration_since(*t) < Duration::from_secs(4));
    }
}

impl App {
    /// One complete UI frame. Shared by the native eframe loop and the headless
    /// performance harness so both measure the same code path.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let frame_start = std::time::Instant::now();
        self.perf_tracker.begin_frame();
        let ctx = ui.ctx().clone();
        self.tick_toasts();
        self.themes.apply(&ctx);
        self.poll_engine();
        self.poll_sync();
        self.pump_queue();

        // Developer screenshot pass: renders each route, saves it, then quits.
        if let Some(mut shotter) = self.shot.take() {
            let done = shotter.step(self, &ctx);
            let dir = shotter.dir().to_path_buf();
            self.shot = Some(shotter);
            if done {
                tracing::info!("screenshots written to {}", dir.display());
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }

        shell::draw(self, ui);
        self.perf_tracker.end_frame(&ctx, frame_start);
        if self.show_perf_overlay {
            crate::perf::draw_overlay(&ctx, &mut self.perf_tracker);
        }

        // A running clock and a pending search both need a steady frame rate:
        // a flag must fall on time and a reply must land as soon as it arrives.
        let live_busy = self.live.as_ref().is_some_and(|s| {
            !s.finished()
                && (!s.clock.is_untimed() || s.thinking || s.coach.is_waiting() || s.coach.analysing)
        });
        // Repaint policy: only animate when something is actually moving. The
        // footer clock and toasts request their own repaints.
        if live_busy || self.sync_job.is_some() || self.queue.phase.is_active() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if self.toasts.is_empty() && self.perf.repaint_on_demand {
            ctx.request_repaint_after(Duration::from_millis(1000));
        } else {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        if self.show_perf_overlay {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Err(e) = self.db.set_setting(self.active_profile, "profile.active", &self.active_profile.to_string()) {
            warn!("persist active profile on exit: {e}");
        }
        info!("shutting down");
    }
}

fn route_key(r: Route) -> &'static str {
    match r {
        Route::Home => "home",
        Route::BotLadder => "bots",
        Route::LiveGame => "live",
        Route::GameReview => "review",
        Route::Accounts => "accounts",
        Route::Insights => "insights",
        Route::Puzzles => "puzzles",
        Route::BotBuilder => "builder",
        Route::Training => "training",
        Route::Settings => "settings",
        Route::LiveGameWood => "live-wood",
        Route::ThemeEditor => "theme",
        Route::LearnHome => "learn",
        Route::PathwayMap => "pathway",
        Route::CourseCreator => "course-create",
        Route::LessonPlayer => "lesson",
        Route::Calibration => "calibration",
        Route::ReviewQueue => "queue",
        Route::GameCatalog => "catalog",
    }
}

fn route_from_key(k: &str) -> Option<Route> {
    Route::SUPPLIED
        .iter()
        .chain(Route::ADDITIONAL.iter())
        .copied()
        .find(|r| route_key(*r) == k)
}

/// Read an imported piece set from the profile's blobs. A set that no longer
/// validates is ignored, so a corrupt row can never break the board.
fn load_piece_set(db: &Db, profile: i64) -> Option<crate::assets::pieces::PieceSources> {
    let bytes = db.get_bytes(profile, "pieces.custom").ok().flatten()?;
    let sources: crate::assets::pieces::PieceSources = serde_json::from_slice(&bytes).ok()?;
    match crate::assets::pieces::validate_sources(&sources) {
        Ok(()) => Some(sources),
        Err(e) => {
            warn!("stored piece set ignored: {e}");
            None
        }
    }
}

fn load_themes(db: &Db, profile: i64) -> ThemeStore {
    let mut store = ThemeStore::new();
    // User themes live in blob settings so they travel with the profile.
    if let Ok(Some(bytes)) = db.get_bytes(profile, "theme.custom") {
        if let Ok(themes) = serde_json::from_slice::<Vec<crate::theme::Theme>>(&bytes) {
            for t in themes {
                if t.validate().is_ok() && !t.builtin {
                    store.themes.push(t);
                }
            }
        }
    }
    if let Ok(Some(idx)) = db.get_setting(profile, "theme.active_index") {
        if let Ok(i) = idx.parse::<usize>() {
            store.set_active(i);
        }
    }
    store
}

pub fn persist_theme(db: &Db, profile: i64, store: &ThemeStore) {
    let custom: Vec<_> = store.themes.iter().filter(|t| !t.builtin).cloned().collect();
    if let Ok(bytes) = serde_json::to_vec(&custom) {
        let _ = db.set_bytes(profile, "theme.custom", &bytes);
    }
    let _ = db.set_setting(profile, "theme.active_index", &store.active.to_string());
}

/// Launch the engine threads for a performance configuration and describe the
/// binary before the handshake completes. The handshake replaces the label
/// with the engine's real identification.
fn push_engine_event(buffer: &mut Vec<EngineEvent>, event: EngineEvent) {
    buffer.push(event);
    // Do not let a screen that is not drawing accumulate history forever; the
    // newest events (including the final BestMove) survive the trim.
    const LIMIT: usize = 128;
    if buffer.len() > LIMIT {
        let drop = buffer.len() - LIMIT;
        buffer.drain(0..drop);
    }
}

fn start_engine(perf: &PerfConfig) -> (EngineManager, EngineStatus) {
    let binary = crate::engine::discover();
    let engine = EngineManager::start(binary.clone(), engine_mode(perf), engine_options(perf));
    (engine, describe_engine(binary))
}

fn engine_mode(perf: &PerfConfig) -> EngineMode {
    if perf.low_end_mode {
        EngineMode::Single
    } else {
        EngineMode::Split
    }
}

fn engine_options(perf: &PerfConfig) -> EngineOptions {
    EngineOptions::opponent(perf.hash_mb.max(32))
}

fn describe_engine(binary: Option<crate::engine::EngineBinary>) -> EngineStatus {
    let status = match binary {
        Some(b) => EngineStatus::Found {
            path: b.path.display().to_string(),
            label: if b.bundled {
                "Stockfish (bundled, starting…)".into()
            } else {
                "Stockfish (system, starting…)".into()
            },
        },
        None => EngineStatus::NotFound(
            "No Stockfish binary found. Place one in the engine folder or install the system package."
                .into(),
        ),
    };
    status
}

#[cfg(test)]
mod routing_tests {
    use super::*;
    use crate::engine::{Score, SearchInfo};

    fn info(role: EngineRole, id: u64) -> EngineEvent {
        EngineEvent::Info {
            role,
            id,
            info: SearchInfo {
                depth: 1,
                seldepth: 1,
                multipv: 1,
                score: Some(Score::Cp(10)),
                pv: vec!["e2e4".into()],
                nodes: 0,
                nps: 0,
                time_ms: 0,
                hashfull: 0,
                tbhits: 0,
                is_bound: false,
            },
        }
    }

    fn bestmove(role: EngineRole, id: u64) -> EngineEvent {
        EngineEvent::BestMove {
            role,
            id,
            mv: "e2e4".into(),
            ponder: None,
        }
    }

    #[test]
    fn opponent_events_wait_for_the_live_screen_while_away() {
        let mut app = test_support::test_app();
        app.route = Route::GameCatalog;
        app.route_engine_event(bestmove(EngineRole::Opponent, 9));
        assert_eq!(app.live_events.len(), 1);
        assert!(app.review_events.is_empty());
        assert!(app.queue_events.is_empty());
    }

    #[test]
    fn coach_events_go_to_the_route_that_owns_them() {
        let mut app = test_support::test_app();
        app.route = Route::GameReview;
        app.route_engine_event(info(EngineRole::Coach, 3));
        assert_eq!(app.review_events.len(), 1);
        assert!(app.live_events.is_empty());

        app.route = Route::LiveGame;
        app.route_engine_event(bestmove(EngineRole::Coach, 4));
        assert_eq!(app.live_events.len(), 1);
        assert_eq!(app.review_events.len(), 1, "review keeps its own event");
    }

    #[test]
    fn coach_events_with_no_owner_do_not_pile_up() {
        let mut app = test_support::test_app();
        app.route = Route::Home;
        app.route_engine_event(bestmove(EngineRole::Coach, 5));
        assert!(app.live_events.is_empty());
        assert!(app.review_events.is_empty());
        assert!(app.queue_events.is_empty());
    }

    #[test]
    fn engine_event_buffers_keep_the_newest_events() {
        let mut app = test_support::test_app();
        app.route = Route::GameCatalog;
        for id in 0..140 {
            app.route_engine_event(bestmove(EngineRole::Opponent, id));
        }
        assert_eq!(app.live_events.len(), 128);
        let last = app.live_events.last().unwrap();
        assert!(matches!(last, EngineEvent::BestMove { id: 139, .. }));
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    /// A headless app backed by an in-memory database and no engine threads.
    pub fn test_app() -> App {
        let db = Db::open_in_memory().expect("in-memory db");
        let profile = db.create_profile("Tester", "Knight").unwrap_or(1);
        let profiles = db.profiles().unwrap_or_default();
        App {
            db,
            profiles,
            active_profile: profile,
            profile_menu_open: false,
            new_profile_name: String::new(),
            rename_buffer: String::new(),
            rename_seeded: false,
            delete_confirm: None,
            route: Route::Home,
            themes: ThemeStore::new(),
            perf: PerfConfig::default(),
            bot_think_delay: crate::engine::ThinkDelay::default(),
            monitor: Monitor::start(),
            engine_status: EngineStatus::NotFound("test".into()),
            engine: EngineManager::start(
                None,
                EngineMode::Single,
                EngineOptions::coach(64, 1),
            ),
            live_events: Vec::new(),
            review_events: Vec::new(),
            queue_events: Vec::new(),
            engine_event_coalescer: crate::app::events::EngineEventCoalescer::new(),
            live: None,
            review: None,
            opponent: None,
            calibration: None,
            builder: None,
            setup: None,
            board_skin: BoardSkin::Theme,
            sound: SoundPlayer::new(SoundConfig::default()),
            pieces_custom: None,
            pieces_revision: 0,
            accounts_ui: AccountsUi::default(),
            catalog_ui: CatalogUi::default(),
            queue: crate::review::queue::QueueRunner::new(false, 0),
            sync_job: None,
            db_path: PathBuf::from(":memory:"),
            toasts: Vec::new(),
            show_shortcuts: false,
            show_route_index: false,
            show_perf_overlay: false,
            perf_tracker: crate::perf::Tracker::new(),
            key_repeat: crate::shortcuts::RepeatState::default(),
            wheel_accum: 0.0,
            editor: None,
            shot: None,
        }
    }
}
