//! Developer screenshot harness.
//!
//! Set `CT_SHOT_DIR=/some/dir` to make the app render every route and save a
//! PNG of each frame, then exit. Disabled unless the variable is set, so a
//! normal run never pays for it.
//!
//! The Live Game routes are shot after their 2.6 s settle, and open with a real
//! 1.e4 so the engine's reply and the move list are on screen. The move is a
//! harness fixture; the reply is a genuine Stockfish search.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::app::Route;

/// `CT_SHOT_PPP=1.5` renders the screenshot pass at a fixed HiDPI scale
/// factor (1.25, 1.5, 2.0 ...). The window is enlarged by the same factor in
/// `main` so the logical layout keeps its size and the PNG has real HiDPI
/// pixels. Ignored unless a shot run is on.
pub fn pixels_per_point() -> Option<f32> {
    let value = std::env::var("CT_SHOT_PPP").ok()?;
    let ppp: f32 = value.trim().parse().ok()?;
    (1.0..=4.0).contains(&ppp).then_some(ppp)
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Routes,
    Setup,
    Playing,
    Done,
}

pub struct Shotter {
    dir: PathBuf,
    routes: Vec<Route>,
    phase: Phase,
    index: usize,
    frames_on_route: u32,
    requested: bool,
    requested_frame: u32,
    entered: Instant,
    /// Stage inside the playing phase: 0 ladder bot, 1 personality bot, 2 done.
    stage: u8,
    /// The temporary personality bot, deleted again once it has been shot.
    temp_bot: Option<i64>,
    /// True when `CT_SHOT_ROUTES` narrowed the pass to a few routes. The
    /// setup and playing frames belong to the Live Game route, so they are
    /// skipped in that case.
    filtered: bool,
}

