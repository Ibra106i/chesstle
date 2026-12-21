//! Application state, navigation and startup wiring.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use tracing::{info, warn};

use crate::assets::fonts;
use crate::data::{Db, Profile};
use crate::engine::{
    EngineEvent, EngineManager, EngineMode, EngineOptions, EngineRole, StrengthPlan,
};
use crate::import::worker::SyncJob;
use crate::perf::Monitor;
use crate::session::{ColourChoice, Handicap, TimeControl};
use crate::sound::{SoundConfig, SoundPlayer};
use crate::theme::Theme;
use crate::ui::screens::accounts::AccountsUi;
use crate::ui::screens::catalog::CatalogUi;
use crate::ui::screens::live_game::{GameMode, LiveGameState, LiveStart};

pub mod auth;
pub mod data;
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
        crate::ui_thread_guard!("GameSetup::save (settings and JSON)");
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

/// File recording the selected profile UUID so the welcome screen is shown
/// whenever no profile has been chosen yet.
fn active_profile_path() -> PathBuf {
    data_dir().join("active-profile")
}

fn read_active_profile(profiles: &[Profile]) -> i64 {
    if profiles.is_empty() {
        return 0;
    }
    if let Ok(uuid) = std::fs::read_to_string(active_profile_path()) {
        let uuid = uuid.trim();
        if let Some(p) = profiles.iter().find(|p| p.uuid == uuid) {
            return p.id;
        }
    }
    // Screenshot/capture harnesses drive existing screens; they still need a
    // selected profile rather than the first-run welcome.
    if std::env::var_os("CT_SHOT_DIR").is_some() || std::env::var_os("CT_CAPTURE").is_some() {
        return profiles.first().map(|p| p.id).unwrap_or(0);
    }
    0
}

/// Everything the setup sheet needs to start a game, and the last choices
/// made. Kept on the app so the sheet survives a route change and the same
/// preferences are offered next time.
#[derive(Clone, Debug)]
pub struct GameSetup {
    /// Bot game (no live review) or coach game (live review on).
    pub mode: GameMode,
    /// Hints for this game only; always off by default and never persisted.
    pub allow_hints: bool,
    /// `None` is the full-strength engine.
    pub bot: Option<crate::data::ladder::Bot>,
    pub colour: ColourChoice,
    pub control: usize,
    /// A non-preset control loaded from settings (for example the Home
    /// minute chips), used instead of the selected preset until the player
    /// picks a preset.
    pub custom_control: Option<TimeControl>,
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
        Self::load_for(db, profile, bot, GameMode::Bot)
    }

    /// Load the setup sheet with a specific game mode selected.
    pub fn load_for(
        db: &Db,
        profile: i64,
        bot: Option<crate::data::ladder::Bot>,
        mode: GameMode,
    ) -> Self {
        crate::ui_thread_guard!("GameSetup::load (settings and JSON)");
        let get = |key: &str| db.get_setting(profile, key).ok().flatten();
        let colour = get("game.colour")
            .and_then(|v| ColourChoice::from_key(&v))
            .unwrap_or(ColourChoice::White);
        let loaded_control = get("game.control").and_then(|v| TimeControl::from_key(&v));
        let (control, custom_control) = match loaded_control {
            Some(c) => match TimeControl::PRESETS
                .iter()
                .position(|(_, preset)| *preset == c)
            {
                Some(index) => (index, None),
                None => (0, Some(c)),
            },
            None => (0, None),
        };
        let handicap: Handicap = get("game.handicap")
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        Self {
            mode,
            allow_hints: false,
            bot,
            colour,
            control,
            custom_control,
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
        if let Some(bot) = &self.bot {
            let _ = db.set_setting(profile, "game.last_bot", &bot.id.to_string());
        }
    }

    pub fn control(&self) -> TimeControl {
        if let Some(custom) = self.custom_control {
            return custom;
        }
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

/// Per-profile state loaded off the interface thread during a switch.
pub struct ProfileSwitchData {
    pub locale: crate::locale::Locale,
    pub theme: crate::theme::ThemeKind,
    pub perf: PerfConfig,
    pub bot_think_delay: crate::engine::ThinkDelay,
    pub sound: crate::sound::SoundConfig,
    pub board_id: String,
    pub piece_id: String,
    pub pieces_custom: Option<crate::assets::pieces::PieceSources>,
    pub pieces_use_imported: bool,
    pub binary: Option<crate::engine::EngineBinary>,
}

/// Outcome of an off-thread profile switch or profile management action.
pub enum ProfileEvent {
    Switched {
        id: i64,
        name: String,
        data: ProfileSwitchData,
    },
    Created {
        id: i64,
        name: String,
        profiles: Vec<Profile>,
        data: ProfileSwitchData,
    },
    Renamed {
        name: String,
        profiles: Vec<Profile>,
    },
    Deleted {
        profiles: Vec<Profile>,
        next: Option<(i64, Option<ProfileSwitchData>)>,
    },
}

/// Outcome of one off-thread queue step.
enum QueueJobDone {
    Persisted(crate::review::queue::FinishedPass),
    Failed(String),
    Loaded(crate::review::queue::LoadNext),
}

enum PollQueue {
    None,
    Waiting,
    Applied,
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
    /// First-run welcome state.
    pub welcome: crate::ui::screens::welcome::WelcomeUi,
    /// Optional account sign-in state.
    pub auth: crate::auth::AuthState,
    /// Startup database recovery overlay.
    pub recovery: crate::ui::screens::recovery::RecoveryUi,
    /// Settings > Data state (export, import, delete confirmation).
    pub data: crate::app::data::DataUi,
    /// Install-level release state: privacy choices, crash report, update check.
    pub release: crate::legal::ReleaseState,

    pub route: Route,
    /// Interface locale: British or American English spelling.
    pub locale: crate::locale::Locale,
    /// The active interface theme (Graphite or Walnut).
    pub theme: Theme,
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
    /// The bot whose details are open in the ladder side panel. A custom bot
    /// belongs to one profile, so this resets on a profile switch.
    pub ladder_selected: Option<i64>,
    /// The new-game sheet, when it is open.
    pub setup: Option<GameSetup>,
    /// Real audio output through the system player.
    pub sound: SoundPlayer,
    /// An imported piece set, or `None` for the embedded Cburnett artwork.
    pub pieces_custom: Option<crate::assets::pieces::PieceSources>,
    /// Whether the imported set is active instead of the bundled Cburnett set.
    pub pieces_use_imported: bool,
    /// Bumped whenever `pieces_custom` changes, so a cached board re-renders.
    pub pieces_revision: u64,
    /// Selected board: `mono` for the theme squares, or a Lichess board id.
    pub board_id: String,
    /// Selected piece set: `cburnett` for the bundled/imported artwork, or a
    /// Lichess piece set id.
    pub piece_id: String,

    /// Accounts & Import screen state: typing, filters and the unlink confirm.
    /// Kept on the app so a route change does not lose what was typed.
    pub accounts_ui: AccountsUi,
    /// Game Catalog screen state: loaded rows, filters, selection, favourites
    /// and the cached final positions of visible games.
    pub catalog_ui: CatalogUi,
    /// The background review queue. It lives here, not on its screen, so a
    /// batch keeps running while the player browses elsewhere.
    pub queue: crate::review::queue::QueueRunner,
    /// Queue database/parse step in flight. One at a time so the runner state
    /// and its persisted rows never overtake each other.
    queue_job: Option<crate::jobs::Job<Result<(u64, QueueJobDone), String>>>,
    /// Ordered single-thread worker for the queue's database steps, so a stop
    /// and the step it raced always land in the order the player asked for.
    queue_io: crate::jobs::WorkerPool,
    /// Bumped when a batch is stopped or the profile changes; results from an
    /// older epoch are discarded.
    queue_epoch: u64,
    /// The running import, if any. One at a time, so a second account cannot
    /// compete with the first for bandwidth or for the database.
    pub sync_job: Option<SyncJob>,
    /// Review Queue screen state: cached filters and the one blocking command
    /// in flight (start, stop, enqueue, clear, remove).
    pub queue_ui: crate::ui::screens::queue::QueueUi,
    /// Insights screen state: filters, cached snapshot and background read.
    pub insights: crate::ui::screens::insights::InsightsUi,
    /// Prepared mistake-practice request handed to the Puzzles screen (F31).
    pub mistake_request: Option<crate::data::analytics::MistakePracticeRequest>,
    /// Background F51/F52/F55 re-profile job.
    pub recompute_job:
        Option<crate::jobs::Job<Result<crate::data::pathway::RecomputeOutcome, String>>>,
    /// A forced re-profile asked for while one was already running.
    recompute_force_pending: bool,
    /// Bumped whenever the profile snapshot or pathway graph changes.
    pub pathway_revision: u64,
    /// Puzzles screen state (F32/F54).
    pub puzzles_ui: crate::ui::screens::puzzles::PuzzlesUi,
    /// F35 Vision Trainer state (Training > Vision).
    pub vision_ui: crate::ui::screens::vision::VisionUi,
    /// Pathway Map screen state (F53).
    pub pathway_ui: crate::ui::screens::pathway::PathwayUi,
    /// One-time import of the bundled offline puzzle pack.
    pub puzzle_import_job: Option<crate::ui::screens::puzzles::PuzzleImportJob>,
    /// Whether the pack check has been started for this profile.
    puzzle_pack_started: bool,
    /// Opening and endgame training screen state, built on first visit.
    pub training: Option<crate::ui::screens::training::TrainingUi>,
    /// Coach engine events routed to the training screen while it is shown.
    pub training_events: Vec<EngineEvent>,
    /// Learn hub state: installed courses, due reviews and import status.
    pub learn_ui: crate::ui::screens::learn::LearnUi,
    /// Lesson Player state while a lesson is open.
    pub lesson_player: Option<crate::ui::screens::lesson::LessonPlayerUi>,
    /// Course Creator state while the creator is open.
    pub creator: Option<crate::ui::screens::creator::CreatorUi>,
    /// Coach events belonging to the Lesson Player.
    pub lesson_events: Vec<EngineEvent>,
    /// Coach events belonging to the Course Creator.
    pub creator_events: Vec<EngineEvent>,
    /// Syzygy tablebase manager state (Settings > Endgames).
    pub syzygy: crate::learn::syzygy::SyzygyUi,
    /// Stockfish update state (Settings > Engine).
    pub engine_update: crate::engine::update::EngineUpdateUi,
    /// Endgame drill state (Training > Endgames).
    pub endgames: crate::ui::screens::training::EndgamesUi,
    /// Today plan state on the Home dashboard.
    pub today_ui: crate::ui::screens::home::TodayUi,
    /// The database file, so the sync worker can open its own connection.
    pub db_path: PathBuf,
    /// Interface context, used by worker completions to request a repaint.
    pub ctx: egui::Context,
    /// Background worker pool for blocking screen operations.
    pub io: crate::jobs::WorkerPool,
    /// Settings screen's piece-set import/reset job and its loading label.
    pub settings_job:
        Option<crate::jobs::Job<Result<crate::ui::screens::settings::SettingsOutcome, String>>>,
    pub settings_busy: Option<&'static str>,
    /// Ordered single-thread worker for fire-and-forget setting/theme writes.
    pub writer: crate::jobs::WorkerPool,
    /// Pending new-game setup load, and whether the sheet is loading it.
    pub setup_job: Option<crate::jobs::Job<Result<GameSetup, String>>>,
    pub setup_loading: bool,
    /// Pending profile switch/create/rename/delete work.
    pub profile_job: Option<crate::jobs::Job<Result<ProfileEvent, String>>>,
    pub profile_busy: bool,
    /// Pending account link work (DB writes + credential store).
    pub auth_link_job: Option<crate::jobs::Job<Result<crate::app::auth::LinkDone, String>>>,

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
    pub(crate) shot: Option<shot::Shotter>,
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
        crate::assets::icons::prewarm(egui_ctx);
        crate::legal::credits::prewarm();
        let db_path = data_dir().join("chess-trainer.sqlite");
        info!("database at {}", db_path.display());
        let (mut db, recovery) = crate::app::data::open_startup_db(&db_path)?;
        if recovery.issue.is_none()
            && std::env::var_os("CT_SHOT_DIR").is_some()
            && let Err(e) = crate::data::prepare_harness(&mut db)
        {
            warn!("could not prepare screenshot profile: {e}");
        }

        let profiles = db.profiles()?;
        let active_profile = read_active_profile(&profiles);

        let saved = db.get_setting(active_profile, "ui.route").ok().flatten();
        let route = saved
            .and_then(|r| route_from_key(&r))
            .unwrap_or(Route::Home);

        // Seed the shipped ladder and its provisional rating map. Both are
        // idempotent: calibrated rows and edited bots are left alone.
        if let Err(e) = db.seed_rating_map().and_then(|_| db.seed_builtin_bots()) {
            warn!("could not seed the bot ladder: {e}");
        }

        let locale = crate::locale::load(&db, active_profile);
        let theme = load_theme(&db, active_profile);
        let perf = PerfConfig::from_settings(&db, active_profile);
        let bot_think_delay = load_think_delay(&db, active_profile);
        let sound = SoundPlayer::new(SoundConfig::load(&db, active_profile));
        let pieces_custom = load_piece_set(&db, active_profile);
        let pieces_use_imported = db
            .get_setting(active_profile, "pieces.use_imported")
            .ok()
            .flatten()
            .map(|v| v != "0")
            .unwrap_or(pieces_custom.is_some());
        let (board_id, piece_id) = load_appearance(&db, active_profile);
        let (engine, engine_status) = start_engine(&perf, egui_ctx);
        let queue = crate::review::queue::QueueRunner::new(perf.low_end_mode, perf.depth_cap);

        // Install-level release preferences and any crash report from the
        // previous run live beside the database. Screenshot runs ignore both
        // so captures stay deterministic.
        let release_prefs_path = crate::legal::prefs::InstallPrefs::path_for(&db_path);
        let release_prefs = release_prefs_path
            .as_deref()
            .map(crate::legal::prefs::InstallPrefs::load)
            .unwrap_or_default();
        let pending_crash = if std::env::var_os("CT_SHOT_DIR").is_some() {
            None
        } else {
            crate::legal::crash::load_pending_crash(
                &data_dir().join(crate::legal::crash::CRASH_FILE_NAME),
            )
        };
        let release =
            crate::legal::ReleaseState::new(release_prefs, release_prefs_path, pending_crash);

        let app = Self {
            db,
            profiles,
            active_profile,
            profile_menu_open: false,
            new_profile_name: String::new(),
            rename_buffer: String::new(),
            rename_seeded: false,
            delete_confirm: None,
            welcome: crate::ui::screens::welcome::WelcomeUi::default(),
            auth: crate::auth::AuthState::default(),
            recovery,
            data: crate::app::data::DataUi::default(),
            release,
            route,
            locale,
            theme,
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
            ladder_selected: None,
            setup: None,
            sound,
            pieces_custom,
            pieces_use_imported,
            pieces_revision: 0,
            board_id,
            piece_id,
            accounts_ui: AccountsUi::default(),
            catalog_ui: CatalogUi::default(),
            queue,
            queue_job: None,
            queue_io: crate::jobs::WorkerPool::single(),
            queue_epoch: 0,
            queue_ui: crate::ui::screens::queue::QueueUi::default(),
            insights: crate::ui::screens::insights::InsightsUi::default(),
            mistake_request: None,
            recompute_job: None,
            recompute_force_pending: false,
            pathway_revision: 0,
            puzzles_ui: crate::ui::screens::puzzles::PuzzlesUi::default(),
            vision_ui: crate::ui::screens::vision::VisionUi::default(),
            pathway_ui: crate::ui::screens::pathway::PathwayUi::default(),
            puzzle_import_job: None,
            puzzle_pack_started: false,
            training: None,
            training_events: Vec::new(),
            learn_ui: crate::ui::screens::learn::LearnUi::default(),
            lesson_player: None,
            creator: None,
            lesson_events: Vec::new(),
            creator_events: Vec::new(),
            syzygy: crate::learn::syzygy::SyzygyUi::default(),
            engine_update: crate::engine::update::EngineUpdateUi::default(),
            endgames: crate::ui::screens::training::EndgamesUi::default(),
            today_ui: crate::ui::screens::home::TodayUi::default(),
            sync_job: None,
            db_path: db_path.clone(),
            ctx: egui_ctx.clone(),
            io: crate::jobs::WorkerPool::new(),
            settings_job: None,
            settings_busy: None,
            writer: crate::jobs::WorkerPool::single(),
            setup_job: None,
            setup_loading: false,
            profile_job: None,
            profile_busy: false,
            auth_link_job: None,
            toasts: Vec::new(),
            show_shortcuts: false,
            show_route_index: false,
            show_perf_overlay: std::env::var("CT_PERF_OVERLAY").is_ok_and(|v| v == "1"),
            perf_tracker: crate::perf::Tracker::new(),
            key_repeat: crate::shortcuts::RepeatState::default(),
            wheel_accum: 0.0,
            shot: shot::Shotter::from_env(),
        };
        // A sync or a review that was mid-flight when the app last closed left
        // a row behind. Neither represents work still running: the sync is
        // closed as interrupted and the review row returns to pending, so the
        // queue offers the same game again rather than stranding it.
        if active_profile != 0 {
            if let Err(e) = app.db.close_stale_sync_runs(active_profile) {
                warn!("could not close interrupted sync runs: {e}");
            }
            if let Err(e) = app.db.reset_running_queue(active_profile) {
                warn!("could not reset an interrupted review queue: {e}");
            }
        }
        app.theme.apply(egui_ctx);
        Ok(app)
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Artwork sources for one piece-set id: a bundled Lichess set wins, then
    /// the profile's imported set, then `None` for bundled Cburnett. The
    /// selected set uses [`Self::piece_sources`]; Appearance previews resolve
    /// each candidate row through this same function.
    pub fn piece_sources_for(&self, piece_id: &str) -> Option<crate::assets::pieces::PieceSources> {
        if piece_id != crate::theme::APPEARANCE_DEFAULT_PIECE
            && let Some(sources) = crate::assets::lichess::piece_sources(piece_id)
        {
            return Some(sources);
        }
        if self.pieces_use_imported {
            self.pieces_custom.clone()
        } else {
            None
        }
    }

    /// Artwork sources for board widgets: imported when selected and present,
    /// otherwise `None` so the bundled Cburnett set is used.
    pub fn piece_sources(&self) -> Option<crate::assets::pieces::PieceSources> {
        self.piece_sources_for(&self.piece_id)
    }

    /// The base theme with one board id's square colours applied. Every board
    /// and preview resolves its colours through here.
    pub fn board_theme_for(&self, board_id: &str) -> Theme {
        let mut theme = self.theme.clone();
        if let Some((light, dark)) = crate::assets::lichess::board_colors(board_id) {
            theme.board_light = light;
            theme.board_dark = dark;
        }
        theme
    }

    /// The theme with the selected Lichess board colours applied. The base
    /// theme is untouched; only the board receives the override.
    pub fn board_theme(&self) -> Theme {
        self.board_theme_for(&self.board_id)
    }

    /// Select a board (mono or a Lichess board id), apply it live and persist.
    pub fn set_appearance_board(&mut self, id: &str) {
        if self.board_id == id {
            return;
        }
        if id != crate::theme::APPEARANCE_DEFAULT_BOARD
            && crate::assets::lichess::board_set(id).is_none()
        {
            return;
        }
        self.board_id = id.to_string();
        let profile = self.active_profile;
        self.persist_setting(profile, "appearance.board", id.to_string());
    }

    /// Select a piece set, apply it live and persist. Changing sets bumps the
    /// revision so the board drops its rasterised textures.
    pub fn set_appearance_piece(&mut self, id: &str) {
        if self.piece_id == id {
            return;
        }
        if id != crate::theme::APPEARANCE_DEFAULT_PIECE
            && crate::assets::lichess::piece_set(id).is_none()
        {
            return;
        }
        self.piece_id = id.to_string();
        self.pieces_revision = self.pieces_revision.wrapping_add(1);
        let profile = self.active_profile;
        self.persist_setting(profile, "appearance.piece", id.to_string());
    }

    /// Select an interface theme, apply it everywhere at once and persist it
    /// per profile.
    pub fn set_theme_kind(&mut self, kind: crate::theme::ThemeKind, ctx: &egui::Context) {
        if self.theme.kind == kind {
            return;
        }
        self.theme = kind.theme();
        self.theme.apply(ctx);
        let profile = self.active_profile;
        self.persist_setting(profile, "appearance.theme", kind.key().to_string());
        ctx.request_repaint();
    }

    pub fn active_profile(&self) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == self.active_profile)
    }

    fn persist_active_profile(&self, id: i64) {
        if self.db_path == std::path::Path::new(":memory:") {
            return;
        }
        if let Some(profile) = self.profiles.iter().find(|p| p.id == id) {
            let path = active_profile_path();
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = std::fs::write(&path, &profile.uuid) {
                warn!("could not persist active profile: {e}");
            }
        }
    }

    /// Stop the engine before a background install or rollback replaces the
    /// binary on disk. `reload_engine_from_disk` starts it again afterwards.
    pub(crate) fn stop_engine_for_update(&mut self) {
        self.engine.shutdown();
        self.engine_status =
            EngineStatus::NotFound("Engine paused while updating the Stockfish binary.".into());
    }

    /// Rediscover and start the engine, used after an update or rollback.
    pub(crate) fn reload_engine_from_disk(&mut self) {
        let binary = crate::engine::discover();
        self.engine.restart(
            binary.clone(),
            engine_mode(&self.perf),
            engine_options(&self.perf),
        );
        self.engine_status = describe_engine(binary);
    }

    /// Run blocking database work off the interface thread and return a typed
    /// job. The in-memory test database runs the same closure synchronously
    /// with the UI-thread guard suspended, preserving existing test timing.
    pub fn db_job<T, F>(&mut self, work: F) -> crate::jobs::Job<Result<T, String>>
    where
        T: Send + 'static,
        F: FnOnce(&mut Db) -> Result<T, String> + Send + 'static,
    {
        if self.db_path == std::path::Path::new(":memory:") {
            let _suspend = crate::ui_thread::suspend_ui_thread();
            return crate::jobs::Job::ready(work(&mut self.db));
        }
        let path = self.db_path.clone();
        let ctx = self.ctx.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.io.spawn(move || {
            let result = match Db::open(&path) {
                Ok(mut db) => work(&mut db),
                Err(e) => Err(format!("could not open the database: {e}")),
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        crate::jobs::Job::pending(rx)
    }

    /// Like [`App::db_job`], but on the queue's own ordered worker so queue
    /// commands and steps execute in the order they were issued.
    pub fn queue_db_job<T, F>(&mut self, work: F) -> crate::jobs::Job<Result<T, String>>
    where
        T: Send + 'static,
        F: FnOnce(&mut Db) -> Result<T, String> + Send + 'static,
    {
        if self.db_path == std::path::Path::new(":memory:") {
            let _suspend = crate::ui_thread::suspend_ui_thread();
            return crate::jobs::Job::ready(work(&mut self.db));
        }
        let path = self.db_path.clone();
        let ctx = self.ctx.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.queue_io.spawn(move || {
            let result = match Db::open(&path) {
                Ok(mut db) => work(&mut db),
                Err(e) => Err(format!("could not open the database: {e}")),
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        crate::jobs::Job::pending(rx)
    }

    /// Invalidate any queue step still on its worker (used when stopping the
    /// batch or switching profiles).
    pub fn queue_reset_epoch(&mut self) {
        self.queue_epoch = self.queue_epoch.wrapping_add(1);
        self.queue_job = None;
    }

    /// Run file/parse/image work off the interface thread with a typed result
    /// channel. In-memory test apps run the closure synchronously.
    pub fn io_job<T, F>(&mut self, work: F) -> crate::jobs::Job<T>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        if self.db_path == std::path::Path::new(":memory:") {
            let _suspend = crate::ui_thread::suspend_ui_thread();
            return crate::jobs::Job::ready(work());
        }
        let ctx = self.ctx.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.io.spawn(move || {
            let value = work();
            let _ = tx.send(value);
            ctx.request_repaint();
        });
        crate::jobs::Job::pending(rx)
    }

    /// Run a fire-and-forget database write on a single ordered background
    /// worker. In-memory test apps execute it synchronously so existing tests
    /// observe the write immediately.
    pub fn spawn_db_bg<F>(&mut self, work: F)
    where
        F: FnOnce(&mut Db) + Send + 'static,
    {
        if self.db_path == std::path::Path::new(":memory:") {
            let _suspend = crate::ui_thread::suspend_ui_thread();
            work(&mut self.db);
            return;
        }
        let path = self.db_path.clone();
        let ctx = self.ctx.clone();
        self.writer.spawn(move || {
            match Db::open(&path) {
                Ok(mut db) => work(&mut db),
                Err(e) => warn!("background database write could not open: {e}"),
            }
            ctx.request_repaint();
        });
    }

    /// Persist one profile setting without blocking the interface thread.
    pub fn persist_setting(
        &mut self,
        profile: i64,
        key: &str,
        value: impl Into<String> + Send + 'static,
    ) {
        let key = key.to_string();
        let value = value.into();
        let log_key = key.clone();
        self.spawn_db_bg(move |db| {
            if let Err(e) = db.set_setting(profile, &key, &value) {
                warn!("failed to persist {log_key}: {e}");
            }
        });
    }

    /// Persist the engine/performance choices without blocking the UI thread.
    pub fn persist_perf(&mut self) {
        let profile = self.active_profile;
        let perf = self.perf.clone();
        self.spawn_db_bg(move |db| perf.save(db, profile));
    }

    /// Persist sound preferences without blocking the UI thread.
    pub fn persist_sound(&mut self, config: SoundConfig) {
        let profile = self.active_profile;
        self.spawn_db_bg(move |db| config.save(db, profile));
    }

    /// Pump the new-game setup load once per frame.
    pub fn pump_setup_job(&mut self) {
        let Some(job) = self.setup_job.as_mut() else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        self.setup_job = None;
        self.setup_loading = false;
        match result {
            Ok(setup) => self.setup = Some(setup),
            Err(e) => self.toast(format!("Could not load game setup: {e}"), true),
        }
    }

    /// Pump profile management/switch work once per frame.
    pub fn pump_profile_job(&mut self, ctx: &egui::Context) {
        let Some(job) = self.profile_job.as_mut() else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        self.profile_job = None;
        self.profile_busy = false;
        match result.and_then(|event| self.apply_profile_event(event, ctx)) {
            Ok(()) => {}
            Err(e) => self.toast(e, true),
        }
    }

    /// Pump the settings screen's background operation once per frame.
    pub fn pump_settings_job(&mut self) {
        let Some(job) = self.settings_job.as_mut() else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        self.settings_job = None;
        self.settings_busy = None;
        match result {
            Ok(crate::ui::screens::settings::SettingsOutcome::Imported { dir, sources }) => {
                self.pieces_custom = Some(sources);
                self.pieces_use_imported = true;
                let profile = self.active_profile;
                self.persist_setting(profile, "pieces.use_imported", "1");
                self.pieces_revision = self.pieces_revision.wrapping_add(1);
                self.toast(format!("Piece set imported from {}", dir.display()), false);
            }
            Ok(crate::ui::screens::settings::SettingsOutcome::Reset) => {
                self.pieces_custom = None;
                self.pieces_use_imported = false;
                let profile = self.active_profile;
                self.persist_setting(profile, "pieces.use_imported", "0");
                self.pieces_revision = self.pieces_revision.wrapping_add(1);
                self.toast("Piece set reset to the bundled Cburnett artwork", false);
            }
            Err(e) => self.toast(e, true),
        }
    }

    /// Open the setup sheet with a ladder bot chosen. The game itself starts
    /// only when the player presses Start, so colour and time control are real
    /// choices rather than defaults.
    pub fn play_bot(&mut self, bot: crate::data::ladder::Bot, ctx: &egui::Context) {
        self.open_game_setup(Some(bot), ctx);
    }

    pub fn open_game_setup(&mut self, bot: Option<crate::data::ladder::Bot>, ctx: &egui::Context) {
        self.open_game_setup_mode(bot, GameMode::Bot, ctx);
    }

    /// Open the setup sheet for a live coach game (live review on).
    pub fn open_coach_game_setup(&mut self, ctx: &egui::Context) {
        self.open_game_setup_mode(None, GameMode::Coach, ctx);
    }

    pub fn open_game_setup_mode(
        &mut self,
        bot: Option<crate::data::ladder::Bot>,
        mode: GameMode,
        ctx: &egui::Context,
    ) {
        let profile = self.active_profile;
        let mut job = self.db_job(move |db| Ok(GameSetup::load_for(db, profile, bot, mode)));
        if let Some(result) = job.poll() {
            match result {
                Ok(setup) => self.setup = Some(setup),
                Err(e) => self.toast(format!("Could not load game setup: {e}"), true),
            }
        } else {
            self.setup = None;
            self.setup_loading = true;
            self.setup_job = Some(job);
        }
        ctx.request_repaint();
    }

    /// Start the game described by the open setup sheet.
    pub fn start_setup_game(&mut self, ctx: &egui::Context) {
        let Some(setup) = self.setup.take() else {
            return;
        };
        let profile = self.active_profile;
        let to_save = setup.clone();
        self.spawn_db_bg(move |db| to_save.save(db, profile));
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
            mode: setup.mode,
            // Hints exist only in coach games; bot games never show them.
            allow_hints: setup.mode.live_review() && setup.allow_hints,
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
        self.sound.play(crate::sound::SoundKind::GameStart);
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
        self.toasts
            .push((msg.into(), std::time::Instant::now(), error));
    }

    /// Drive the background review queue.
    ///
    /// Ticked here rather than from its screen so a batch keeps working while
    /// the player browses. Two screens own the coach engine (the live game and
    /// the game review), and the queue yields to both instead of competing for
    /// the same process, because two searches on one engine would corrupt each
    /// other's results.
    fn pump_queue(&mut self) {
        use crate::review::pipeline::RunState;
        use crate::review::queue::{NextRequest, Phase, QueueAction};
        let _span = tracing::trace_span!("queue_pump").entered();
        #[cfg(feature = "capture-tool")]
        if crate::capture::is_active() && crate::capture::holds_queue() {
            self.queue_events.clear();
            return;
        }

        // Apply a finished worker step first, even if the batch was paused
        // while the worker was busy. A stopped batch or old profile discards
        // the result via the epoch.
        if matches!(self.poll_queue_job(), PollQueue::Applied) && self.queue.phase != Phase::Running
        {
            self.queue_events.clear();
            return;
        }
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

        let Some(info) = self.engine.engine_info().cloned() else {
            if let Some(error) = self.engine.last_error() {
                let message =
                    format!("The engine could not start, so the queue is waiting: {error}");
                self.queue.pause();
                self.queue.error = Some(message);
            }
            return;
        };

        // The in-memory test database cannot be shared with a worker
        // connection, so it keeps the synchronous driver (with the guard
        // suspended inside App::db_job/queue_db_job).
        if self.db_path == std::path::Path::new(":memory:") {
            let events = std::mem::take(&mut self.queue_events);
            let last_before = self.queue.last.clone();
            let action = self
                .queue
                .tick(&mut self.db, self.active_profile, Some(&info), &events);
            if self.queue.last != last_before {
                self.schedule_profile_recompute(false);
            }
            if let QueueAction::Analyze(request) = action {
                match self.engine.analyze(EngineRole::Coach, request) {
                    Some(id) => self.queue.began(id),
                    None => {
                        self.queue.pause();
                        self.queue.error = Some(
                            "The engine is not running, so the queue stopped. Check Settings, then resume."
                                .into(),
                        );
                    }
                }
            }
            return;
        }

        loop {
            match self.poll_queue_job() {
                PollQueue::Waiting => return,
                PollQueue::Applied => {}
                PollQueue::None => {}
            }
            if self.queue.phase != Phase::Running {
                self.queue_events.clear();
                return;
            }

            // Feed whatever the engine already said about the current game.
            // This is pure in-memory state; the database work below is what
            // goes to the worker.
            let events = std::mem::take(&mut self.queue_events);
            self.queue.feed_events(&events);

            // A finished pass is persisted and its row marked done.
            if self
                .queue
                .run
                .as_ref()
                .is_some_and(|run| run.state == RunState::Done && run.outcome.is_some())
            {
                let run = self.queue.run.take();
                let item = self.queue.current_item.take();
                self.queue.current_game = None;
                self.queue_events.clear();
                let Some(outcome) = run.and_then(|run| run.outcome) else {
                    continue;
                };
                let profile = self.active_profile;
                let epoch = self.queue_epoch;
                let job = self.queue_db_job(move |db| {
                    let done = crate::review::queue::persist_finished(db, profile, item, &outcome);
                    Ok((epoch, QueueJobDone::Persisted(done)))
                });
                self.queue_job = Some(job);
                continue;
            }

            // A failed pass is reported against its row and cleared.
            if let Some(run) = self
                .queue
                .run
                .as_ref()
                .filter(|run| matches!(run.state, RunState::Failed | RunState::Cancelled))
            {
                let reason = run
                    .error
                    .clone()
                    .unwrap_or_else(|| "the pass did not finish".into());
                self.queue.run = None;
                let item = self.queue.current_item.take();
                self.queue.current_game = None;
                self.queue_events.clear();
                let profile = self.active_profile;
                let epoch = self.queue_epoch;
                let row_reason = reason.clone();
                let job = self.queue_db_job(move |db| {
                    crate::review::queue::mark_row_failed(db, profile, item, &row_reason);
                    Ok((epoch, QueueJobDone::Failed(row_reason)))
                });
                self.queue_job = Some(job);
                continue;
            }

            // No current game: pick the next queued one (reads and PGN replay
            // happen on the worker).
            if self.queue.run.is_none() {
                let request = NextRequest {
                    profile: self.active_profile,
                    engine: info.clone(),
                    config: self.queue.config.clone(),
                    low_cpu: self.queue.low_cpu,
                    depth_cap: self.queue.depth_cap,
                    focus: self.queue.focus,
                    single: self.queue.single,
                };
                let epoch = self.queue_epoch;
                let job = self.queue_db_job(move |db| {
                    let loaded = crate::review::queue::load_next_game(db, &request);
                    Ok((epoch, QueueJobDone::Loaded(loaded)))
                });
                self.queue_job = Some(job);
                continue;
            }

            // Ask for the next search, unless one is outstanding.
            let Some(run) = self.queue.run.as_mut() else {
                return;
            };
            if run.is_waiting() {
                return;
            }
            run.settle_decided();
            if run.state == RunState::Done && run.outcome.is_some() {
                continue;
            }
            if matches!(run.state, RunState::Failed | RunState::Cancelled) {
                continue;
            }
            if let Some(request) = run.next_request() {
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
            return;
        }
    }

    /// Poll the queue's single in-flight worker step once.
    fn poll_queue_job(&mut self) -> PollQueue {
        let Some(job) = self.queue_job.as_mut() else {
            return PollQueue::None;
        };
        let Some(result) = job.poll() else {
            return PollQueue::Waiting;
        };
        self.queue_job = None;
        self.apply_queue_job(result);
        PollQueue::Applied
    }

    /// Apply one finished queue worker step to the runner. Stale-epoch results
    /// are dropped without touching the current batch.
    fn apply_queue_job(&mut self, result: Result<(u64, QueueJobDone), String>) {
        use crate::review::queue::{LoadNext, Phase};
        match result {
            Ok((epoch, _)) if epoch != self.queue_epoch => {}
            Ok((_, QueueJobDone::Persisted(done))) => {
                let reviewed = done.last.is_some();
                if let Some(last) = done.last {
                    self.queue.last = Some(last);
                }
                if let Some(error) = done.error {
                    self.queue.error = Some(error);
                }
                if reviewed {
                    self.schedule_profile_recompute(false);
                }
            }
            Ok((_, QueueJobDone::Failed(reason))) => {
                self.queue.error = Some(reason);
            }
            Ok((_, QueueJobDone::Loaded(loaded))) => match loaded {
                LoadNext::Started {
                    run,
                    item,
                    game,
                    skipped,
                    error,
                } => {
                    self.queue.cached_skips += skipped;
                    if let Some(error) = error {
                        self.queue.error = Some(error);
                    }
                    self.queue.focus = None;
                    self.queue.run = Some(*run);
                    self.queue.current_item = Some(item);
                    self.queue.current_game = Some(game);
                }
                LoadNext::Finished { skipped, error } => {
                    self.queue.cached_skips += skipped;
                    if let Some(error) = error {
                        self.queue.error = Some(error);
                    }
                    self.queue.focus = None;
                    self.queue.single = false;
                    self.queue.phase = Phase::Finished;
                }
                LoadNext::Idle { skipped, error } => {
                    self.queue.cached_skips += skipped;
                    if let Some(error) = error {
                        self.queue.error = Some(error);
                    }
                    self.queue.phase = Phase::Idle;
                }
                LoadNext::NoEngine { skipped, error } => {
                    self.queue.cached_skips += skipped;
                    if let Some(error) = error {
                        self.queue.error = Some(error);
                    }
                }
            },
            Err(e) => {
                self.queue.error = Some(e);
                self.queue.phase = Phase::Idle;
            }
        }
    }

    /// Pause the queue when another screen takes the coach engine.
    fn yield_engine_to(&mut self, route: Route) {
        let owns_coach = matches!(
            route,
            Route::LiveGame
                | Route::LiveGameWood
                | Route::GameReview
                | Route::Training
                | Route::LessonPlayer
                | Route::CourseCreator
        );
        if owns_coach && self.queue.pause() {
            self.engine.stop(EngineRole::Coach);
        }
    }

    pub fn navigate(&mut self, route: Route, ctx: &egui::Context) {
        // Coming back to Home re-reads the Today plan, because a lesson,
        // puzzle set or game review may have advanced an SRS schedule.
        if route != self.route && route == Route::Home {
            self.today_ui.invalidate();
        }
        // A review pass owns the coach engine. Leaving the screen releases it
        // rather than leaving a search running with nobody reading the result.
        if route != self.route
            && matches!(self.route, Route::GameReview | Route::ReviewQueue)
            && !matches!(route, Route::GameReview | Route::ReviewQueue)
            && let Some(mut screen) = self.review.take()
        {
            screen.leave(self);
            self.review = Some(screen);
        }
        // Leaving Training releases the coach engine and abandons any
        // in-flight trainer verdict; stored SRS progress is already saved.
        if route != Route::Training && self.route == Route::Training {
            self.engine.stop(EngineRole::Coach);
            self.training_events.clear();
            if let Some(training) = self.training.as_mut() {
                training.on_leave();
            }
        }
        if route != Route::LessonPlayer && self.route == Route::LessonPlayer {
            crate::ui::screens::lesson::on_leave(self);
            self.lesson_player = None;
        }
        if route != Route::CourseCreator && self.route == Route::CourseCreator {
            crate::ui::screens::creator::on_leave(self);
            self.creator = None;
        }
        // The catalog reloads when it is entered again, so a finished import
        // or a fresh review shows up without restarting the application. Its
        // filters and favourites stay as they were left.
        if route == Route::GameCatalog && self.route != Route::GameCatalog {
            self.catalog_ui.loaded = false;
        }
        // The review picker reloads on the way back in, so games imported or
        // reviewed elsewhere are visible without restarting.
        if route == Route::GameReview
            && self.route != Route::GameReview
            && let Some(screen) = self.review.as_mut()
        {
            screen.invalidate_games();
        }
        let changed = route != self.route;
        self.route = route;
        self.yield_engine_to(route);
        if changed {
            self.persist_setting(self.active_profile, "ui.route", route_key(route));
        }
        ctx.memory_mut(|m| m.request_focus(egui::Id::NULL));
    }

    /// Switch the active profile and reload everything that is per-profile.
    pub fn switch_profile(&mut self, id: i64, ctx: &egui::Context) {
        if id == self.active_profile || self.profile_busy {
            return;
        }
        let mut job = self.db_job(move |db| {
            let (name, data) = prepare_profile_switch(db, id)?;
            Ok(ProfileEvent::Switched { id, name, data })
        });
        if let Some(result) = job.poll() {
            match result.and_then(|e| self.apply_profile_event(e, ctx)) {
                Ok(()) => {}
                Err(e) => self.toast(e, true),
            }
        } else {
            self.profile_busy = true;
            self.profile_job = Some(job);
        }
    }

    /// Apply the loaded per-profile state after the worker finishes.
    fn apply_profile_switch(&mut self, id: i64, data: ProfileSwitchData, ctx: &egui::Context) {
        self.active_profile = id;
        self.locale = data.locale;
        self.theme = data.theme.theme();
        self.perf = data.perf;
        self.bot_think_delay = data.bot_think_delay;
        self.sound = SoundPlayer::new(data.sound);
        self.board_id = data.board_id;
        self.piece_id = data.piece_id;
        self.pieces_custom = data.pieces_custom;
        self.pieces_use_imported = data.pieces_use_imported;
        self.pieces_revision = self.pieces_revision.wrapping_add(1);
        self.theme.apply(ctx);
        let binary = data.binary;
        self.engine.restart(
            binary.clone(),
            engine_mode(&self.perf),
            engine_options(&self.perf),
        );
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
        self.ladder_selected = None;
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
        self.queue_ui = crate::ui::screens::queue::QueueUi::default();
        // Insights and any prepared mistake session belong to the old profile.
        self.insights = crate::ui::screens::insights::InsightsUi::default();
        self.mistake_request = None;
        // A re-profile in flight belongs to the old profile.
        self.recompute_job = None;
        self.recompute_force_pending = false;
        self.pathway_revision = self.pathway_revision.wrapping_add(1);
        // Puzzle attempts and any open puzzle session belong to the old profile.
        self.puzzles_ui = crate::ui::screens::puzzles::PuzzlesUi::default();
        self.vision_ui = crate::ui::screens::vision::VisionUi::default();
        self.pathway_ui = crate::ui::screens::pathway::PathwayUi::default();
        self.puzzle_import_job = None;
        self.puzzle_pack_started = false;
        // Repertoire progress and the builder draft belong to the old profile.
        self.training = None;
        self.training_events.clear();
        // Courses, progress, drafts and any open lesson belong to the old profile.
        self.learn_ui = crate::ui::screens::learn::LearnUi::default();
        self.lesson_player = None;
        self.creator = None;
        self.lesson_events.clear();
        self.creator_events.clear();
        self.syzygy = crate::learn::syzygy::SyzygyUi::default();
        self.endgames = crate::ui::screens::training::EndgamesUi::default();
        self.today_ui = crate::ui::screens::home::TodayUi::default();
        // A batch belongs to the profile that built it.
        self.engine.stop(EngineRole::Coach);
        self.queue_reset_epoch();
        self.queue =
            crate::review::queue::QueueRunner::new(self.perf.low_end_mode, self.perf.depth_cap);
        self.profile_menu_open = false;
        self.rename_seeded = false;
        self.delete_confirm = None;
        self.persist_active_profile(id);
        self.auth.expired_prompt = false;
        self.auth.last_refresh_check = None;
        ctx.request_repaint();
    }

    fn apply_profile_event(
        &mut self,
        event: ProfileEvent,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        match event {
            ProfileEvent::Switched { id, name, data } => {
                self.apply_profile_switch(id, data, ctx);
                self.toast(format!("Switched to {name}"), false);
            }
            ProfileEvent::Created {
                id,
                name,
                profiles,
                data,
            } => {
                self.profiles = profiles;
                self.new_profile_name.clear();
                self.profile_menu_open = false;
                self.apply_profile_switch(id, data, ctx);
                info!("created profile {name} (id {id})");
                self.toast(format!("Created profile {name}"), false);
            }
            ProfileEvent::Renamed { name, profiles } => {
                self.profiles = profiles;
                self.toast(format!("Renamed to {name}"), false);
            }
            ProfileEvent::Deleted { profiles, next } => {
                self.profiles = profiles;
                self.delete_confirm = None;
                if let Some((id, data)) = next
                    && let Some(data) = data
                {
                    let name = self
                        .profiles
                        .iter()
                        .find(|p| p.id == id)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| "profile".into());
                    self.apply_profile_switch(id, data, ctx);
                    self.toast(format!("Switched to {name}"), false);
                }
                self.toast("Profile deleted", false);
            }
        }
        Ok(())
    }

    pub fn create_profile(&mut self, ctx: &egui::Context) -> Result<()> {
        let name = self.new_profile_name.trim().to_string();
        let fallback = format!("Player {}", self.profiles.len() + 1);
        let name = if name.is_empty() { fallback } else { name };
        self.create_named_profile(&name, ctx)
    }

    /// Create and switch to a new local profile with an explicit name.
    pub fn create_named_profile(&mut self, name: &str, ctx: &egui::Context) -> Result<()> {
        if self.profile_busy {
            return Ok(());
        }
        let name = name.trim().to_string();
        anyhow::ensure!(!name.is_empty(), "Display name cannot be empty");
        anyhow::ensure!(name.chars().count() <= 24, "Display name is too long");
        let mut job = self.db_job(move |db| {
            let id = db
                .create_profile(&name, "Knight")
                .map_err(|e| e.to_string())?;
            let profiles = db.profiles().map_err(|e| e.to_string())?;
            let (loaded_name, data) = prepare_profile_switch(db, id)?;
            Ok(ProfileEvent::Created {
                id,
                name: loaded_name,
                profiles,
                data,
            })
        });
        if let Some(result) = job.poll() {
            match result.and_then(|e| self.apply_profile_event(e, ctx)) {
                Ok(()) => Ok(()),
                Err(e) => Err(anyhow::anyhow!(e)),
            }
        } else {
            self.profile_busy = true;
            self.profile_job = Some(job);
            Ok(())
        }
    }

    pub fn rename_profile(&mut self, id: i64, new_name: String, ctx: &egui::Context) -> Result<()> {
        if self.profile_busy {
            return Ok(());
        }
        let mut job = self.db_job(move |db| {
            db.rename_profile(id, &new_name)
                .map_err(|e| e.to_string())?;
            let profiles = db.profiles().map_err(|e| e.to_string())?;
            Ok(ProfileEvent::Renamed {
                name: new_name,
                profiles,
            })
        });
        if let Some(result) = job.poll() {
            match result.and_then(|e| self.apply_profile_event(e, ctx)) {
                Ok(()) => Ok(()),
                Err(e) => Err(anyhow::anyhow!(e)),
            }
        } else {
            self.profile_busy = true;
            self.profile_job = Some(job);
            Ok(())
        }
    }

    pub fn delete_profile(&mut self, id: i64, ctx: &egui::Context) -> Result<()> {
        if self.profile_busy {
            return Ok(());
        }
        let mut job = self.db_job(move |db| {
            db.delete_profile(id).map_err(|e| e.to_string())?;
            let profiles = db.profiles().map_err(|e| e.to_string())?;
            let next = profiles.first().map(|p| {
                let id = p.id;
                match prepare_profile_switch(db, id) {
                    Ok((_, data)) => (id, Some(data)),
                    Err(e) => {
                        warn!("could not load the next profile: {e}");
                        (id, None)
                    }
                }
            });
            Ok(ProfileEvent::Deleted { profiles, next })
        });
        if let Some(result) = job.poll() {
            match result.and_then(|e| self.apply_profile_event(e, ctx)) {
                Ok(()) => Ok(()),
                Err(e) => Err(anyhow::anyhow!(e)),
            }
        } else {
            self.profile_busy = true;
            self.profile_job = Some(job);
            Ok(())
        }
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
                Route::Training => push_engine_event(&mut self.training_events, event),
                Route::LessonPlayer => push_engine_event(&mut self.lesson_events, event),
                Route::CourseCreator => push_engine_event(&mut self.creator_events, event),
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
    /// say what happened; the games are already in the database by then.
    /// Queue the F51/F52/F55 worker pass. `force` recomputes even when fewer
    /// than ten new games were reviewed; otherwise the worker checks the
    /// stored reviewed-game count first.
    pub fn schedule_profile_recompute(&mut self, force: bool) {
        if self.recompute_job.is_some() {
            if force {
                self.recompute_force_pending = true;
            }
            return;
        }
        let profile = self.active_profile;
        let now = crate::data::now();
        let min_new = if force {
            0
        } else {
            crate::learn::pathway::RECOMPUTE_EVERY_REVIEWS
        };
        let job = self.db_job(move |db| {
            db.recompute_profile_and_pathway(
                profile,
                now,
                crate::learn::pathway::DEFAULT_TOP_N,
                force,
                min_new,
            )
            .map_err(|e| format!("could not update the pathway: {e}"))
        });
        self.recompute_job = Some(job);
    }

    /// Drain the re-profile job once per frame.
    pub fn poll_profile_recompute(&mut self) {
        let Some(job) = self.recompute_job.as_mut() else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        self.recompute_job = None;
        match result {
            Ok(outcome) => {
                if outcome.recomputed {
                    self.pathway_revision = self.pathway_revision.wrapping_add(1);
                    self.pathway_ui.invalidate();
                    self.insights.loaded = false;
                    self.ctx.request_repaint();
                }
            }
            Err(e) => warn!("pathway recompute failed: {e}"),
        }
        if self.recompute_force_pending {
            self.recompute_force_pending = false;
            self.schedule_profile_recompute(true);
        }
    }

    /// Start the one-time import of the bundled offline puzzle pack.
    ///
    /// The file lookup, metadata read and row copy all run on a worker
    /// connection. In-memory test apps and screenshot runs skip the real pack
    /// so they never copy the 300,000-row sample.
    pub fn ensure_puzzle_pack(&mut self) {
        if self.puzzle_pack_started || self.puzzle_import_job.is_some() {
            return;
        }
        self.puzzle_pack_started = true;
        #[cfg(feature = "capture-tool")]
        if crate::capture::is_active() {
            return;
        }
        if self.db_path == std::path::Path::new(":memory:") || self.shot.is_some() {
            return;
        }
        let profile = self.active_profile;
        let job = self.db_job(move |db| {
            let Some(path) = crate::data::puzzles::find_bundled_pack() else {
                return Ok(None);
            };
            let meta = crate::data::puzzles::read_pack_meta(&path)
                .map_err(|e| format!("could not read the puzzle pack: {e}"))?;
            let existing = db
                .puzzle_count()
                .map_err(|e| format!("could not count puzzles: {e}"))?;
            if existing >= meta.rows as i64 {
                let _ = db.set_setting(profile, "puzzles.pack_label", &meta.label);
                let _ = db.set_setting(
                    profile,
                    "puzzles.pack_sample",
                    if meta.is_sample() { "1" } else { "0" },
                );
                return Ok(None);
            }
            let outcome = crate::data::puzzles::import_pack_into(db, &path, |_, _| {})
                .map_err(|e| format!("could not import the puzzle pack: {e}"))?;
            let _ = db.set_setting(profile, "puzzles.pack_label", &outcome.meta.label);
            let _ = db.set_setting(
                profile,
                "puzzles.pack_sample",
                if outcome.meta.is_sample() { "1" } else { "0" },
            );
            Ok(Some(outcome))
        });
        self.puzzle_import_job = Some(job);
    }

    /// Drain the pack import job once per frame.
    pub fn poll_puzzle_import(&mut self) {
        let Some(job) = self.puzzle_import_job.as_mut() else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        self.puzzle_import_job = None;
        self.puzzles_ui.invalidate();
        match result {
            Ok(Some(outcome)) => {
                let message = if outcome.meta.is_sample() {
                    format!("Imported {} sample puzzles", outcome.imported)
                } else {
                    format!("Imported {} puzzles", outcome.imported)
                };
                self.toast(message, false);
            }
            Ok(None) => {}
            Err(e) => self.toast(e, true),
        }
    }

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
        // Even a cancelled or failed run may have stored games before it
        // stopped; either way the derived screens must not keep showing the
        // pre-import listing.
        self.catalog_ui.loaded = false;
        // New games were imported, so the profile snapshot and path may be out
        // of date even if none of the new games is reviewed yet.
        self.schedule_profile_recompute(true);
        if let Some(screen) = self.review.as_mut() {
            screen.invalidate_games();
        }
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

    fn tick_toasts(&mut self) {
        let now = std::time::Instant::now();
        self.toasts
            .retain(|(_, t, _)| now.duration_since(*t) < Duration::from_secs(4));
    }
}

impl App {
    /// One complete UI frame. Shared by the native eframe loop and the headless
    /// performance harness so both measure the same code path.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let _ui_thread = crate::ui_thread::enter_ui_thread();
        let frame_start = std::time::Instant::now();
        self.perf_tracker.begin_frame();
        let ctx = ui.ctx().clone();
        self.tick_toasts();
        #[cfg(feature = "capture-tool")]
        let capture_active = crate::capture::before_draw(self);
        #[cfg(not(feature = "capture-tool"))]
        let capture_active = false;
        self.theme.apply(&ctx);
        let pinned_ppp = if self.shot.is_some() {
            shot::pixels_per_point()
        } else if capture_active {
            #[cfg(feature = "capture-tool")]
            {
                crate::capture::pixels_per_point()
            }
            #[cfg(not(feature = "capture-tool"))]
            {
                None
            }
        } else {
            None
        };
        if let Some(ppp) = pinned_ppp {
            // The harness pins the scale factor so screenshots at 1.25/1.5/2
            // exercise the same HiDPI paths as a real scaled display.
            let native = ctx.native_pixels_per_point().unwrap_or(1.0);
            ctx.set_zoom_factor(ppp / native);
        }
        self.poll_engine();
        if !capture_active {
            let mut update = std::mem::take(&mut self.engine_update);
            update.poll(self);
            self.engine_update = update;
        }
        self.poll_sync();
        self.pump_queue();
        crate::ui::screens::queue::pump(self);
        self.pump_settings_job();
        self.pump_recovery(&ctx);
        self.pump_data_jobs(&ctx);
        self.pump_setup_job();
        self.pump_profile_job(&ctx);
        self.pump_auth(&ctx);
        self.pump_auth_link(&ctx);
        self.pump_clerk_refresh();
        self.maybe_refresh_clerk(&ctx);
        self.poll_profile_recompute();
        self.poll_puzzle_import();
        self.pump_release();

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
        #[cfg(feature = "capture-tool")]
        if capture_active {
            crate::capture::after_draw(self, &ctx);
        }
        self.perf_tracker.end_frame(&ctx, frame_start);
        if self.show_perf_overlay {
            crate::perf::draw_overlay(&ctx, &mut self.perf_tracker, &self.theme);
        }

        // A running clock and a pending search both need a steady frame rate:
        // a flag must fall on time and a reply must land as soon as it arrives.
        let live_busy = self.live.as_ref().is_some_and(|s| {
            !s.finished()
                && (!s.clock.is_untimed()
                    || s.thinking
                    || s.coach.is_waiting()
                    || s.coach.analysing)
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

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.theme().bg.c().to_normalized_gamma_f32()
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        crate::perf::latency::capture_input(raw_input);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Ok(path) = std::env::var("CT_LATENCY_OUT") {
            let path = std::path::PathBuf::from(path);
            if let Err(e) = crate::perf::latency::dump(&path) {
                warn!("could not write latency dump: {e}");
            }
        }
        if self.active_profile != 0
            && let Err(e) = self.db.set_setting(
                self.active_profile,
                "profile.active",
                &self.active_profile.to_string(),
            )
        {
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

/// Load the persisted interface theme; anything unknown falls back to the
/// default Graphite theme.
fn load_theme(db: &Db, profile: i64) -> Theme {
    db.get_setting(profile, "appearance.theme")
        .ok()
        .flatten()
        .and_then(|v| crate::theme::ThemeKind::from_key(&v))
        .unwrap_or_default()
        .theme()
}

/// Load the persisted board and piece ids, discarding unknown ids.
fn load_appearance(db: &Db, profile: i64) -> (String, String) {
    let get = |key: &str| db.get_setting(profile, key).ok().flatten();
    let board = get("appearance.board")
        .filter(|v| {
            v == crate::theme::APPEARANCE_DEFAULT_BOARD
                || crate::assets::lichess::board_set(v).is_some()
        })
        .unwrap_or_else(|| crate::theme::APPEARANCE_DEFAULT_BOARD.into());
    let piece = get("appearance.piece")
        .filter(|v| {
            v == crate::theme::APPEARANCE_DEFAULT_PIECE
                || crate::assets::lichess::piece_set(v).is_some()
        })
        .unwrap_or_else(|| crate::theme::APPEARANCE_DEFAULT_PIECE.into());
    (board, piece)
}

/// Read every per-profile choice on a background thread and persist the
/// active profile id. The queue rows for the profile are reset at the same
/// time so a review interrupted in the previous session returns to pending.
fn prepare_profile_switch(db: &mut Db, id: i64) -> Result<(String, ProfileSwitchData), String> {
    if let Err(e) = db.set_setting(id, "profile.active", &id.to_string()) {
        warn!("persist active profile: {e}");
    }
    if let Err(e) = db.reset_running_queue(id) {
        warn!("could not reset the review queue: {e}");
    }
    let name = db
        .profiles()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|p| p.id == id)
        .map(|p| p.name)
        .unwrap_or_else(|| "Player".into());
    let locale = crate::locale::load(db, id);
    let theme = load_theme(db, id).kind;
    let perf = PerfConfig::from_settings(db, id);
    let bot_think_delay = load_think_delay(db, id);
    let sound = SoundConfig::load(db, id);
    let pieces_custom = load_piece_set(db, id);
    let pieces_use_imported = db
        .get_setting(id, "pieces.use_imported")
        .ok()
        .flatten()
        .map(|v| v != "0")
        .unwrap_or(pieces_custom.is_some());
    let (board_id, piece_id) = load_appearance(db, id);
    let binary = crate::engine::discover();
    Ok((
        name,
        ProfileSwitchData {
            locale,
            theme,
            perf,
            bot_think_delay,
            sound,
            board_id,
            piece_id,
            pieces_custom,
            pieces_use_imported,
            binary,
        },
    ))
}

/// Read an imported piece set from the profile's blobs. A set that no longer
/// validates is ignored, so a corrupt row can never break the board.
fn load_piece_set(db: &Db, profile: i64) -> Option<crate::assets::pieces::PieceSources> {
    crate::ui_thread_guard!("load_piece_set (DB and JSON)");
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

fn start_engine(perf: &PerfConfig, ctx: &egui::Context) -> (EngineManager, EngineStatus) {
    let binary = crate::engine::discover();
    let wake_ctx = ctx.clone();
    let wake = std::sync::Arc::new(move || wake_ctx.request_repaint());
    let engine = EngineManager::start_with_wake(
        binary.clone(),
        engine_mode(perf),
        engine_options(perf),
        Some(wake),
    );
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
    match binary {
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
    }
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
    fn appearance_selection_applies_live_persists_and_rejects_unknowns() {
        let mut app = test_support::test_app();
        let profile = app.active_profile;
        assert_eq!(app.board_id, crate::theme::APPEARANCE_DEFAULT_BOARD);
        assert_eq!(app.piece_id, crate::theme::APPEARANCE_DEFAULT_PIECE);
        assert!(app.piece_sources().is_none());
        let base = app.board_theme();
        assert_eq!(base.board_light, app.theme.board_light);

        // Board: applies the Lichess colours live and persists the choice.
        app.set_appearance_board("blue");
        assert_eq!(app.board_id, "blue");
        let (light, dark) = crate::assets::lichess::board_colors("blue").unwrap();
        let themed = app.board_theme();
        assert_eq!(themed.board_light, light);
        assert_eq!(themed.board_dark, dark);
        assert_eq!(
            app.db.get_setting(profile, "appearance.board").unwrap().as_deref(),
            Some("blue")
        );
        // The base theme is untouched.
        assert_eq!(app.theme.board_light, base.board_light);

        // Unknown boards are ignored and do not change the stored value.
        app.set_appearance_board("no-such-board");
        assert_eq!(app.board_id, "blue");
        assert_eq!(
            app.db.get_setting(profile, "appearance.board").unwrap().as_deref(),
            Some("blue")
        );

        // Pieces: changing bumps the revision and switches artwork sources.
        let rev = app.pieces_revision;
        app.set_appearance_piece("maestro");
        assert_eq!(app.piece_id, "maestro");
        assert_eq!(app.pieces_revision, rev + 1);
        assert!(app.piece_sources().is_some());
        assert_eq!(
            app.db.get_setting(profile, "appearance.piece").unwrap().as_deref(),
            Some("maestro")
        );
        app.set_appearance_piece("no-such-piece");
        assert_eq!(app.piece_id, "maestro");
        assert_eq!(app.pieces_revision, rev + 1);

        // Back to defaults clears the overrides.
        app.set_appearance_board(crate::theme::APPEARANCE_DEFAULT_BOARD);
        app.set_appearance_piece(crate::theme::APPEARANCE_DEFAULT_PIECE);
        assert_eq!(app.board_theme().board_light, base.board_light);
        assert!(app.piece_sources().is_none());
    }

    #[test]
    fn appearance_selection_reaches_open_future_and_reloaded_boards() {
        use crate::assets::pieces::PieceArt;
        use crate::ui::board;

        let mut app = test_support::test_app();
        let profile = app.active_profile;
        let mut open = PieceArt::new();
        let mut open_rev = None;
        board::sync_pieces(&mut open, &mut open_rev, &app);
        let before = open.revision();

        // Board and piece changes both land in the single source of truth.
        app.set_appearance_board("blue");
        app.set_appearance_piece("maestro");

        // Already-open board caches refresh on their next draw...
        board::sync_pieces(&mut open, &mut open_rev, &app);
        assert_eq!(open_rev, Some(app.pieces_revision));
        assert_ne!(open.revision(), before);

        // ...and boards created later start from the same selection.
        let mut later = PieceArt::new();
        let mut later_rev = None;
        board::sync_pieces(&mut later, &mut later_rev, &app);
        assert_eq!(later_rev, Some(app.pieces_revision));

        // Preview candidate resolution shares the selected-set path.
        let (light, dark) = crate::assets::lichess::board_colors("blue").unwrap();
        assert_eq!(app.board_theme().board_light, light);
        assert_eq!(app.board_theme().board_dark, dark);
        assert_eq!(app.board_theme_for("blue").board_light, light);
        assert_eq!(app.piece_sources_for("maestro"), app.piece_sources());
        assert_ne!(
            app.piece_sources_for("maestro"),
            app.piece_sources_for(crate::theme::APPEARANCE_DEFAULT_PIECE)
        );

        // Reloading from the profile database reproduces the same board and set.
        let (board_id, piece_id) = load_appearance(&app.db, profile);
        assert_eq!(board_id, "blue");
        assert_eq!(piece_id, "maestro");
        assert_eq!(app.board_theme_for(&board_id).board_light, light);
        assert_eq!(app.piece_sources_for(&piece_id), app.piece_sources());
    }

    #[test]
    fn load_appearance_discards_unknown_persisted_ids() {
        let app = test_support::test_app();
        let profile = app.active_profile;
        app.db.set_setting(profile, "appearance.board", "ghost").unwrap();
        app.db.set_setting(profile, "appearance.piece", "ghost").unwrap();
        let (board, piece) = load_appearance(&app.db, profile);
        assert_eq!(board, crate::theme::APPEARANCE_DEFAULT_BOARD);
        assert_eq!(piece, crate::theme::APPEARANCE_DEFAULT_PIECE);

        app.db.set_setting(profile, "appearance.board", "blue").unwrap();
        app.db.set_setting(profile, "appearance.piece", "maestro").unwrap();
        let (board, piece) = load_appearance(&app.db, profile);
        assert_eq!(board, "blue");
        assert_eq!(piece, "maestro");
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
        crate::legal::credits::prewarm();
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
            welcome: crate::ui::screens::welcome::WelcomeUi::default(),
            auth: crate::auth::AuthState::default(),
            recovery: crate::ui::screens::recovery::RecoveryUi::default(),
            data: crate::app::data::DataUi::default(),
            release: crate::legal::ReleaseState::for_tests(),
            route: Route::Home,
            locale: crate::locale::Locale::default(),
            theme: Theme::mono(),
            perf: PerfConfig::default(),
            bot_think_delay: crate::engine::ThinkDelay::default(),
            monitor: Monitor::start(),
            engine_status: EngineStatus::NotFound("test".into()),
            engine: EngineManager::start(None, EngineMode::Single, EngineOptions::coach(64, 1)),
            live_events: Vec::new(),
            review_events: Vec::new(),
            queue_events: Vec::new(),
            engine_event_coalescer: crate::app::events::EngineEventCoalescer::new(),
            live: None,
            review: None,
            opponent: None,
            calibration: None,
            builder: None,
            ladder_selected: None,
            setup: None,
            sound: SoundPlayer::new(SoundConfig::default()),
            pieces_custom: None,
            pieces_use_imported: false,
            pieces_revision: 0,
            board_id: crate::theme::APPEARANCE_DEFAULT_BOARD.into(),
            piece_id: crate::theme::APPEARANCE_DEFAULT_PIECE.into(),
            accounts_ui: AccountsUi::default(),
            catalog_ui: CatalogUi::default(),
            queue: crate::review::queue::QueueRunner::new(false, 0),
            queue_job: None,
            queue_io: crate::jobs::WorkerPool::single(),
            queue_epoch: 0,
            queue_ui: crate::ui::screens::queue::QueueUi::default(),
            insights: crate::ui::screens::insights::InsightsUi::default(),
            mistake_request: None,
            recompute_job: None,
            recompute_force_pending: false,
            pathway_revision: 0,
            puzzles_ui: crate::ui::screens::puzzles::PuzzlesUi::default(),
            vision_ui: crate::ui::screens::vision::VisionUi::default(),
            pathway_ui: crate::ui::screens::pathway::PathwayUi::default(),
            puzzle_import_job: None,
            puzzle_pack_started: false,
            training: None,
            training_events: Vec::new(),
            learn_ui: crate::ui::screens::learn::LearnUi::default(),
            lesson_player: None,
            creator: None,
            lesson_events: Vec::new(),
            creator_events: Vec::new(),
            syzygy: crate::learn::syzygy::SyzygyUi::default(),
            engine_update: crate::engine::update::EngineUpdateUi::default(),
            endgames: crate::ui::screens::training::EndgamesUi::default(),
            today_ui: crate::ui::screens::home::TodayUi::default(),
            sync_job: None,
            db_path: PathBuf::from(":memory:"),
            ctx: egui::Context::default(),
            io: crate::jobs::WorkerPool::new(),
            settings_job: None,
            settings_busy: None,
            writer: crate::jobs::WorkerPool::single(),
            setup_job: None,
            setup_loading: false,
            profile_job: None,
            profile_busy: false,
            auth_link_job: None,
            toasts: Vec::new(),
            show_shortcuts: false,
            show_route_index: false,
            show_perf_overlay: false,
            perf_tracker: crate::perf::Tracker::new(),
            key_repeat: crate::shortcuts::RepeatState::default(),
            wheel_accum: 0.0,
            shot: None,
        }
    }
}