impl Shotter {
    pub fn from_env() -> Option<Self> {
        let dir = std::env::var_os("CT_SHOT_DIR")?;
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).ok()?;
        let mut routes: Vec<Route> = Route::SUPPLIED.to_vec();
        routes.extend_from_slice(&Route::ADDITIONAL);
        // `CT_SHOT_ROUTES=accounts,queue` captures only those routes and skips
        // the game-setup frames, so a single screen can be checked quickly.
        let wanted: Option<Vec<String>> = std::env::var("CT_SHOT_ROUTES").ok().map(|text| {
            text.split(',')
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .collect()
        });
        let filtered = wanted.is_some();
        if let Some(wanted) = &wanted {
            routes.retain(|route| wanted.iter().any(|key| key == super::route_key(*route)));
            if routes.is_empty() {
                eprintln!("CT_SHOT_ROUTES matched no route: {}", wanted.join(","));
            }
        }
        Some(Self {
            dir,
            routes,
            phase: Phase::Routes,
            index: 0,
            frames_on_route: 0,
            requested: false,
            requested_frame: 0,
            entered: Instant::now(),
            stage: 0,
            temp_bot: None,
            filtered,
        })
    }

    /// Drive the capture sequence. Returns true when every route is captured.
    pub fn step(&mut self, app: &mut crate::app::App, ctx: &egui::Context) -> bool {
        match self.phase {
            Phase::Done => true,
            Phase::Routes => self.step_routes(app, ctx),
            Phase::Setup => self.step_setup(app, ctx),
            Phase::Playing => self.step_playing(app, ctx),
        }
    }

    fn step_routes(&mut self, app: &mut crate::app::App, ctx: &egui::Context) -> bool {
        // The window can receive one more frame before the close command is
        // processed, so a finished pass must stay finished.
        let Some(route) = self.routes.get(self.index).copied() else {
            if self.filtered {
                self.phase = Phase::Done;
                return false;
            }
            self.phase = Phase::Setup;
            self.index = 0;
            self.frames_on_route = 0;
            self.requested = false;
            self.entered = Instant::now();
            return false;
        };
        if app.route != route {
            app.route = route;
            self.entered = Instant::now();
        }
        self.frames_on_route += 1;

        if self.frames_on_route == 1 && route == Route::LiveGame && app.live.is_none() {
            open_with_e4(app);
        }
        // Capture-only appearance hooks: pick a board/piece and force the
        // Appearance & sounds drawer open to a tab so it can be shot.
        if route == Route::LiveGame {
            if self.frames_on_route == 1 {
                if let Ok(id) = std::env::var("CT_SHOT_BOARD") {
                    app.set_appearance_board(&id);
                }
                if let Ok(id) = std::env::var("CT_SHOT_PIECE") {
                    app.set_appearance_piece(&id);
                }
            }
            if let Ok(tab) = std::env::var("CT_SHOT_APPEARANCE") {
                let index: usize = match tab.as_str() {
                    "boards" | "0" => 0,
                    "pieces" | "1" => 1,
                    "sound" | "2" => 2,
                    _ => 3,
                };
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::unique("live-appearance-open"), true);
                    d.insert_temp(egui::Id::unique("live-appearance-tab"), index);
                });
            }
        }
        // `CT_SHOT_ACCOUNT_TEXT=erik` fills the link-a-username box so the
        // typed state of the shared text field can be checked visually.
        if route == Route::Accounts
            && let Ok(text) = std::env::var("CT_SHOT_ACCOUNT_TEXT")
        {
            app.accounts_ui.username = text;
        }

        // `CT_SHOT_ABOUT_SECTION=privacy` opens the About tab's Privacy card
        // instead of Terms of Use, so both summaries can be captured.
        if route == Route::Settings
            && std::env::var("CT_SHOT_ABOUT_SECTION").is_ok_and(|v| v == "privacy")
        {
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("about-section"), 1usize));
        }

        // A route that owns a background process needs real time, not just
        // frames: the handshake and the first engine reply must finish first.
        let settle = match route {
            Route::LiveGame | Route::LiveGameWood => Duration::from_millis(2600),
            // A review is a real engine pass over every position of the game,
            // so the shot is only honest once the report exists. Waiting is
            // bounded: a pass that never finishes is captured as it stands
            // rather than hanging the run.
            Route::GameReview => {
                let ready = app.review.as_ref().is_some_and(|s| s.view.is_some());
                if ready {
                    Duration::from_millis(400)
                } else {
                    // A 90-ply game at the default budget takes a few minutes;
                    // the cap only exists so a failing pass cannot hang a run.
                    Duration::from_secs(600)
                }
            }
            _ => Duration::from_millis(350),
        };
        // `CT_SHOT_SETTINGS=1` opens the analysis settings panel on the review
        // route, so the panel is checked visually as well as by its tests.
        if route == Route::GameReview
            && std::env::var("CT_SHOT_SETTINGS").is_ok_and(|v| v == "1")
            && let Some(mut screen) = app.review.take()
        {
            screen.show_settings = true;
            app.review = Some(screen);
        }
        // `CT_SHOT_PLY=n` moves the review cursor once the report exists, so a
        // card that only fills in for an early position (the opening explorer)
        // is captured with real data instead of the empty final position.
        if route == Route::GameReview
            && std::env::var("CT_SHOT_SETTINGS").is_err()
            && let Ok(ply) = std::env::var("CT_SHOT_PLY")
            && let Ok(ply) = ply.parse::<usize>()
            && let Some(mut screen) = app.review.take()
        {
            if screen.view.as_ref().is_some_and(|v| ply < v.fens.len()) {
                screen.ply = ply;
            }
            app.review = Some(screen);
        }
        // `CT_SHOT_FREE=1` opens the free analysis board, which is otherwise
        // reached by a tab click the harness cannot make.
        if route == Route::GameReview
            && std::env::var("CT_SHOT_FREE").is_ok_and(|v| v == "1")
            && let Some(mut screen) = app.review.take()
        {
            screen.tab = 1;
            app.review = Some(screen);
        }
        if self.entered.elapsed() < settle {
            // On-demand repaint would otherwise stall the clock while the
            // engine searches.
            ctx.request_repaint();
        }

        // Let layout, fonts and any engine reply settle before grabbing.
        if self.entered.elapsed() >= settle && self.frames_on_route >= 3 && !self.requested {
            self.requested = true;
            self.requested_frame = self.frames_on_route;
            self.grab(
                ctx,
                format!(
                    "{:02}-{}.png",
                    self.index,
                    route.title().to_lowercase().replace([' ', '&', '/'], "-")
                ),
            );
        }

        // The screenshot is delivered on a later frame, so give it three
        // frames on this route before moving on.
        let captured = self.requested && self.frames_on_route >= self.requested_frame + 3;
        if self.frames_on_route >= 7 && captured {
            self.index += 1;
            self.frames_on_route = 0;
            self.requested = false;
            self.entered = Instant::now();
        }
        false
    }

    /// One extra frame after the route pass: the new-game sheet over the live
    /// board, so the sheet is checked visually as well.
    fn step_setup(&mut self, app: &mut crate::app::App, ctx: &egui::Context) -> bool {
        if app.route != Route::LiveGame {
            app.route = Route::LiveGame;
        }
        self.frames_on_route += 1;
        if self.frames_on_route == 1 && app.setup.is_none() {
            // The developer harness reads the database directly inside a frame
            // so the shot is deterministic; product screens never do.
            let _harness = crate::ui_thread::suspend_ui_thread();
            let bot = app
                .db
                .ladder_for(app.active_profile)
                .ok()
                .and_then(|l| l.into_iter().nth(8));
            app.setup = Some(crate::app::GameSetup::load(
                &app.db,
                app.active_profile,
                bot,
            ));
        }
        if self.entered.elapsed() < Duration::from_millis(500) {
            ctx.request_repaint();
        }
        if self.entered.elapsed() >= Duration::from_millis(500)
            && self.frames_on_route >= 3
            && !self.requested
        {
            self.requested = true;
            self.requested_frame = self.frames_on_route;
            self.grab(ctx, "18-game-setup.png".to_string());
        }
        if self.requested && self.frames_on_route >= self.requested_frame + 3 {
            self.phase = Phase::Playing;
            self.frames_on_route = 0;
            self.requested = false;
            self.entered = Instant::now();
        }
        false
    }

    /// Final frames: two games really started from the sheet.
    ///
    /// The first is against a ladder bot on a 3 + 2 clock, playing Black, so
    /// the shot proves the sheet's choices reach the live game: the opponent is
    /// the bot, the board is flipped, the clock is running and the engine has
    /// already replied. The second is against a temporary custom bot with an
    /// e4 personality, which proves a saved personality reaches the book and
    /// the board. The temporary bot is deleted before the app exits.
    fn step_playing(&mut self, app: &mut crate::app::App, ctx: &egui::Context) -> bool {
        self.frames_on_route += 1;
        let name = match self.stage {
            0 => "19-bot-game.png",
            _ => "20-personality-game.png",
        };
        if self.frames_on_route == 1 {
            app.live = None;
            app.setup = None;
            let (bot, colour) = {
                let _harness = crate::ui_thread::suspend_ui_thread();
                if self.stage == 0 {
                    (
                        app.db
                            .ladder_for(app.active_profile)
                            .ok()
                            .and_then(|l| l.into_iter().nth(8)),
                        crate::session::ColourChoice::Black,
                    )
                } else {
                    (
                        self.personality_bot(app),
                        crate::session::ColourChoice::Black,
                    )
                }
            };
            app.setup = Some(crate::app::GameSetup {
                mode: crate::ui::screens::live_game::GameMode::Bot,
                allow_hints: false,
                bot,
                colour,
                control: 2,
                custom_control: None,
                handicap_enabled: false,
                handicap_side: shakmaty::Color::White,
                queen: true,
                rooks: 0,
                bishops: 0,
                knights: 0,
            });
            app.start_setup_game(ctx);
            self.entered = Instant::now();
        }
        // The opponent's first search, or its book move, lands in this window.
        let settle = Duration::from_millis(4200);
        if self.entered.elapsed() < settle {
            ctx.request_repaint();
        }
        if self.entered.elapsed() >= settle && self.frames_on_route >= 3 && !self.requested {
            self.requested = true;
            self.requested_frame = self.frames_on_route;
            self.grab(ctx, name.to_string());
        }
        if self.requested && self.frames_on_route >= self.requested_frame + 3 {
            if self.stage == 0 {
                self.stage = 1;
                self.frames_on_route = 0;
                self.requested = false;
                self.entered = Instant::now();
                return false;
            }
            if let Some(id) = self.temp_bot.take() {
                let _harness = crate::ui_thread::suspend_ui_thread();
                let _ = app.db.delete_bot(app.active_profile, id);
            }
            self.phase = Phase::Done;
            return true;
        }
        false
    }

    /// Save a throwaway bot whose personality is an e4 attacker, then hand the
    /// stored row back so the game uses exactly what the builder saved.
    fn personality_bot(&mut self, app: &mut crate::app::App) -> Option<crate::data::ladder::Bot> {
        let mut draft = crate::data::bots::BotDraft::new();
        draft.name = "Harness e4 Attacker".to_string();
        draft.tagline = "Book on purpose.".to_string();
        draft.reference_elo = 1500;
        draft.personality = crate::engine::Personality {
            opening_style: crate::engine::OpeningStyle::E4Attacker,
            signature: crate::engine::SignatureTrait::None,
            ..crate::engine::Personality::default()
        };
        let id = app.db.save_bot(app.active_profile, &draft).ok()?;
        self.temp_bot = Some(id);
        app.db.bot(id, app.active_profile).ok().flatten()
    }

    fn grab(&self, ctx: &egui::Context, name: String) {
        let path = self.dir.join(name);
        ctx.request_screenshot(move |image| {
            let _harness = crate::ui_thread::suspend_ui_thread();
            if let Err(e) = save_png(&image, &path) {
                eprintln!("screenshot failed: {e}");
            }
        });
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }
}

/// Give the live board a real first move so the screenshot shows a played
/// game. The engine answers it during the settle window.
fn open_with_e4(app: &mut crate::app::App) {
    use shakmaty::Square;
    let mut state = crate::ui::screens::live_game::LiveGameState::new();
    // Through the click path, so the coach records the move and classifies it
    // once its own search returns.
    let _ = state.harness_play(Square::E2, Square::E4);
    // `CT_SHOT_TAB=1` or `2` opens the coach rail on the Coach or Lines tab,
    // so a pass can prove those two tabs render as well as Moves.
    if let Ok(tab) = std::env::var("CT_SHOT_TAB")
        && let Ok(tab) = tab.parse::<usize>()
    {
        state.rail_tab = tab.min(2);
    }
    app.live = Some(state);
}

pub(crate) fn save_png(
    image: &Arc<egui::ColorImage>,
    path: &std::path::Path,
) -> anyhow::Result<()> {
    let [w, h] = [image.width() as u32, image.height() as u32];
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for px in image.pixels() {
        let [r, g, b, a] = px.to_array();
        rgba.extend_from_slice(&[r, g, b, a]);
    }
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&rgba)?;
    Ok(())
}
