//! Screen 3 and Screen 11: Live Game, in the single monochrome theme.
//!
//! One implementation serves both routes. The opponent's every move is a real
//! Stockfish search result; nothing on the board is simulated.
//!
//! Step 2 scope: a legal game against the full-strength engine, move history,
//! FEN/SAN, board flipping, reset, PGN export, and saving/reopening games in
//! the profile's database.

use std::time::{Duration, Instant};

use egui::RichText;
use shakmaty::{Color, Role, Square};

use crate::app::{App, Route};
use crate::assets::fonts;
use crate::assets::pieces::PieceArt;
use crate::chess_core::{self, Game, PgnTags};
use crate::engine::{
    AnalyzeRequest, CandidateSet, EngineEvent, EngineMode, EngineRole, OpeningBook, Rng, Score,
    StrengthPlan,
};
use crate::jobs::Job;
use crate::review::coach::{
    CoachState, MOVETIME_MS, MULTIPV, MoveRecord, Strictness, pv_san,
};
use crate::review;
use crate::session::{Clock, Handicap, SessionEnd, TimeControl};
use crate::sound::SoundKind;
use crate::ui::board::{self, BoardAction, BoardOverlay, BoardState, Mode};
use crate::ui::screens::game_review::ReviewScreen;
use crate::ui::widgets::{self, ButtonKind};

/// Every tunable number for bot draw offers, kept in one place.
///
/// The bot evaluates the position freshly (asynchronously, on the coach
/// engine role), adds level-dependent noise to that evaluation, and decides
/// from the perceived value. Nothing here changes engine strength settings;
/// the search only reads the position.
mod draw_offer {
    use crate::engine::Rng;

    /// Search budget for one draw evaluation, in milliseconds.
    pub const EVAL_MOVETIME_MS: u64 = 300;
    /// Noise standard deviation (cp) for the weakest bots.
    pub const NOISE_WEAK_CP: f32 = 150.0;
    /// Noise standard deviation (cp) for the strongest bots.
    pub const NOISE_STRONG_CP: f32 = 10.0;
    /// At or below this bot rating the weakest noise applies.
    pub const NOISE_WEAK_ELO: u32 = 400;
    /// At or above this bot rating the strongest noise applies.
    pub const NOISE_STRONG_ELO: u32 = 3190;
    /// Accept when the bot's perceived eval is at or below this (cp).
    pub const ACCEPT_CP: i32 = 30;
    /// Always accept at or below this, regardless of move number (cp).
    pub const ALWAYS_ACCEPT_CP: i32 = -150;
    /// Offers are only accepted from this move number onward.
    pub const MIN_ACCEPT_MOVE: u32 = 15;
    /// Player moves blocked after a declined offer.
    pub const COOLDOWN_MOVES: u32 = 5;

    /// Noise standard deviation for a bot of the given rating; `None` is the
    /// full-strength engine (strongest, least noise).
    pub fn noise_std_dev(bot_elo: Option<u32>) -> f32 {
        match bot_elo {
            None => NOISE_STRONG_CP,
            Some(elo) if elo <= NOISE_WEAK_ELO => NOISE_WEAK_CP,
            Some(elo) if elo >= NOISE_STRONG_ELO => NOISE_STRONG_CP,
            Some(elo) => {
                let t = (elo - NOISE_WEAK_ELO) as f32
                    / (NOISE_STRONG_ELO - NOISE_WEAK_ELO) as f32;
                NOISE_WEAK_CP + (NOISE_STRONG_CP - NOISE_WEAK_CP) * t
            }
        }
    }

    /// Standard normal sample from the session RNG (Box-Muller).
    pub fn sample_normal(rng: &mut Rng) -> f32 {
        let u1 = rng.next_f32().max(1e-7);
        let u2 = rng.next_f32();
        (-2.0 * u1.ln()).sqrt() * (std::f32::consts::TAU * u2).cos()
    }

    /// Chess move number of a position at `ply` plies.
    pub fn move_number(ply: usize) -> u32 {
        (ply / 2) as u32 + 1
    }

    /// The bot's perceived evaluation: true evaluation plus its level noise.
    pub fn perceived_eval(true_cp_bot: i32, bot_elo: Option<u32>, z: f32) -> i32 {
        true_cp_bot + (z * noise_std_dev(bot_elo)).round() as i32
    }

    /// Whether the bot accepts a draw from its true evaluation and a standard
    /// normal noise sample `z`.
    pub fn accepts(true_cp_bot: i32, bot_elo: Option<u32>, ply: usize, z: f32) -> bool {
        let perceived = perceived_eval(true_cp_bot, bot_elo, z);
        if perceived <= ALWAYS_ACCEPT_CP {
            return true;
        }
        move_number(ply) >= MIN_ACCEPT_MOVE && perceived <= ACCEPT_CP
    }
}

/// Which kind of live game a session is.
///
/// This is the one place live review is switched on or off: bot games have no
/// live review (no eval bar, coach panel, move reports or quality labels);
/// coach games keep the live coach. The flag is stored on the session itself,
/// not derived per screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameMode {
    #[default]
    Bot,
    Coach,
}

impl GameMode {
    /// Whether live review (eval, coach panel, move reports) runs in this mode.
    pub fn live_review(self) -> bool {
        matches!(self, GameMode::Coach)
    }
}

/// How the caller wants a new game started.
pub struct LiveStart {
    pub colour: Color,
    pub control: TimeControl,
    pub handicap: Handicap,
    pub mode: GameMode,
    /// Hints for this game only; off unless the setup sheet turned them on.
    pub allow_hints: bool,
}

/// The clock as it stood at the start of one of the player's turns, so a
/// takeback can restore both the position and the time spent on it.
#[derive(Clone, Copy)]
struct TurnMark {
    ply: usize,
    clock: (i64, i64),
}

/// What the opponent will do once its think delay elapses.
enum PendingOpponent {
    /// Play a rehearsed opening move.
    Book(String),
    /// Send a prepared search request to the engine.
    Search(AnalyzeRequest),
}

/// A scheduled opponent action waiting for the artificial think delay.
struct PendingGo {
    action: PendingOpponent,
    ready_at: Instant,
}

/// Everything the live board owns between frames.
pub struct LiveGameState {
    pub game: Game,
    pub board: BoardState,
    pieces: PieceArt,
    /// Which artwork revision the cached textures were rendered from.
    pieces_rev: Option<u64>,
    pub player_colour: Color,
    pub flip: bool,
    /// F35 blindfold mode: pieces hidden; moves by click or typed entry.
    pub blindfold: bool,
    /// Typed move buffer (UCI or SAN), cleared after each submit.
    pub typed_move: String,
    /// Search id of the pending opponent move, so stale results are ignored.
    opponent_request: Option<u64>,
    pub thinking: bool,
    /// Row id once the game has been written to this profile's database.
    pub saved_id: Option<i64>,
    pub error: Option<String>,
    failures: u32,
    pub started: Instant,
    /// Multi-PV lines from the current weakened search.
    candidates: CandidateSet,
    /// How the current opponent plays. Rebuilt when the bot changes.
    pub plan: StrengthPlan,
    /// Which ladder bot the plan belongs to; `None` for the default engine.
    pub bot_id: Option<i64>,
    rng: Rng,
    /// Base time and increment for this game.
    pub control: TimeControl,
    pub clock: Clock,
    pub handicap: Handicap,
    /// A result the rules cannot express: resignation, timeout, agreed draw.
    pub session: Option<SessionEnd>,
    pub confirm_resign: bool,
    marks: Vec<TurnMark>,
    /// White-relative score from the opponent's most recent search.
    last_eval_white: Option<i32>,
    /// The opponent's opening repertoire, and the style it was built from.
    book: Option<OpeningBook>,
    book_key: Option<(String, String)>,
    /// Session game mode: bot games have no live review, coach games do.
    pub mode: GameMode,
    /// Whether the Hint button and on-demand hint arrow exist for this game.
    pub allow_hints: bool,
    /// Outstanding hint search: (request id, ply it was asked for).
    hint_pending: Option<(u64, usize)>,
    /// The hint arrow to draw, cleared on the next move.
    hint_arrow: Option<(Square, Square)>,
    /// Outstanding draw-offer evaluation, if the player just offered one.
    draw_pending: Option<DrawPending>,
    /// Bot-relative score from the draw evaluation, once an info line lands.
    draw_eval_bot_cp: Option<i32>,
    /// Short draw-offer message shown in the reserved status slot.
    pub draw_message: Option<String>,
    /// Player moves remaining before another offer may be made.
    draw_cooldown: u32,
    /// Live coach: per-ply evaluations, classifications and the note text.
    pub coach: CoachState,
    /// Which rail tab is showing: Moves, Coach or Lines.
    pub rail_tab: usize,
    /// The headers this game is archived under, fixed when it starts or when a
    /// stored game is reopened. Saves read these instead of ambient app state,
    /// so re-saving an archive can never rename its opponent.
    pub pgn_tags: Option<PgnTags>,
    /// Plies the reopened archive held when it was loaded. While the line is
    /// untouched its stored result still describes it, so a save keeps it.
    pub archived_ply: Option<usize>,
    /// Read-only history position while browsing with Left/Right. `None` is
    /// the live position; new moves and End snap back to it.
    pub browse_ply: Option<usize>,
    /// The position for `browse_ply`, computed once per ply instead of
    /// replaying the game from move one on every frame.
    browse_game: Option<(usize, Game)>,
    /// Scheduled opponent action while the think delay runs.
    pending_go: Option<PendingGo>,
    /// Smoothed evaluation-bar share and the egui time it was last drawn at.
    eval_smooth: Option<f32>,
    eval_smooth_at: Option<f64>,
    /// Saved-game summaries loaded off the UI thread (replaces per-frame DB).
    saved_games: Vec<crate::data::GameSummary>,
    saved_games_profile: Option<i64>,
    saved_games_loaded: bool,
    saved_games_job: Option<Job<Result<Vec<crate::data::GameSummary>, String>>>,
    saved_games_error: Option<String>,
    /// Background save, reopen and PGN-export operations.
    save_job: Option<Job<Result<LiveSaveDone, String>>>,
    reopen_job: Option<Job<Result<ReopenDone, String>>>,
    reopening: Option<i64>,
    export_job: Option<Job<Result<String, String>>>,
    /// True once the ladder record for this game is written or checked.
    ladder_recorded: bool,
    /// Last ply written by the per-move autosave.
    autosaved_ply: Option<usize>,
    /// Suppresses the "Game saved" toast for quiet per-move autosaves.
    autosave_quiet: bool,
    /// Whole seconds remaining last ticked under ten seconds, if any.
    low_time_tick: Option<u32>,
}

/// One outstanding draw-offer evaluation.
#[derive(Clone, Copy)]
struct DrawPending {
    /// Engine request id on the coach role.
    id: u64,
    /// Ply the offer was made at; a reply after a move is ignored.
    ply: usize,
    /// Side to move when the search was sent (the player), for frame math.
    side_to_move_white: bool,
    /// Whether the bot is White, whose point of view the decision uses.
    bot_white: bool,
}

/// What a background game save persisted and which side-effects succeeded.
struct LiveSaveDone {
    game_id: i64,
    review_error: Option<String>,
    ladder_error: Option<String>,
    ladder_recorded: bool,
}

/// A stored game read and replayed on a worker thread.
struct ReopenDone {
    id: i64,
    game: Game,
    tags: PgnTags,
    skipped: usize,
}

struct CoachGrade {
    ply: usize,
    san: String,
    classification: String,
    cp_before: i32,
    cp_after: i32,
    win_loss: f64,
    best_move: Option<String>,
    comment: String,
}

struct CoachPayload {
    engine_name: String,
    engine_version: String,
    settings: String,
    depth: Option<u32>,
    grades: Vec<CoachGrade>,
}

struct LadderPayload {
    bot_id: i64,
    colour: &'static str,
    control: String,
}

struct LiveSaveRequest {
    profile: i64,
    existing: Option<i64>,
    pgn: String,
    result: String,
    time_control: String,
    /// Broad time class key derived from the live control, when timed.
    time_class: Option<String>,
    /// The side the local player had in this game.
    player_colour: String,
    white: String,
    black_from_tags: Option<String>,
    bot_id: Option<i64>,
    engine_fallback: String,
    coach: Option<CoachPayload>,
    ladder: Option<LadderPayload>,
}

impl LiveGameState {
    /// A plain White, untimed game against the full-strength engine.
    pub fn new() -> Self {
        Self::started(LiveStart {
            colour: Color::White,
            control: TimeControl::PRESETS[0].1,
            handicap: Handicap::default(),
            mode: GameMode::Bot,
            allow_hints: false,
        })
    }

    pub fn started(start: LiveStart) -> Self {
        let mut state = Self {
            game: Game::new(),
            board: BoardState::default(),
            pieces: PieceArt::new(),
            pieces_rev: None,
            player_colour: start.colour,
            flip: start.colour == Color::Black,
            blindfold: false,
            typed_move: String::new(),
            opponent_request: None,
            thinking: false,
            saved_id: None,
            error: None,
            failures: 0,
            started: Instant::now(),
            candidates: CandidateSet::new(),
            plan: StrengthPlan::unlimited(64),
            bot_id: None,
            rng: Rng::from_entropy(),
            control: start.control,
            clock: Clock::new(start.control),
            handicap: start.handicap,
            session: None,
            confirm_resign: false,
            marks: Vec::new(),
            last_eval_white: None,
            book: None,
            book_key: None,
            mode: start.mode,
            allow_hints: start.allow_hints,
            hint_pending: None,
            hint_arrow: None,
            draw_pending: None,
            draw_eval_bot_cp: None,
            draw_message: None,
            draw_cooldown: 0,
            coach: CoachState::new(),
            rail_tab: 0,
            pgn_tags: None,
            archived_ply: None,
            browse_ply: None,
            browse_game: None,
            pending_go: None,
            eval_smooth: None,
            eval_smooth_at: None,
            saved_games: Vec::new(),
            saved_games_profile: None,
            saved_games_loaded: false,
            saved_games_job: None,
            saved_games_error: None,
            save_job: None,
            reopen_job: None,
            reopening: None,
            export_job: None,
            ladder_recorded: false,
            autosaved_ply: None,
            autosave_quiet: false,
            low_time_tick: None,
        };
        state.apply_start();
        state
    }

    /// Restart from the game's own handicap position, keeping the opponent,
    /// the colour and the time control.
    fn reset(&mut self) {
        self.apply_start();
    }

    fn apply_start(&mut self) {
        self.error = None;
        let fen = self.handicap.fen();
        self.game = match Game::from_fen(&fen) {
            Ok(game) => game,
            Err(e) => {
                self.error = Some(format!("this handicap start was rejected: {e}"));
                Game::new()
            }
        };
        self.board.clear();
        self.typed_move.clear();
        self.opponent_request = None;
        self.pending_go = None;
        self.thinking = false;
        self.saved_id = None;
        self.failures = 0;
        self.browse_ply = None;
        self.browse_game = None;
        self.eval_smooth = None;
        self.eval_smooth_at = None;
        self.hint_pending = None;
        self.hint_arrow = None;
        self.draw_pending = None;
        self.draw_eval_bot_cp = None;
        self.draw_message = None;
        self.draw_cooldown = 0;
        self.save_job = None;
        self.reopen_job = None;
        self.reopening = None;
        self.export_job = None;
        self.ladder_recorded = false;
        self.autosaved_ply = None;
        self.autosave_quiet = false;
        self.low_time_tick = None;
        self.started = Instant::now();
        self.candidates.clear();
        self.session = None;
        self.confirm_resign = false;
        self.marks.clear();
        self.last_eval_white = None;
        self.coach.reset();
        self.clock = Clock::new(self.control);
        if self.game.end().is_none() {
            self.clock.start(self.game.turn());
        }
        self.mark_turn();
        self.rng = Rng::from_entropy();
    }

    pub fn is_player_turn(&self) -> bool {
        !self.finished() && self.game.turn() == self.player_colour
    }

    /// Whether this session shows live review (eval bar, coach panel, move
    /// reports and quality labels). Bot games return false.
    pub fn live_review(&self) -> bool {
        self.mode.live_review()
    }

    /// True once either the rules or the session has decided the game.
    pub fn finished(&self) -> bool {
        self.session.is_some() || self.game.end().is_some()
    }

    /// The result token, including session results.
    pub fn result(&self) -> &'static str {
        match self.session {
            Some(end) => end.result(),
            None => self.game.result_token(),
        }
    }

    /// The PGN `Termination` value.
    pub fn termination(&self) -> &'static str {
        match self.session {
            Some(SessionEnd::Timeout(_)) => "time forfeit",
            Some(SessionEnd::Resigned(_)) => "abandoned",
            _ => "normal",
        }
    }

    /// What the board accepts this frame.
    fn mode(&self) -> Mode {
        if self.finished() || self.browse_ply.is_some() {
            Mode::Locked
        } else if self.is_player_turn() {
            Mode::Play {
                player: self.player_colour,
            }
        } else {
            Mode::Premove {
                player: self.player_colour,
            }
        }
    }

    /// 0.0 with plenty of time, 1.0 with the flag about to fall.
    fn time_pressure(&self) -> f32 {
        if self.clock.is_untimed() {
            return 0.0;
        }
        let left = self.clock.remaining(self.game.turn()).max(0) as f32;
        (1.0 - left / 30_000.0).clamp(0.0, 1.0)
    }

    fn mark_turn(&mut self) {
        if self.game.turn() != self.player_colour {
            return;
        }
        let ply = self.game.ply();
        let snapshot = self.clock.snapshot();
        match self.marks.last_mut() {
            Some(last) if last.ply == ply => last.clock = snapshot,
            _ => self.marks.push(TurnMark {
                ply,
                clock: snapshot,
            }),
        }
    }

    /// Settle the clocks after a move and describe the sound it makes.
    fn after_move(&mut self, mover: Color) -> SoundKind {
        let finished = self.finished();
        let sound = if finished {
            SoundKind::GameEnd
        } else if self.game.is_check() {
            SoundKind::Check
        } else if let Some(entry) = self.game.last_entry() {
            if entry.mv.is_castle() {
                SoundKind::Castle
            } else if chess_core::promotion_role(entry.mv).is_some() {
                SoundKind::Promotion
            } else if entry.mv.is_capture() {
                SoundKind::Capture
            } else {
                SoundKind::Move
            }
        } else {
            SoundKind::Move
        };
        self.clock.complete_move(mover);
        if finished {
            self.clock.stop();
        } else {
            self.clock.start(self.game.turn());
            self.mark_turn();
        }
        sound
    }

    /// Play one of the player's moves, with every session side effect.
    fn apply_player_move(
        &mut self,
        from: Square,
        to: Square,
        promotion: Option<Role>,
    ) -> Result<SoundKind, String> {
        if !self.is_player_turn() {
            return Err("it is not your turn".into());
        }
        let mv = self
            .game
            .find_move(from, to, promotion)
            .ok_or_else(|| format!("{from} to {to} is not a legal move in this position"))?;
        let fen_before = self.game.fen();
        let ply = self.game.ply();
        let pressure = self.time_pressure() > 0.0;
        let captured = review::is_capture(mv);
        let (played_from, played_to, record) = {
            let entry = self.game.play(mv).map_err(|e| e.to_string())?;
            (
                chess_core::move_from(entry.mv),
                chess_core::move_to(entry.mv),
                MoveRecord {
                    ply,
                    fen_before,
                    uci: entry.uci.clone(),
                    san: entry.san.clone(),
                    to: chess_core::move_to(entry.mv),
                    in_book: false,
                    time_pressure: pressure,
                    captured,
                },
            )
        };
        if let (Some(from), Some(to)) = (played_from, played_to) {
            self.board.note_move(from, to);
        }
        self.browse_ply = None;
        self.browse_game = None;
        self.hint_pending = None;
        self.hint_arrow = None;
        self.draw_pending = None;
        self.draw_eval_bot_cp = None;
        self.draw_message = None;
        if self.draw_cooldown > 0 {
            self.draw_cooldown -= 1;
        }
        self.coach.record(record);
        self.error = None;
        self.failures = 0;
        Ok(self.after_move(self.player_colour))
    }

    /// Play one legal move through the same path a click takes, so the
    /// developer screenshot harness shows the coach's real output instead of a
    /// bare position with no record behind it.
    pub(crate) fn harness_play(&mut self, from: Square, to: Square) -> Result<SoundKind, String> {
        self.apply_player_move(from, to, None)
    }

    /// Play an engine move given in UCI.
    fn apply_uci_move(&mut self, uci: &str, in_book: bool) -> Result<SoundKind, String> {
        let mover = self.game.turn();
        let fen_before = self.game.fen();
        let ply = self.game.ply();
        let pressure = self.time_pressure() > 0.0;
        let parsed_mv = chess_core::parse_uci(self.game.position(), uci);
        let captured = parsed_mv.is_some_and(review::is_capture);
        let (played_from, played_to, record) = {
            let entry = self
                .game
                .play_uci(uci)
                .map_err(|e| format!("engine move {uci} was rejected: {e}"))?;
            (
                chess_core::move_from(entry.mv),
                chess_core::move_to(entry.mv),
                MoveRecord {
                    ply,
                    fen_before,
                    uci: entry.uci.clone(),
                    san: entry.san.clone(),
                    to: chess_core::move_to(entry.mv),
                    in_book,
                    time_pressure: pressure,
                    captured,
                },
            )
        };
        if let (Some(from), Some(to)) = (played_from, played_to) {
            self.board.note_opponent_move(from, to);
        }
        self.browse_ply = None;
        self.browse_game = None;
        self.hint_pending = None;
        self.hint_arrow = None;
        self.draw_pending = None;
        self.draw_eval_bot_cp = None;
        self.draw_message = None;
        self.coach.record(record);
        self.error = None;
        self.failures = 0;
        Ok(self.after_move(mover))
    }

    /// Undo the opponent's reply and the player's last move, restoring the
    /// clock and the recorded history to that turn.
    fn takeback(&mut self) -> Result<(), String> {
        if self.finished() {
            return Err("the game is already over".into());
        }
        if !self.is_player_turn() {
            return Err("wait for the opponent's reply first".into());
        }
        let ply = self.game.ply();
        let target = ply
            .checked_sub(2)
            .ok_or("there is no move to take back yet")?;
        let mark = self
            .marks
            .iter()
            .rev()
            .find(|m| m.ply == target)
            .copied()
            .ok_or("no saved position to take back to")?;
        let taken = self.game.take_back(ply - target);
        if taken != ply - target {
            return Err("the move history could not be rewound".into());
        }
        self.clock.restore(mark.clock);
        if self.game.end().is_none() {
            self.clock.start(self.player_colour);
        }
        self.marks.retain(|m| m.ply <= target);
        self.coach.truncate(target);
        self.board.clear();
        if let Some(entry) = self.game.last_entry()
            && let (Some(from), Some(to)) = (
                chess_core::move_from(entry.mv),
                chess_core::move_to(entry.mv),
            )
        {
            self.board.note_move(from, to);
        }
        self.last_eval_white = None;
        self.browse_ply = None;
        self.browse_game = None;
        self.pending_go = None;
        self.eval_smooth = None;
        self.eval_smooth_at = None;
        self.hint_pending = None;
        self.hint_arrow = None;
        self.draw_pending = None;
        self.draw_eval_bot_cp = None;
        self.draw_message = None;
        self.error = None;
        self.low_time_tick = None;
        Ok(())
    }

    /// Point the board at a read-only history position. `None` returns to the
    /// live position. The highlight follows the position being viewed.
    pub fn set_browse_ply(&mut self, ply: Option<usize>) {
        let live = self.game.ply();
        let Some(mut target) = ply else {
            self.browse_ply = None;
            self.browse_game = None;
            self.board.last_move = self
                .game
                .last_entry()
                .and_then(|e| Some((chess_core::move_from(e.mv)?, chess_core::move_to(e.mv)?)));
            return;
        };
        target = target.min(live);
        if target >= live {
            self.set_browse_ply(None);
            return;
        }
        self.browse_ply = Some(target);
        let viewed = self.game.position_at(target);
        self.board.last_move = viewed
            .last_entry()
            .and_then(|e| Some((chess_core::move_from(e.mv)?, chess_core::move_to(e.mv)?)));
        self.browse_game = Some((target, viewed));
        self.board.cancel_interaction();
    }

    /// Step the history browser by whole plies; reaching the live ply snaps
    /// back to live.
    pub fn browse_step(&mut self, delta: isize) -> bool {
        let live = self.game.ply();
        let current = self.browse_ply.unwrap_or(live) as isize;
        let next = (current + delta).clamp(0, live as isize) as usize;
        if delta > 0 && next >= live {
            if self.browse_ply.is_none() {
                return false;
            }
            self.set_browse_ply(None);
            return true;
        }
        if self.browse_ply == Some(next) {
            return false;
        }
        self.set_browse_ply(Some(next));
        true
    }

    pub fn browse_home(&mut self) -> bool {
        if self.browse_ply == Some(0) {
            return false;
        }
        self.set_browse_ply(Some(0));
        true
    }

    pub fn browse_end(&mut self) -> bool {
        if self.browse_ply.is_none() {
            return false;
        }
        self.set_browse_ply(None);
        true
    }
}

pub fn draw(app: &mut App, ui: &mut egui::Ui, wood: bool) {
    let _span = tracing::trace_span!("live_screen").entered();
    // Marker for build/path verification and opt-in diagnostics for the live
    // screen. Off unless CT_LIVE_DEBUG is set, and never shown in the UI
    // otherwise (no ply, engine or weakening readouts in bot games).
    if std::env::var_os("CT_LIVE_DEBUG").is_some() {
        static MARKED: std::sync::atomic::AtomicBool =
            std::sync::atomic::AtomicBool::new(false);
        if !MARKED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            eprintln!("CHESSTLE_LIVE_SCREEN_V2 live_game::draw");
        }
    }
    // One monochrome theme serves every route; the `wood` flag is retained for
    // the legacy Screen 11 route signature.
    let _ = wood;
    let theme = app.theme().clone();
    if app.live.is_none() {
        app.live = Some(LiveGameState::new());
    }
    sync_pieces(app);
    sync_coach_settings(app);
    handle_engine_events(app);
    check_clock(app);
    resolve_premove(app);
    start_opponent_if_needed(app);
    start_coach_if_needed(app);
    pump_live_io(app);
    autosave_if_needed(app);
    ensure_saved_games(app);

    let opponent = app.engine.engine_info().map(|i| i.name.clone());
    let window = ui.ctx().content_rect();
    let (board_side, panel_w, _collapsed) =
        crate::theme::live_layout(window.width(), window.height());
    let area = ui.available_rect_before_wrap();
    let margin_y = crate::theme::LIVE_MARGIN_Y;
    let gap = crate::theme::LIVE_GAP;
    let panel_right = window.right() - gap;
    let panel_left = panel_right - panel_w;
    let panel_rect = egui::Rect::from_min_max(
        egui::pos2(panel_left, area.top() + margin_y),
        egui::pos2(panel_right, area.bottom() - margin_y),
    );
    let region_left = area.left() + gap;
    let region_right = (panel_left - gap).max(region_left);
    let col_left = region_left + ((region_right - region_left - board_side) * 0.5).max(0.0);
    let col_h = 2.0 * crate::theme::LIVE_STRIP_H
        + 2.0 * crate::theme::LIVE_STRIP_GAP
        + board_side;
    let col_top = area.top() + ((area.height() - col_h) * 0.5).max(0.0);
    let col_rect = egui::Rect::from_min_size(
        egui::pos2(col_left, col_top),
        egui::vec2(board_side, col_h),
    );

    let mut action = None;
    let mut command = None;

    let mut column_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("live-board-column")
            .max_rect(col_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    column_ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
    draw_board_column(app, &mut column_ui, &theme, &opponent, board_side, &mut action);

    let mut panel_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("live-side-panel")
            .max_rect(panel_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    panel_ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
    draw_side_panel(app, &mut panel_ui, &theme, panel_rect, &mut command);

    if let Some(action) = action {
        match action {
            BoardAction::Move {
                from,
                to,
                promotion,
            } => play_player_move(app, from, to, promotion),
            BoardAction::Promote { .. } => {}
        }
    }

    if let Some(command) = command {
        match command {
            GameCommand::Resign => {
                let colour = app
                    .live
                    .as_ref()
                    .map(|s| s.player_colour)
                    .unwrap_or(Color::White);
                end_session(app, SessionEnd::Resigned(colour));
            }
            GameCommand::Draw => offer_draw(app),
            GameCommand::SavePgn => export_pgn(app, ui),
            GameCommand::Review(id) => open_game_review(app, ui.ctx(), id),
            GameCommand::NewGame => {
                let bot = app.opponent.clone();
                let mode = app.live.as_ref().map(|s| s.mode).unwrap_or(GameMode::Bot);
                app.open_game_setup_mode(bot, mode, ui.ctx());
            }
            GameCommand::ToggleAppearance => {
                crate::ui::screens::appearance::toggle(ui.ctx());
            }
        }
    }

    // The appearance & sounds drawer floats over the side panel while open.
    crate::ui::screens::appearance::draw(app, ui.ctx(), &theme);

    // A pending promotion is drawn as a small floating chooser over the board.
    let promotion = app.live.as_ref().and_then(|s| s.board.pending_promotion);
    if let Some((from, to)) = promotion {
        let anchor = app
            .live
            .as_ref()
            .and_then(|s| s.board.last_rect)
            .map(|r| r.center())
            .unwrap_or_else(|| window.center());
        let ctx = ui.ctx().clone();
        let chosen: Option<Role> = match app.live.as_mut() {
            Some(state) => {
                let area = egui::Area::new(egui::Id::unique("live-promotion-chooser"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(anchor - egui::vec2(110.0, 28.0))
                    .show(&ctx, |ui| {
                        egui::Frame::NONE
                            .fill(theme.surface.c())
                            .stroke(egui::Stroke::new(1.0, theme.border.c()))
                            .corner_radius(egui::CornerRadius::same(theme.radius.min(20.0) as u8))
                            .inner_margin(egui::Margin::same(10))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    board::promotion_picker(
                                        ui,
                                        &theme,
                                        &mut state.pieces,
                                        state.game.turn(),
                                        46.0,
                                    )
                                })
                                .inner
                            })
                            .inner
                    });
                area.inner
            }
            None => None,
        };
        if let Some(role) = chosen {
            if let Some(state) = app.live.as_mut() {
                state.board.pending_promotion = None;
            }
            play_player_move(app, from, to, Some(role));
        }
    }

    autosave_if_finished(app);
    autosave_if_needed(app);
    pump_live_io(app);
}

fn draw_board_column(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    engine_name: &Option<String>,
    board_side: f32,
    action: &mut Option<BoardAction>,
) {
    let board_theme = app.board_theme();
    let Some(state) = app.live.as_ref() else {
        return;
    };
    let player_name = app
        .active_profile()
        .map(|p| p.player_name().to_string())
        .unwrap_or_else(|| "Player".into());
    let opponent_name = app
        .opponent
        .as_ref()
        .map(|b| b.name.clone())
        .or_else(|| engine_name.clone())
        .unwrap_or_else(|| "Stockfish".into());
    let opponent_detail = detail_for(app);
    let opponent_short = match &app.opponent {
        Some(bot) => bot.chesscom.to_string(),
        None => "Full strength".into(),
    };
    let player_short = app
        .active_profile()
        .and_then(|p| p.chesscom_rating.or(p.lichess_rating))
        .map(|r| r.to_string())
        .unwrap_or_else(|| "Unrated".into());
    let (player_name, opponent_name) = if state.flip {
        (player_name, opponent_name)
    } else {
        (player_name, opponent_name)
    };

    let engine_colour = if state.player_colour == Color::White {
        Color::Black
    } else {
        Color::White
    };
    let timed = !state.clock.is_untimed();
    let finished = state.finished();
    let engine_to_move = !finished && state.game.turn() == engine_colour;
    let player_to_move = !finished && state.game.turn() == state.player_colour;
    let opponent_thinking = engine_to_move && state.thinking;
    let opponent_clock = if timed {
        state.clock.display(engine_colour)
    } else {
        "∞".into()
    };
    let player_clock = if timed {
        state.clock.display(state.player_colour)
    } else {
        "∞".into()
    };
    let opponent_flagged = timed && state.clock.remaining(engine_colour) <= 0;
    let player_flagged = timed && state.clock.remaining(state.player_colour) <= 0;

    let (strip_rect, _) = ui.allocate_exact_size(
        egui::vec2(board_side, crate::theme::LIVE_STRIP_H),
        egui::Sense::hover(),
    );
    draw_player_strip(
        ui,
        theme,
        strip_rect,
        &opponent_name,
        &opponent_short,
        &opponent_detail,
        &opponent_clock,
        engine_to_move,
        opponent_thinking,
        opponent_flagged,
    );
    ui.add_space(crate::theme::LIVE_STRIP_GAP);

    let Some(state) = app.live.as_mut() else {
        return;
    };
    let mode = state.mode();
    let live_review = state.live_review();
    let mut overlay = if live_review {
        coach_overlay(state)
    } else {
        BoardOverlay {
            blindfold: state.blindfold,
            ..BoardOverlay::default()
        }
    };
    if !live_review {
        overlay.arrow = None;
        overlay.marks.clear();
        overlay.highlights.clear();
        overlay.arrows.clear();
    }
    overlay.animate = !app.perf.reduced_motion && app.perf.animations;
    if state.browse_ply.is_some() {
        overlay.arrow = None;
        overlay.marks.clear();
    }
    if let Some(ply) = state.browse_ply
        && state.browse_game.as_ref().map(|(p, _)| *p) != Some(ply)
    {
        let game = state.game.position_at(ply);
        state.browse_game = Some((ply, game));
    }
    let shown = match state.browse_ply {
        Some(_) => state
            .browse_game
            .as_ref()
            .map(|(_, game)| game)
            .unwrap_or(&state.game),
        None => &state.game,
    };
    let (_, got) = board::show(
        ui,
        &board_theme,
        &mut state.pieces,
        shown,
        state.flip,
        board_side,
        &mut state.board,
        &overlay,
        mode,
    );
    if got.is_some() {
        *action = got;
    }
    ui.add_space(crate::theme::LIVE_STRIP_GAP);
    let (strip_rect, _) = ui.allocate_exact_size(
        egui::vec2(board_side, crate::theme::LIVE_STRIP_H),
        egui::Sense::hover(),
    );
    draw_player_strip(
        ui,
        theme,
        strip_rect,
        &player_name,
        &player_short,
        &player_name,
        &player_clock,
        player_to_move,
        false,
        player_flagged,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_player_strip(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    rect: egui::Rect,
    name: &str,
    short: &str,
    tooltip: &str,
    clock: &str,
    active: bool,
    thinking: bool,
    flagged: bool,
) {
    let painter = ui.painter_at(rect);
    let avatar_r = crate::theme::LIVE_AVATAR_PX;
    let avatar_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 2.0, rect.center().y - avatar_r * 0.5),
        egui::vec2(avatar_r, avatar_r),
    );
    painter.circle_filled(
        avatar_rect.center(),
        avatar_r * 0.5,
        theme.surface_3.c(),
    );
    painter.circle_stroke(
        avatar_rect.center(),
        avatar_r * 0.5,
        egui::Stroke::new(1.0, theme.border.c()),
    );
    let initial: String = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into());
    painter.text(
        avatar_rect.center(),
        egui::Align2::CENTER_CENTER,
        initial,
        fonts::heading(14.0),
        theme.text.c(),
    );

    let clock_w = crate::theme::LIVE_CLOCK_W;
    let right_area = rect.right() - clock_w - 8.0;
    let text_left = avatar_rect.right() + crate::theme::LIVE_STRIP_AVATAR_GAP;
    let name_font = fonts::heading(crate::theme::LIVE_STRIP_NAME_SIZE);
    let short_font = egui::FontId::proportional(crate::theme::LIVE_STRIP_SUB_SIZE);
    let name_line_h = crate::theme::LIVE_STRIP_NAME_LINE_H;
    let sub_line_h = crate::theme::LIVE_STRIP_SUB_LINE_H;
    let line_gap = crate::theme::LIVE_STRIP_LINE_GAP;
    // Leave room for the thinking dot slot so long names never run into it or
    // the clock box.
    let max_text_w = (right_area - 16.0 - text_left).max(0.0);
    let (name_galley, name_elided) =
        elided_galley(&painter, name, name_font, theme.text.c(), max_text_w);
    let has_sub = !short.trim().is_empty();
    let (short_galley, short_elided) = if has_sub {
        elided_galley(&painter, short, short_font, theme.text_dim.c(), max_text_w)
    } else {
        (painter.layout_no_wrap(String::new(), short_font, theme.text_dim.c()), false)
    };
    // One vertically centered text block built from fixed line-height boxes:
    // name box + 2px gap + sublabel box = 38px inside the 48px strip.
    let total_h = if has_sub {
        name_line_h + line_gap + sub_line_h
    } else {
        name_line_h
    };
    let block_top = rect.center().y - total_h * 0.5;
    let name_top = block_top;
    let name_y = name_top + (name_line_h - name_galley.size().y) * 0.5;
    let block_clip = egui::Rect::from_min_size(
        egui::pos2(text_left, block_top),
        egui::vec2(max_text_w, total_h),
    );
    let text_painter = painter.with_clip_rect(block_clip);
    text_painter.galley(
        egui::pos2(text_left, name_y),
        name_galley,
        theme.text.c(),
    );
    if has_sub {
        let sub_top = name_top + name_line_h + line_gap;
        let sub_y = sub_top + (sub_line_h - short_galley.size().y) * 0.5;
        text_painter.galley(
            egui::pos2(text_left, sub_y),
            short_galley,
            theme.text_dim.c(),
        );
    }
    let name_rect = egui::Rect::from_min_size(
        egui::pos2(text_left, block_top),
        egui::vec2(max_text_w, total_h),
    );

    // Fixed-size thinking slot: a small pulsing dot when the engine searches.
    let dot_rect = egui::Rect::from_center_size(
        egui::pos2(right_area - 8.0, rect.center().y),
        egui::vec2(12.0, 12.0),
    );
    if thinking {
        let t = ui.input(|i| i.time);
        let pulse = 0.5 + 0.5 * (t * 4.0).sin() as f32;
        painter.circle_filled(
            dot_rect.center(),
            3.5,
            theme.accent.with_alpha((90.0 + 130.0 * pulse) as u8),
        );
        ui.ctx().request_repaint_after(Duration::from_millis(60));
    }

    let clock_rect = egui::Rect::from_min_size(
        egui::pos2(rect.right() - clock_w, rect.center().y - 17.0),
        egui::vec2(clock_w, 34.0),
    );
    let radius = egui::CornerRadius::same(8);
    if active {
        painter.rect_filled(clock_rect, radius, theme.accent.c());
    } else {
        painter.rect_filled(clock_rect, radius, theme.surface_2.c());
        painter.rect_stroke(
            clock_rect,
            radius,
            egui::Stroke::new(1.0, theme.border.c()),
            egui::StrokeKind::Inside,
        );
    }
    let clock_colour = if flagged {
        theme.bad.c()
    } else if active {
        theme.on_accent()
    } else {
        theme.text.c()
    };
    painter.text(
        clock_rect.center(),
        egui::Align2::CENTER_CENTER,
        clock,
        fonts::mono(crate::theme::LIVE_CLOCK_FONT),
        clock_colour,
    );

    let resp = ui.interact(
        egui::Rect::from_min_max(name_rect.min, egui::pos2(right_area, name_rect.max.y)),
        ui.scope_id().with(("live-strip-name", name)),
        egui::Sense::hover(),
    );
    let mut hover = name.to_owned();
    if !tooltip.is_empty() && tooltip != name {
        hover.push('\n');
        hover.push_str(tooltip);
    }
    if name_elided || short_elided || !hover.is_empty() {
        resp.on_hover_text(hover);
    }
}

/// Lay out one line of text, trimming it with a trailing ellipsis if it is
/// wider than `max_w`. Returns the galley and whether it was truncated.
fn elided_galley(
    painter: &egui::Painter,
    text: &str,
    font: egui::FontId,
    colour: egui::Color32,
    max_w: f32,
) -> (std::sync::Arc<egui::Galley>, bool) {
    let full = painter.layout_no_wrap(text.to_owned(), font.clone(), colour);
    if full.size().x <= max_w {
        return (full, false);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    let mut best = painter.layout_no_wrap("…".to_owned(), font.clone(), colour);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        let galley = painter.layout_no_wrap(candidate, font.clone(), colour);
        if galley.size().x <= max_w {
            best = galley;
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    (best, true)
}

/// Compact live-coach readout (evaluation, best line, latest note). Shown
/// only for coach games; bot games return early from `GameMode::live_review`.
fn coach_panel(ui: &mut egui::Ui, theme: &crate::theme::Theme, state: &LiveGameState) {
    let mut shown = false;
    if let Some(eval) = state.coach.eval_at(state.game.ply())
        && let Some(score) = eval.score()
    {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Coach")
                    .font(fonts::heading(10.5))
                    .color(theme.text_dim.c()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::chip(
                    ui,
                    theme,
                    &format!("eval {}", score_text(score, state.game.turn())),
                    theme.text_dim.c(),
                );
            });
        });
        if let Some(line) = eval.best() {
            let pv = pv_san(state.game.position(), &line.pv, 4);
            if !pv.is_empty() {
                ui.label(
                    RichText::new(pv.join(" "))
                        .font(fonts::mono(10.5))
                        .color(theme.text_dim.c()),
                );
            }
        }
        shown = true;
    }
    if let Some(report) = state.coach.reports().last() {
        if let Some(paragraph) = report.note.paragraphs().first() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let _ = crate::ui::badges::badge(ui, report.class, 15.0);
                ui.label(
                    RichText::new(paragraph)
                        .font(egui::FontId::proportional(11.0))
                        .color(theme.text_dim.c()),
                );
            });
        }
        shown = true;
    }
    if shown {
        ui.add_space(8.0);
    }
}

fn draw_side_panel(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    rect: egui::Rect,
    command: &mut Option<GameCommand>,
) {
    let painter = ui.painter_at(rect);
    let radius = egui::CornerRadius::same(theme.radius.min(20.0) as u8);
    painter.rect_filled(rect, radius, theme.surface.c());
    painter.rect_stroke(
        rect,
        radius,
        egui::Stroke::new(1.0, theme.border.c()),
        egui::StrokeKind::Inside,
    );
    let pad = crate::theme::LIVE_PANEL_PAD;
    let inner = rect.shrink(pad);
    let mut panel = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("live-panel-inner")
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    panel.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
    if rect.width() <= crate::theme::LIVE_PANEL_COLLAPSED + 1.0 {
        draw_collapsed_panel(app, &mut panel, theme, rect, command);
        return;
    }
    let Some(state) = app.live.as_ref() else {
        return;
    };
    let finished = state.finished();
    let saved = state.saved_id;
    let saving = state.save_job.is_some();
    let mut local_command = None;
    if std::env::var_os("CT_LIVE_DEBUG").is_some() {
        let mode = match state.mode {
            GameMode::Bot => "bot",
            GameMode::Coach => "coach",
        };
        panel.label(
            RichText::new(format!("debug · {} · ply {}", mode, state.game.ply()))
                .font(fonts::mono(10.0))
                .color(theme.text_dim.c()),
        );
        panel.add_space(4.0);
    }

    if finished {
        let result_line = format!("{} · {}", state.result(), result_reason(state));
        panel.label(
            RichText::new("Game over")
                .font(fonts::heading(11.0))
                .color(theme.text_dim.c()),
        );
        panel.add_space(4.0);
        panel.label(
            RichText::new(result_line)
                .font(fonts::heading(15.0))
                .color(theme.text.c()),
        );
        panel.add_space(10.0);
        panel.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            match saved.filter(|_| !saving) {
                Some(id) => {
                    if widgets::button(ui, theme, "Review game", ButtonKind::Primary).clicked() {
                        local_command = Some(GameCommand::Review(id));
                    }
                }
                None => {
                    let _ = widgets::disabled_button(ui, theme, "Review game");
                }
            }
            if widgets::button(ui, theme, "New game", ButtonKind::Secondary).clicked() {
                local_command = Some(GameCommand::NewGame);
            }
        });
        panel.add_space(12.0);
    } else {
        let ucis = state.game.uci_history();
        if let Some(opening) = crate::learn::options::identify(&ucis) {
            panel.horizontal(|ui| {
                ui.label(
                    RichText::new(opening.name)
                        .font(fonts::heading(13.0))
                        .color(theme.text.c()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(opening.eco)
                            .font(fonts::mono(10.5))
                            .color(theme.text_dim.c()),
                    );
                });
            });
            panel.add_space(8.0);
        }
        // Live coach readouts exist only in coach games, never in bot games.
        if state.mode.live_review() {
            coach_panel(&mut panel, theme, state);
        }
        // Move list fills the space between the opening row and bottom controls.
        let bottom_h = crate::theme::LIVE_STATUS_H
            + 8.0
            + crate::theme::LIVE_ACTION_ROW_H
            + 8.0
            + 32.0;
        let moves_h = (panel.available_height() - bottom_h).max(40.0);
        let current_ply = state.browse_ply.unwrap_or(state.game.ply());
        let pairs = state.game.move_pairs();
        if !pairs.is_empty() {
            egui::ScrollArea::vertical()
                .id_salt("live-move-list")
                .max_height(moves_h)
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(&mut panel, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let avail_w = ui.available_width();
                    let num_w = 28.0;
                    let cell_w = ((avail_w - num_w - 12.0) * 0.5).max(40.0);
                    for (n, white, black) in pairs {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.allocate_ui_with_layout(
                                egui::vec2(num_w, crate::theme::LIVE_MOVE_ROW_H),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(format!("{n}."))
                                            .font(fonts::mono(11.0))
                                            .color(theme.text_dim.c()),
                                    );
                                },
                            );
                            let base = (n as usize - 1) * 2;
                            move_panel_cell(
                                ui,
                                theme,
                                white,
                                cell_w,
                                current_ply == base + 1,
                            );
                            move_panel_cell(
                                ui,
                                theme,
                                black,
                                cell_w,
                                current_ply == base + 2,
                            );
                        });
                    }
                });
        } else {
            panel.add_space(4.0);
        }
    }

    // Bottom controls pinned to the bottom of the panel.
    let controls_h = crate::theme::LIVE_STATUS_H
        + 8.0
        + crate::theme::LIVE_ACTION_ROW_H
        + 8.0
        + 32.0;
    let used = panel.min_rect().height();
    let spare = (inner.height() - used - controls_h).max(0.0);
    panel.add_space(spare);

    let draw_message = app
        .live
        .as_ref()
        .and_then(|s| s.draw_message.clone())
        .or_else(|| app.live.as_ref().and_then(|s| s.error.clone()));
    let confirm = app
        .live
        .as_ref()
        .is_some_and(|s| s.confirm_resign && !s.finished());
    let (can_draw, draw_pending) = app
        .live
        .as_ref()
        .map(|s| {
            (
                !s.finished()
                    && s.is_player_turn()
                    && s.draw_pending.is_none()
                    && s.draw_cooldown == 0,
                s.draw_pending.is_some() || s.draw_cooldown > 0,
            )
        })
        .unwrap_or((false, false));

    // Status line: fixed height above the action row. It holds the draw
    // answer, errors, or the resign confirmation.
    let (status_rect, _) = panel.allocate_exact_size(
        egui::vec2(panel.available_width(), crate::theme::LIVE_STATUS_H),
        egui::Sense::hover(),
    );
    if confirm {
        let mut confirm_now = false;
        let mut cancel = false;
        let mut row = panel.new_child(
            egui::UiBuilder::new()
                .max_rect(status_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        row.label(
            RichText::new("Resign this game?")
                .font(fonts::heading(12.0))
                .color(theme.text.c()),
        );
        row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if mini_button(ui, theme, "Confirm", true) {
                confirm_now = true;
            }
            if mini_button(ui, theme, "Cancel", false) {
                cancel = true;
            }
        });
        if let Some(state) = app.live.as_mut() {
            if confirm_now {
                state.confirm_resign = false;
            }
            if cancel {
                state.confirm_resign = false;
            }
        }
        if confirm_now {
            local_command = Some(GameCommand::Resign);
        }
    } else if let Some(message) = draw_message {
        let (label, colour) = if let Some(state) = app.live.as_ref()
            && state.error.is_some()
            && state.draw_message.is_none()
        {
            (message, theme.bad.c())
        } else {
            (message, theme.text_dim.c())
        };
        panel.allocate_ui_with_layout(
            egui::vec2(panel.available_width(), 0.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(label)
                            .font(egui::FontId::proportional(11.5))
                            .color(colour),
                    )
                    .truncate(),
                );
            },
        );
    }

    if !finished {
        panel.add_space(4.0);
    }
    let action_row_h = crate::theme::LIVE_ACTION_ROW_H;
    let (action_rect, _) = panel.allocate_exact_size(
        egui::vec2(panel.available_width(), action_row_h),
        egui::Sense::hover(),
    );
    if !finished {
        let mut row = panel.new_child(
            egui::UiBuilder::new()
                .max_rect(action_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        row.spacing_mut().item_spacing.x = 8.0;
        let resign_enabled = !confirm;
        if action_icon_button(&mut row, theme, "flag", "Resign", resign_enabled, 38.0) {
            if let Some(state) = app.live.as_mut() {
                state.confirm_resign = !state.confirm_resign;
            }
        }
        if half_icon_button(
            &mut row,
            theme,
            "Offer draw",
            can_draw && !draw_pending,
            38.0,
        ) {
            local_command = Some(GameCommand::Draw);
        }
    }
    panel.add_space(4.0);
    let (small_rect, _) = panel.allocate_exact_size(
        egui::vec2(panel.available_width(), 32.0),
        egui::Sense::hover(),
    );
    {
        let mut row = panel.new_child(
            egui::UiBuilder::new()
                .max_rect(small_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        row.spacing_mut().item_spacing.x = 6.0;
        if icon_text_button(&mut row, theme, "download", "Download PGN") {
            local_command = Some(GameCommand::SavePgn);
        }
        row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if action_icon_button(ui, theme, "cog", "Appearance & sounds", true, 30.0) {
                local_command = Some(GameCommand::ToggleAppearance);
            }
        });
    }

    if local_command.is_some() {
        *command = local_command;
    }
}

/// Icon-only panel used when the window is too narrow to keep the full panel
/// without shrinking the board. Resign, draw, download and cog remain.
fn draw_collapsed_panel(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    rect: egui::Rect,
    command: &mut Option<GameCommand>,
) {
    let Some(state) = app.live.as_ref() else {
        return;
    };
    let finished = state.finished();
    let confirm = state.confirm_resign && !finished;
    let can_draw = !finished
        && state.is_player_turn()
        && state.draw_pending.is_none()
        && state.draw_cooldown == 0;
    let draw_pending = state.draw_pending.is_some() || state.draw_cooldown > 0;
    let mut local = None;
    let mut column = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("live-panel-collapsed")
            .max_rect(rect.shrink2(egui::vec2(9.0, 14.0)))
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    column.spacing_mut().item_spacing = egui::vec2(0.0, 10.0);
    if !finished {
        if action_icon_button(
            &mut column,
            theme,
            "flag",
            if confirm { "Confirm resign" } else { "Resign" },
            true,
            38.0,
        ) {
            if confirm {
                if let Some(state) = app.live.as_mut() {
                    state.confirm_resign = false;
                }
                local = Some(GameCommand::Resign);
            } else if let Some(state) = app.live.as_mut() {
                state.confirm_resign = true;
            }
        }
        if half_icon_button(
            &mut column,
            theme,
            "Offer draw",
            can_draw && !draw_pending,
            38.0,
        ) {
            local = Some(GameCommand::Draw);
        }
    }
    if action_icon_button(&mut column, theme, "download", "Download PGN", true, 34.0) {
        local = Some(GameCommand::SavePgn);
    }
    if action_icon_button(
        &mut column,
        theme,
        "cog",
        "Appearance & sounds",
        true,
        34.0,
    ) {
        local = Some(GameCommand::ToggleAppearance);
    }
    if local.is_some() {
        *command = local;
    }
}

fn move_panel_cell(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    entry: Option<&chess_core::Entry>,
    width: f32,
    active: bool,
) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(width, crate::theme::LIVE_MOVE_ROW_H),
        egui::Sense::hover(),
    );
    let Some(entry) = entry else {
        return;
    };
    if active {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(2.0, 1.0)),
            egui::CornerRadius::same(6),
            theme.accent.c(),
        );
    }
    let colour = if active {
        theme.on_accent()
    } else {
        theme.text.c()
    };
    ui.painter().text(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &entry.san,
        fonts::mono(12.0),
        colour,
    );
}

fn mini_button(ui: &mut egui::Ui, theme: &crate::theme::Theme, label: &str, primary: bool) -> bool {
    let colour = if primary {
        theme.on_accent()
    } else {
        theme.text_dim.c()
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::heading(11.0), colour);
    let size = egui::vec2(galley.size().x + 16.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let fill = if primary {
        theme.accent.c()
    } else if response.hovered() {
        theme.surface_3.c()
    } else {
        theme.surface_2.c()
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(6), fill);
    ui.painter().galley(
        rect.center() - galley.size() / 2.0,
        galley,
        colour,
    );
    response.clicked()
}

/// The offer-draw action: a compact "1/2" glyph in the same hit area as the
/// other action icons.
fn half_icon_button(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    tooltip: &str,
    enabled: bool,
    size: f32,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let hovered = enabled && response.hovered();
    if hovered {
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(8),
            theme.surface_3.c(),
        );
    }
    let colour = if enabled {
        if hovered { theme.text.c() } else { theme.text_dim.c() }
    } else {
        theme.text_dim.c().gamma_multiply(0.45)
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "1/2",
        fonts::mono(11.0),
        colour,
    );
    let response = response.on_hover_text(tooltip);
    enabled && response.clicked()
}

fn action_icon_button(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    icon: &str,
    tooltip: &str,
    enabled: bool,
    size: f32,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let hovered = enabled && response.hovered();
    if hovered {
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(8),
            theme.surface_3.c(),
        );
    }
    let colour = if enabled {
        if hovered { theme.text.c() } else { theme.text_dim.c() }
    } else {
        theme.text_dim.c().gamma_multiply(0.45)
    };
    let icon_rect = egui::Rect::from_center_size(rect.center(), egui::vec2(20.0, 20.0));
    crate::assets::icons::paint(ui, icon, icon_rect, colour);
    let response = response.on_hover_text(tooltip);
    enabled && response.clicked()
}

fn icon_text_button(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    icon: &str,
    label: &str,
) -> bool {
    let font = egui::FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, theme.text_dim.c());
    let size = egui::vec2(galley.size().x + 36.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(6),
            theme.surface_3.c(),
        );
    }
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        egui::vec2(16.0, 16.0),
    );
    crate::assets::icons::paint(ui, icon, icon_rect, theme.text_dim.c());
    ui.painter().galley(
        egui::pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0),
        galley,
        theme.text_dim.c(),
    );
    response.clicked()
}

/// The outcome from the player's point of view.
#[cfg_attr(not(test), allow(dead_code))]
fn result_outcome(state: &LiveGameState) -> &'static str {
    match state.result() {
        "1-0" if state.player_colour == Color::White => "You win",
        "1-0" => "You lose",
        "0-1" if state.player_colour == Color::Black => "You win",
        "0-1" => "You lose",
        "1/2-1/2" => "Draw",
        _ => "Game over",
    }
}

/// Why the game ended, in one short line.
fn result_reason(state: &LiveGameState) -> String {
    if let Some(end) = state.session {
        return match end {
            SessionEnd::Resigned(colour) => format!("{} resigned", colour_name(colour)),
            SessionEnd::Timeout(colour) => format!("{} lost on time", colour_name(colour)),
            SessionEnd::DrawAgreed => "Draw agreed".into(),
        };
    }
    match state.game.end() {
        Some(chess_core::GameEnd::Checkmate { winner }) => {
            format!("{} wins by checkmate", colour_name(winner))
        }
        Some(chess_core::GameEnd::Stalemate) => "Draw by stalemate".into(),
        Some(chess_core::GameEnd::InsufficientMaterial) => {
            "Draw by insufficient material".into()
        }
        Some(chess_core::GameEnd::ThreefoldRepetition) => "Draw by repetition".into(),
        Some(chess_core::GameEnd::FiftyMoveRule) => "Draw by the fifty-move rule".into(),
        None => "Game over".into(),
    }
}

/// What the game card asked the caller to do after its buttons are drawn.
enum GameCommand {
    Resign,
    Draw,
    SavePgn,
    Review(i64),
    NewGame,
    ToggleAppearance,
}

/// Open a finished bot game in Game Review. Nothing in a bot game runs review
/// until the player presses Review game.
fn open_game_review(app: &mut App, ctx: &egui::Context, id: i64) {
    if app.review.is_none() {
        app.review = Some(ReviewScreen::default());
    }
    if let Some(mut screen) = app.review.take() {
        screen.auto_selected = true;
        screen.open_game(app, id);
        app.review = Some(screen);
    }
    app.navigate(Route::GameReview, ctx);
}

/// Re-render the board's piece textures when the profile changed its set.
fn sync_pieces(app: &mut App) {
    let revision = app.pieces_revision;
    let sources = app.piece_sources();
    let Some(state) = app.live.as_mut() else {
        return;
    };
    if state.pieces_rev != Some(revision) {
        state.pieces.set_sources(sources);
        state.pieces_rev = Some(revision);
    }
}

/// End the game for a reason the rules cannot express.
fn end_session(app: &mut App, end: SessionEnd) {
    app.engine.stop(EngineRole::Opponent);
    let label = end.label();
    if let Some(state) = app.live.as_mut() {
        if state.session.is_some() {
            return;
        }
        state.opponent_request = None;
        state.pending_go = None;
        state.thinking = false;
        state.candidates.clear();
        state.clock.stop();
        state.session = Some(end);
        state.confirm_resign = false;
        state.draw_pending = None;
        state.draw_eval_bot_cp = None;
        if !matches!(end, SessionEnd::DrawAgreed) {
            state.draw_message = None;
        }
    }
    app.sound.play(SoundKind::GameEnd);
    app.toast(label, false);
}

/// The side to move has run out of time, if any.
fn check_clock(app: &mut App) {
    let flagged = app.live.as_ref().and_then(|s| {
        if s.finished() {
            return None;
        }
        s.clock.flagged(s.game.turn())
    });
    if let Some(side) = flagged {
        end_session(app, SessionEnd::Timeout(side));
        return;
    }
    // Low-time tick: once per whole second below ten seconds on the active
    // clock. Only fires while the game is live.
    let bucket = app.live.as_ref().and_then(|s| {
        if s.finished() || s.clock.is_untimed() {
            return None;
        }
        let remaining = s.clock.remaining(s.game.turn());
        if remaining <= 0 {
            None
        } else if remaining <= 10_000 {
            Some(((remaining + 999) / 1000) as u32)
        } else {
            Some(0)
        }
    });
    let mut tick = false;
    if let Some(state) = app.live.as_mut() {
        if let Some(seconds) = bucket
            && seconds > 0
            && state.low_time_tick != Some(seconds)
        {
            tick = true;
        }
        state.low_time_tick = bucket;
    }
    if tick {
        app.sound.play(SoundKind::LowTime);
    }
}

/// Execute a queued premove once it is the player's turn again.
///
/// The pair was never validated, so it is looked up now. When it is not legal
/// in the new position it is discarded and the player is told why; dropping it
/// without a word would look like the move was simply ignored.
fn resolve_premove(app: &mut App) {
    let queued = app.live.as_mut().and_then(|s| {
        if s.finished() || !s.is_player_turn() {
            return None;
        }
        s.board.premove.take()
    });
    let Some((from, to)) = queued else {
        return;
    };
    let mut sound = None;
    let mut discarded = false;
    if let Some(state) = app.live.as_mut() {
        let promotion = if state.game.find_move(from, to, Some(Role::Queen)).is_some() {
            Some(Role::Queen)
        } else if state.game.find_move(from, to, None).is_some() {
            None
        } else {
            discarded = true;
            None
        };
        if !discarded {
            match state.apply_player_move(from, to, promotion) {
                Ok(played) => sound = Some(played),
                Err(_) => discarded = true,
            }
        }
    }
    if let Some(sound) = sound {
        app.sound.play(sound);
    }
    if discarded {
        app.toast(
            "Premove discarded: it is not legal in the new position",
            false,
        );
    }
}

/// Offer a draw to the bot. A fresh short search evaluates the current
/// position asynchronously; its answer is resolved in `handle_engine_events`,
/// so the interface never waits on the engine and the layout never shifts.
fn offer_draw(app: &mut App) {
    let Some(state) = app.live.as_ref() else {
        return;
    };
    if state.finished() || !state.is_player_turn() {
        return;
    }
    if state.draw_pending.is_some() || state.draw_cooldown > 0 {
        return;
    }
    if !app.engine.is_ready(EngineRole::Coach) {
        if let Some(state) = app.live.as_mut() {
            state.draw_message = Some("The engine is still starting".into());
        }
        return;
    }
    let mut request = AnalyzeRequest::new(0, state.game.start().fen.clone());
    request.moves = state.game.uci_history();
    request.movetime_ms = Some(draw_offer::EVAL_MOVETIME_MS);
    request.multipv = Some(1);
    let ply = state.game.ply();
    let side_to_move_white = state.game.turn() == Color::White;
    let bot_white = state.player_colour == Color::Black;
    match app.engine.analyze(EngineRole::Coach, request) {
        Some(id) => {
            if let Some(state) = app.live.as_mut() {
                state.draw_pending = Some(DrawPending {
                    id,
                    ply,
                    side_to_move_white,
                    bot_white,
                });
                state.draw_eval_bot_cp = None;
                state.draw_message = Some("Considering the draw offer…".into());
                state.error = None;
            }
        }
        None => {
            if let Some(state) = app.live.as_mut() {
                state.draw_message = Some("The engine is not accepting work".into());
            }
        }
    }
}

/// Take back the player's last move and the opponent's reply.
pub fn take_back(app: &mut App) {
    let saved = app.live.as_ref().and_then(|s| s.saved_id);
    let outcome = app.live.as_mut().map(|s| s.takeback());
    match outcome {
        Some(Ok(())) => {
            if saved.is_some() {
                save_current(app);
            }
            app.toast("Took back the last two plies", false);
        }
        Some(Err(e)) => app.toast(e, true),
        None => {}
    }
}

/// The engine's identity line: all three ratings when a ladder bot is faced,
/// otherwise plain identification. Nothing here invents a fourth number.
fn detail_for(app: &App) -> String {
    match &app.opponent {
        Some(bot) => format!(
            "SF {} · Chess.com {} · FIDE {}{}",
            bot.stockfish_label(),
            bot.chesscom,
            bot.fide,
            if bot.calibrated { " · calibrated" } else { "" }
        ),
        None => app
            .engine
            .engine_info()
            .map(|i| format!("{} · full strength", i.name))
            .unwrap_or_else(|| "waiting for the engine".into()),
    }
}

/// White-relative score text, with mate shown as M rather than centipawns.
#[cfg_attr(not(test), allow(dead_code))]
fn score_text(score: Score, to_move: Color) -> String {
    match score {
        Score::Mate(0) => "#".into(),
        Score::Mate(n) => {
            let white = if to_move == Color::White { n } else { -n };
            if white > 0 {
                format!("M{white}")
            } else {
                format!("-M{}", -white)
            }
        }
        Score::Cp(cp) => {
            let white = if to_move == Color::White { cp } else { -cp };
            format!("{:+.2}", white as f32 / 100.0)
        }
    }
}
/// White's share of the expected score for the evaluation bar, from a score
/// that is relative to the side to move.
#[cfg_attr(not(test), allow(dead_code))]
fn white_eval_share(score: Score, to_move: Color) -> f32 {
    let cp = score.centipawns();
    let white_cp = if to_move == Color::White { cp } else { -cp };
    review::expectation(white_cp) as f32
}

/// Time constant of the evaluation-bar smoothing (seconds).
pub(crate) const EVAL_SMOOTH_TAU: f64 = 0.12;

/// Move the displayed share toward the new target without snapping, except
/// on the first frame, a stale gap or a new game.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn smooth_eval_share(current: Option<f32>, target: f32, dt: f64) -> f32 {
    match current {
        Some(value) if dt.is_finite() && dt > 0.0 && dt < 0.5 => {
            let k = (1.0 - (-dt / EVAL_SMOOTH_TAU).exp()) as f32;
            value + (target - value) * k
        }
        _ => target,
    }
}

/// Pair of colours the evaluation bar uses: the dark side and the light side,
/// both taken from the active theme rather than hard-coded literals.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn eval_bar_colours(theme: &crate::theme::Theme) -> (egui::Color32, egui::Color32) {
    (theme.surface_2.with_alpha(255), theme.text.with_alpha(255))
}

/// The hint arrow and the two most recent classification badges.
fn coach_overlay(state: &LiveGameState) -> BoardOverlay {
    let mut overlay = BoardOverlay {
        blindfold: state.blindfold,
        ..BoardOverlay::default()
    };
    // An on-demand hint arrow, only when this game allowed hints. It is set
    // by the Hint button and cleared on the next move.
    if state.mode.live_review()
        && state.allow_hints
        && !state.finished()
        && let Some((from, to)) = state.hint_arrow
    {
        overlay.arrow = Some((from, to));
    }
    // Bot games never show live review arrows or move-quality marks.
    if !state.live_review() {
        return overlay;
    }
    if state.coach.show_arrow
        && !state.finished()
        && state.is_player_turn()
        && let Some(uci) = state
            .coach
            .eval_at(state.game.ply())
            .and_then(|e| e.best_uci())
        && let Some(mv) = chess_core::parse_uci(state.game.position(), uci)
        && let (Some(from), Some(to)) = (chess_core::move_from(mv), chess_core::move_to(mv))
    {
        overlay.arrow = Some((from, to));
    }
    let mut shown = 0;
    for report in state.coach.reports().rev() {
        let Some(to) = report.to else {
            continue;
        };
        overlay.marks.push(board::BoardMark {
            from: report.from,
            to,
            class: report.class,
        });
        shown += 1;
        if shown == 2 {
            break;
        }
    }
    overlay
}
/// Start a clean game and tell the engine to drop its transposition table, so
/// a new game never inherits search state from the last one.
pub(crate) fn reset_game(app: &mut App) {
    for role in [EngineRole::Opponent, EngineRole::Coach] {
        app.engine.stop(role);
        app.engine.new_game(role);
    }
    if let Some(state) = app.live.as_mut() {
        state.reset();
    }
    app.sound.play(SoundKind::GameStart);
}

/// Play one of the player's moves and ask the engine for its reply.
fn play_player_move(app: &mut App, from: Square, to: Square, promotion: Option<Role>) {
    let outcome = match app.live.as_mut() {
        Some(state) => state.apply_player_move(from, to, promotion),
        None => return,
    };
    match outcome {
        Ok(sound) => app.sound.play(sound),
        Err(message) => {
            if let Some(state) = app.live.as_mut() {
                state.error = Some(message);
            }
            return;
        }
    }
    // A game that just ended must not leave a search running.
    if app.live.as_ref().is_some_and(|s| s.finished()) {
        app.engine.stop(EngineRole::Opponent);
        autosave_if_finished(app);
        return;
    }
    crate::perf::latency::start_from_frame_input(crate::perf::latency::Kind::BotReply);
    start_opponent_if_needed(app);
}

/// Ask the opponent engine for a move when it is its turn and no search runs.
fn start_opponent_if_needed(app: &mut App) {
    // A scheduled action whose think delay has elapsed runs first; a new one
    // is scheduled next and, when its delay is zero, pumped in this same frame.
    pump_pending_opponent(app);
    schedule_opponent_if_needed(app);
    pump_pending_opponent(app);
}

/// Execute a scheduled opponent action once its think delay has elapsed.
fn pump_pending_opponent(app: &mut App) {
    let Some(state) = app.live.as_mut() else {
        return;
    };
    if !state
        .pending_go
        .as_ref()
        .is_some_and(|pending| Instant::now() >= pending.ready_at)
    {
        return;
    }
    let Some(pending) = state.pending_go.take() else {
        return;
    };
    match pending.action {
        PendingOpponent::Book(uci) => {
            state.thinking = false;
            let outcome = state.apply_uci_move(&uci, true);
            let finished = state.finished();
            match outcome {
                Ok(sound) => {
                    app.sound.play(sound);
                    crate::perf::latency::reflect(crate::perf::latency::Kind::BotReply);
                    crate::perf::latency::reflect(crate::perf::latency::Kind::BotReplyDraw);
                }
                Err(message) => state.error = Some(message),
            }
            if finished {
                app.engine.stop(EngineRole::Opponent);
            }
            if state.finished() {
                autosave_if_finished(app);
            }
        }
        PendingOpponent::Search(request) => {
            state.candidates.clear();
            match app.engine.analyze(EngineRole::Opponent, request) {
                Some(id) => {
                    state.opponent_request = Some(id);
                    state.thinking = true;
                }
                None => {
                    state.thinking = false;
                    state.error = Some("the opponent engine is not accepting work".into());
                }
            }
        }
    }
}

/// Schedule the bot's next move, adding the configured think delay.
fn schedule_opponent_if_needed(app: &mut App) {
    let ready = app.engine.is_ready(EngineRole::Opponent);
    // The plan depends on the bot and on the range the engine advertised, so
    // it is rebuilt before the state borrow: switching opponents must reach
    // the engine as a new set of options.
    let (plan, bot_id) = app.opponent_plan();
    let Some(state) = app.live.as_mut() else {
        return;
    };
    if !ready {
        return;
    }
    if state.bot_id != bot_id {
        app.engine
            .set_options(EngineRole::Opponent, plan.options.clone());
        state.bot_id = bot_id;
        state.plan = plan;
        state.candidates.clear();
        state.book = None;
        state.book_key = None;
    }
    if state.finished()
        || state.thinking
        || state.opponent_request.is_some()
        || state.pending_go.is_some()
        || state.game.turn() == state.player_colour
    {
        return;
    }

    // Rebuild the repertoire when the personality changes.
    let key = (
        state.plan.personality.opening_style.key().to_string(),
        state.plan.personality.book.key().to_string(),
    );
    if state.book_key.as_ref() != Some(&key) {
        state.book = Some(OpeningBook::new(
            state.plan.personality.book,
            state.plan.personality.opening_style,
        ));
        state.book_key = Some(key);
    }
    // Rehearse the repertoire while it lasts. The move is still checked
    // against the rules, so a stale line cannot be played.
    let book_move = match &state.book {
        Some(book) if !book.is_empty() => book
            .choice(state.game.position(), state.game.ply(), &mut state.rng)
            .filter(|uci| chess_core::parse_uci(state.game.position(), uci).is_some()),
        _ => None,
    };
    let think_ms = state.plan.think_time(&mut state.rng);
    let delay = app
        .bot_think_delay
        .delay_ms(think_ms, obvious_recapture(&state.game));
    let ready_at = Instant::now() + Duration::from_millis(delay);
    state.candidates.clear();
    let action = if let Some(uci) = book_move {
        PendingOpponent::Book(uci)
    } else {
        // Repetition history matters to the engine, so send the start
        // position plus every move rather than a bare FEN.
        let mut request = AnalyzeRequest::new(0, state.game.start().fen.clone());
        request.moves = state.game.uci_history();
        request.movetime_ms = Some(think_ms);
        if state.plan.multipv > 1 {
            request.multipv = Some(state.plan.multipv);
        }
        PendingOpponent::Search(request)
    };
    // `thinking` covers the delay as well as the search, so the spinner shows
    // and single-engine mode never lends the engine to the coach meanwhile.
    state.thinking = true;
    state.pending_go = Some(PendingGo { action, ready_at });
}

/// True when the side to move has only one legal move, or can simply take
/// back the piece that just captured on its square. Such moves should not
/// feel like deep thought.
fn obvious_recapture(game: &Game) -> bool {
    let legal = game.legal_moves();
    if legal.len() <= 1 {
        return true;
    }
    let Some(last) = game.last_entry() else {
        return false;
    };
    if !last.mv.is_capture() {
        return false;
    }
    let Some(target) = chess_core::move_to(last.mv) else {
        return false;
    };
    legal
        .iter()
        .any(|mv| chess_core::move_to(*mv) == Some(target) && review::is_capture(*mv))
}

/// The oldest position the coach still owes an evaluation for.
///
/// Positions fill in order, so the evaluation of the move that led to a ply is
/// always available. The window keeps a long analysis tail from starting: after
/// a takeback or a reopened game only the last few plies are ever queued.
fn coach_target(state: &LiveGameState) -> Option<usize> {
    let ply = state.game.ply();
    let floor = ply.saturating_sub(4);
    (floor..=ply).find(|i| state.coach.eval_at(*i).is_none())
}

/// Ask the coach engine to evaluate one more position, once per ply.
///
/// The request carries the whole move history so repetition and fifty-move
/// context are correct. Only one search is outstanding at a time, and in
/// single-engine mode the coach never takes the search slot from the opponent:
/// it waits for the player's turn instead.
fn start_coach_if_needed(app: &mut App) {
    if !app.engine.is_ready(EngineRole::Coach) {
        return;
    }
    let Some(state) = app.live.as_ref() else {
        return;
    };
    if !state.live_review() {
        return;
    }
    if state.finished() || state.coach.is_waiting() {
        return;
    }
    if app.engine.mode() == EngineMode::Single
        && (state.thinking
            || state.opponent_request.is_some()
            || state.game.turn() != state.player_colour)
    {
        return;
    }
    let Some(target) = coach_target(state) else {
        return;
    };
    let mut request = AnalyzeRequest::new(0, state.game.start().fen.clone());
    request.moves = state.game.uci_history().into_iter().take(target).collect();
    request.movetime_ms = Some(MOVETIME_MS);
    request.multipv = Some(MULTIPV);

    match app.engine.analyze(EngineRole::Coach, request) {
        Some(id) => {
            if let Some(state) = app.live.as_mut() {
                state.coach.cover(target);
                state.coach.begin(target, id);
            }
        }
        None => {
            if let Some(state) = app.live.as_mut() {
                state.coach.last_error = Some("the coach engine is not accepting work".into());
            }
        }
    }
}

/// Read the coach preferences from the profile the first time the board opens.
fn sync_coach_settings(app: &mut App) {
    let needs = app
        .live
        .as_ref()
        .is_some_and(|s| s.live_review() && !s.coach.loaded);
    if !needs {
        return;
    }
    let profile = app.active_profile;
    let strictness = app
        .db
        .get_setting(profile, "coach.strictness")
        .ok()
        .flatten()
        .and_then(|v| Strictness::from_key(&v))
        .unwrap_or(Strictness::Full);
    let eval = app
        .db
        .get_setting(profile, "coach.eval")
        .ok()
        .flatten()
        .map(|v| v == "1")
        .unwrap_or(true);
    let arrow = app
        .db
        .get_setting(profile, "coach.arrow")
        .ok()
        .flatten()
        .map(|v| v == "1")
        .unwrap_or(true);
    if let Some(state) = app.live.as_mut() {
        state.coach.strictness = strictness;
        state.coach.show_eval = eval;
        state.coach.show_arrow = arrow;
        state.coach.loaded = true;
    }
}

fn save_coach_settings(app: &mut App) {
    let Some(state) = app.live.as_ref() else {
        return;
    };
    let profile = app.active_profile;
    let strictness = state.coach.strictness.key();
    let eval = if state.coach.show_eval { "1" } else { "0" };
    let arrow = if state.coach.show_arrow { "1" } else { "0" };
    app.persist_setting(profile, "coach.strictness", strictness);
    app.persist_setting(profile, "coach.eval", eval);
    app.persist_setting(profile, "coach.arrow", arrow);
}

fn handle_engine_events(app: &mut App) {
    let bot_elo = app.opponent.as_ref().map(|b| b.reference_elo);
    let events = std::mem::take(&mut app.live_events);
    let Some(state) = app.live.as_mut() else {
        return;
    };
    let mut played = None;
    let mut draw_accepted = false;
    for event in events {
        // Live coach results are independent of the opponent's search: they
        // are matched by request id on the coach role only.
        match &event {
            EngineEvent::Info {
                role: EngineRole::Coach,
                id,
                info,
            } => {
                let hint = state.hint_pending.is_some_and(|(pending, _)| pending == *id);
                let draw = state
                    .draw_pending
                    .filter(|p| p.id == *id)
                    .map(|p| (p.side_to_move_white, p.bot_white));
                if let Some((side_to_move_white, bot_white)) = draw {
                    if let Some(score) = info.score {
                        let white_cp = score.white_cp(side_to_move_white);
                        state.draw_eval_bot_cp = Some(if bot_white { white_cp } else { -white_cp });
                    }
                } else if !hint && state.live_review() && Some(*id) == state.coach.request_id() {
                    state.coach.feed(info);
                }
            }
            EngineEvent::BestMove {
                role: EngineRole::Coach,
                id,
                mv,
                ..
            } => {
                let mut handled_hint = false;
                let mut handled_draw = false;
                if let Some(pending) = state.draw_pending.filter(|p| p.id == *id) {
                    handled_draw = true;
                    state.draw_pending = None;
                    let true_cp = state.draw_eval_bot_cp.take();
                    if pending.ply == state.game.ply()
                        && !state.finished()
                        && state.is_player_turn()
                    {
                        let accepted = true_cp.is_some_and(|cp| {
                            let z = draw_offer::sample_normal(&mut state.rng);
                            draw_offer::accepts(cp, bot_elo, pending.ply, z)
                        });
                        if accepted {
                            state.draw_message = Some("Draw accepted".into());
                            draw_accepted = true;
                        } else {
                            state.draw_message = Some("Draw declined".into());
                            state.draw_cooldown = draw_offer::COOLDOWN_MOVES;
                        }
                    }
                }
                if !handled_draw && let Some((pending, ply)) = state.hint_pending
                    && pending == *id
                {
                    handled_hint = true;
                    state.hint_pending = None;
                    if state.allow_hints
                        && !state.finished()
                        && state.is_player_turn()
                        && state.game.ply() == ply
                        && mv != "0000"
                        && mv != "(none)"
                        && let Some(parsed) = chess_core::parse_uci(state.game.position(), mv)
                    {
                        if let (Some(from), Some(to)) = (
                            chess_core::move_from(parsed),
                            chess_core::move_to(parsed),
                        ) {
                            state.hint_arrow = Some((from, to));
                        }
                    }
                }
                if !handled_hint
                    && state.live_review()
                    && Some(*id) == state.coach.request_id()
                {
                    state.coach.finish(*id);
                }
            }
            EngineEvent::Cancelled {
                role: EngineRole::Coach,
                id,
            } => {
                if state.hint_pending.is_some_and(|(pending, _)| pending == *id) {
                    state.hint_pending = None;
                } else if state.draw_pending.is_some_and(|p| p.id == *id) {
                    state.draw_pending = None;
                    state.draw_eval_bot_cp = None;
                    state.draw_message = Some("Draw declined".into());
                    state.draw_cooldown = draw_offer::COOLDOWN_MOVES;
                } else if state.live_review() {
                    state.coach.cancel(*id);
                }
            }
            EngineEvent::Crashed {
                role: EngineRole::Coach,
                message,
            }
            | EngineEvent::Failed {
                role: EngineRole::Coach,
                message,
            } => {
                if state.hint_pending.take().is_some() {
                    state.error = Some(format!("Hint failed: {message}"));
                } else if state.draw_pending.take().is_some() {
                    state.draw_eval_bot_cp = None;
                    state.draw_message = Some("Draw declined".into());
                    state.draw_cooldown = draw_offer::COOLDOWN_MOVES;
                } else if state.live_review() {
                    state.coach.fail(message);
                }
            }
            _ => {}
        }
        match event {
            EngineEvent::Info { id, info, .. } if Some(id) == state.opponent_request => {
                if let Some(score) = info.score {
                    // Search scores are from the side to move, so the sign is
                    // corrected into White's frame for the draw decision.
                    let cp = score.centipawns();
                    state.last_eval_white = Some(if state.game.turn() == Color::White {
                        cp
                    } else {
                        -cp
                    });
                }
                state.candidates.observe(&info);
            }
            EngineEvent::BestMove { id, mv, .. } if Some(id) == state.opponent_request => {
                crate::perf::latency::start_frame(crate::perf::latency::Kind::BotReplyDraw);
                state.opponent_request = None;
                state.thinking = false;
                if state.finished() {
                    state.candidates.clear();
                    continue;
                }
                let candidates = state.candidates.candidates();
                // The weakening layer may prefer a move the engine did not
                // return as best, and then the style layer may prefer a close
                // alternative. Both only ever pick a line the engine searched,
                // and neither plays a line that allows mate in one.
                let chosen = if !candidates.is_empty()
                    && (state.plan.is_weakened() || state.plan.personality.deviates())
                {
                    let threat: Vec<bool> = candidates
                        .iter()
                        .map(|c| {
                            state
                                .game
                                .fen_after_uci(&c.uci)
                                .map(|fen| chess_core::has_mate_in_one(&fen))
                                .unwrap_or(false)
                        })
                        .collect();
                    state
                        .plan
                        .choose_styled(
                            state.game.position(),
                            state.game.ply(),
                            &candidates,
                            &threat,
                            state.time_pressure(),
                            &mut state.rng,
                        )
                        .and_then(|i| candidates.get(i).map(|c| c.uci.clone()))
                } else {
                    None
                };
                let mv = chosen.unwrap_or(mv);
                state.candidates.clear();
                if mv == "0000" || mv == "(none)" {
                    // The engine has no legal move; the rules layer knows why.
                    if state.game.end().is_none() {
                        state.error = Some("engine reported no legal move".into());
                    }
                    continue;
                }
                match state.apply_uci_move(&mv, false) {
                    Ok(sound) => {
                        played = Some(sound);
                        crate::perf::latency::reflect(crate::perf::latency::Kind::BotReply);
                        crate::perf::latency::reflect(crate::perf::latency::Kind::BotReplyDraw);
                    }
                    Err(message) => {
                        state.failures += 1;
                        state.error = Some(message);
                    }
                }
            }
            EngineEvent::Crashed { message, .. } | EngineEvent::Failed { message, .. } => {
                if state.opponent_request.take().is_some() {
                    state.thinking = false;
                    state.candidates.clear();
                    state.error = Some(message);
                }
            }
            EngineEvent::Cancelled { id, .. } if Some(id) == state.opponent_request => {
                state.opponent_request = None;
                state.thinking = false;
                state.candidates.clear();
            }
            _ => {}
        }
    }
    if state.failures >= 3 {
        state.error = Some(
            "the engine returned three unusable moves; start a new game or restart the engine"
                .into(),
        );
    }
    let finished = state.finished();
    if let Some(sound) = played {
        app.sound.play(sound);
    }
    if draw_accepted {
        end_session(app, SessionEnd::DrawAgreed);
    } else if finished {
        app.engine.stop(EngineRole::Opponent);
        autosave_if_finished(app);
    }
}

/// "1 ply" / "2 plies", so an odd position is never labelled as pairs × 2.
fn ply_label(plies: usize) -> String {
    format!("{plies} {}", if plies == 1 { "ply" } else { "plies" })
}

fn status_line(state: &LiveGameState) -> String {
    if let Some(message) = &state.draw_message {
        return message.clone();
    }
    if let Some(end) = state.session {
        return end.label();
    }
    if let Some(end) = state.game.end() {
        return match end {
            chess_core::GameEnd::Checkmate { winner } => {
                format!("{} wins by checkmate", colour_name(winner))
            }
            other => format!("Draw · {}", other.label()),
        };
    }
    if state.game.is_check() {
        return format!("{} is in check", colour_name(state.game.turn()));
    }
    if state.is_player_turn() {
        "Your move".to_string()
    } else {
        "Waiting for the opponent".to_string()
    }
}

fn colour_name(colour: Color) -> &'static str {
    match colour {
        Color::White => "White",
        Color::Black => "Black",
    }
}

/// The PGN of the current game, tagged for this profile.
fn pgn_for(app: &App, state: &LiveGameState) -> String {
    // A game that recorded its identity keeps it: the archive's players and
    // event are facts about the game, not about whatever the app is set to
    // when the save happens.
    let tags = match &state.pgn_tags {
        Some(tags) => tags.clone(),
        None => {
            let player = app
                .active_profile()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "Player".into());
            let opponent = app
                .opponent
                .as_ref()
                .map(|b| b.name.clone())
                .unwrap_or_else(|| {
                    app.engine
                        .engine_info()
                        .map(|i| i.name.clone())
                        .unwrap_or_else(|| "Stockfish".into())
                });
            let (white, black) = match state.player_colour {
                Color::White => (player, opponent),
                Color::Black => (opponent, player),
            };
            let mut tags = PgnTags::with_players(white, black).dated();
            if let Some(bot) = &app.opponent {
                tags.event = format!("Chess Trainer · {} band", bot.band().label());
            }
            tags
        }
    };
    state.game.to_pgn(&refresh_archive_tags(state, tags))
}

/// The three headers a save always refreshes: the live result, clock and how
/// the game ended. Everything else in a fixed set is a fact about the game.
fn refresh_archive_tags(state: &LiveGameState, mut tags: PgnTags) -> PgnTags {
    // A game's clock is fixed when it starts, so a set that carries one keeps
    // it; only a hand-made set is filled in from the live state.
    if tags.time_control.is_empty() {
        tags.time_control = state.control.pgn();
    }
    // A reopened archive whose line has not changed is still the game that was
    // stored. Resignation and timeouts are session facts, not position facts,
    // so recomputing the result here would turn a stored win into `*`.
    if state.archived_ply != Some(state.game.ply()) {
        tags.result = Some(state.result().to_string());
        tags.termination = Some(state.termination().to_string());
    }
    tags
}

pub fn current_pgn(app: &App) -> String {
    match &app.live {
        Some(state) => pgn_for(app, state),
        None => String::new(),
    }
}

/// Spawn or apply the live screen's background save/reopen/export jobs.
fn pump_live_io(app: &mut App) {
    let mut saved_result = None;
    let mut save_result = None;
    let mut reopen_result = None;
    let mut export_result = None;
    if let Some(state) = app.live.as_mut() {
        if let Some(job) = state.saved_games_job.as_mut()
            && let Some(result) = job.poll()
        {
            saved_result = Some(result);
        }
        if saved_result.is_some() {
            state.saved_games_job = None;
        }
        if let Some(job) = state.save_job.as_mut()
            && let Some(result) = job.poll()
        {
            save_result = Some(result);
        }
        if save_result.is_some() {
            state.save_job = None;
        }
        if let Some(job) = state.reopen_job.as_mut()
            && let Some(result) = job.poll()
        {
            reopen_result = Some(result);
        }
        if reopen_result.is_some() {
            state.reopen_job = None;
        }
        if let Some(job) = state.export_job.as_mut()
            && let Some(result) = job.poll()
        {
            export_result = Some(result);
        }
        if export_result.is_some() {
            state.export_job = None;
        }
    }

    if let Some(result) = saved_result
        && let Some(state) = app.live.as_mut()
    {
        match result {
            Ok(games) => {
                state.saved_games = games;
                state.saved_games_profile = Some(app.active_profile);
                state.saved_games_loaded = true;
                state.saved_games_error = None;
            }
            Err(e) => {
                state.saved_games_error = Some(e);
                state.saved_games_loaded = true;
            }
        }
    }
    if let Some(result) = save_result {
        match result {
            Ok(done) => {
                if let Some(state) = app.live.as_mut() {
                    state.saved_id = Some(done.game_id);
                    state.saved_games_loaded = false;
                    state.ladder_recorded = done.ladder_recorded;
                }
                if let Some(error) = done.review_error {
                    app.toast(
                        format!("Could not store the coach's analysis: {error}"),
                        true,
                    );
                }
                if let Some(error) = done.ladder_error {
                    app.toast(format!("Could not record the result: {error}"), true);
                }
                let quiet = app
                    .live
                    .as_ref()
                    .is_some_and(|state| state.autosave_quiet);
                if let Some(state) = app.live.as_mut() {
                    state.autosave_quiet = false;
                }
                if !quiet {
                    app.toast(format!("Game saved (#{})", done.game_id), false);
                }
            }
            Err(e) => {
                let quiet = app
                    .live
                    .as_ref()
                    .is_some_and(|state| state.autosave_quiet);
                if let Some(state) = app.live.as_mut() {
                    state.saved_games_loaded = false;
                    state.autosave_quiet = false;
                }
                if !quiet {
                    app.toast(format!("Could not save the game: {e}"), true);
                }
            }
        }
    }
    if let Some(result) = reopen_result {
        if let Some(state) = app.live.as_mut() {
            state.reopening = None;
        }
        match result {
            Ok(done) => {
                let state = app.live.get_or_insert_with(LiveGameState::new);
                state.game = done.game;
                state.board.clear();
                state.saved_id = Some(done.id);
                state.pgn_tags = Some(done.tags);
                state.archived_ply = Some(state.game.ply());
                state.autosaved_ply = Some(state.game.ply());
                state.opponent_request = None;
                state.pending_go = None;
                state.thinking = false;
                state.error = None;
                state.failures = 0;
                state.session = None;
                state.confirm_resign = false;
                state.browse_ply = None;
                state.browse_game = None;
                state.eval_smooth = None;
                state.eval_smooth_at = None;
                state.hint_pending = None;
                state.hint_arrow = None;
                state.draw_pending = None;
                state.draw_eval_bot_cp = None;
                state.draw_message = None;
                state.draw_cooldown = 0;
                state.marks.clear();
                state.coach.reset();
                state.coach.cover(state.game.ply());
                state.rail_tab = 0;
                state.last_eval_white = None;
                state.candidates.clear();
                state.clock = Clock::new(state.control);
                if let Some(entry) = state.game.last_entry()
                    && let (Some(from), Some(to)) = (
                        chess_core::move_from(entry.mv),
                        chess_core::move_to(entry.mv),
                    )
                {
                    state.board.note_move(from, to);
                }
                if done.skipped == 0 {
                    app.toast(format!("Reopened game #{}", done.id), false);
                } else {
                    app.toast(
                        format!(
                            "Reopened game #{}; {} move(s) could not be replayed",
                            done.id, done.skipped
                        ),
                        true,
                    );
                }
            }
            Err(e) => app.toast(e, true),
        }
    }
    if let Some(result) = export_result {
        match result {
            Ok(saved) => app.toast(format!("Saved {saved}"), false),
            Err(e) => app.toast(e, true),
        }
    }
}

/// Load the saved-games card once per profile (or after a save), off-thread.
fn ensure_saved_games(app: &mut App) {
    let profile = app.active_profile;
    let need = app.live.as_ref().is_some_and(|s| {
        s.saved_games_profile != Some(profile) && s.saved_games_job.is_none()
            || !s.saved_games_loaded && s.saved_games_job.is_none()
    });
    if !need {
        return;
    }
    let job = app.db_job(move |db| db.recent_game_ids(profile, 6).map_err(|e| e.to_string()));
    if let Some(state) = app.live.as_mut() {
        state.saved_games_job = Some(job);
    }
}

/// Everything the save worker needs from the interface, owned so it can move.
fn build_save_request(app: &App, state: &LiveGameState) -> LiveSaveRequest {
    let profile = app.active_profile;
    let pgn = pgn_for(app, state);
    let result = state.result().to_string();
    let time_control = state.control.pgn();
    let time_class =
        crate::data::catalog::estimate_time_class(&time_control).map(|c| c.key().to_string());
    let player_colour = match state.player_colour {
        Color::White => "white",
        Color::Black => "black",
    };
    let (white, black_from_tags) = match &state.pgn_tags {
        Some(tags) => (tags.white.clone(), Some(tags.black.clone())),
        None => (
            app.active_profile()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "Player".into()),
            None,
        ),
    };
    let engine_name = app
        .engine
        .engine_info()
        .map(|i| i.name.clone())
        .unwrap_or_else(|| "Stockfish".into());
    let (coach_engine_name, coach_engine_version) = match app.engine.engine_info() {
        Some(info) => info.name_and_version(),
        None => ("Stockfish".to_string(), String::new()),
    };
    let grades = if state.live_review() {
        state.coach.grades()
    } else {
        Vec::new()
    };
    let coach = if grades.is_empty() {
        None
    } else {
        let payload = CoachPayload {
            engine_name: coach_engine_name.clone(),
            engine_version: coach_engine_version.clone(),
            settings: format!(
                "live-coach|{} {}|multipv={MULTIPV}|movetime={MOVETIME_MS}",
                coach_engine_name, coach_engine_version
            ),
            depth: state.coach.graded_depth(),
            grades: grades
                .iter()
                .map(|g| CoachGrade {
                    ply: g.ply,
                    san: g.san.clone(),
                    classification: g.classification.clone(),
                    cp_before: g.cp_before,
                    cp_after: g.cp_after,
                    win_loss: g.win_loss,
                    best_move: g.best_move.clone(),
                    comment: g.comment.clone(),
                })
                .collect(),
        };
        Some(payload)
    };
    let ladder = if state.finished() {
        state.bot_id.map(|bot_id| LadderPayload {
            bot_id,
            colour: if state.player_colour == Color::White {
                "white"
            } else {
                "black"
            },
            control: state.control.pgn(),
        })
    } else {
        None
    };
    LiveSaveRequest {
        profile,
        existing: state.saved_id,
        pgn,
        result,
        time_control,
        time_class,
        player_colour: player_colour.to_string(),
        white,
        black_from_tags,
        bot_id: state.bot_id,
        engine_fallback: engine_name,
        coach,
        ladder,
    }
}

fn persist_coach_in(
    db: &mut crate::data::Db,
    profile: i64,
    game_id: i64,
    coach: &CoachPayload,
) -> Result<(), String> {
    let moves: Vec<crate::data::ReviewMoveInput<'_>> = coach
        .grades
        .iter()
        .map(|g| crate::data::ReviewMoveInput {
            ply: g.ply,
            san: &g.san,
            classification: &g.classification,
            cp_before: Some(g.cp_before),
            cp_after: Some(g.cp_after),
            win_loss: Some(g.win_loss),
            accuracy: Some(
                crate::review::accuracy::AccuracyConfig::default().move_accuracy(g.win_loss),
            ),
            best_move: g.best_move.as_deref(),
            comment: Some(g.comment.as_str()),
            themes: None,
            alternatives: None,
        })
        .collect();
    let review = crate::data::ReviewInput {
        engine_name: &coach.engine_name,
        engine_version: &coach.engine_version,
        nnue: None,
        settings_hash: &coach.settings,
        accuracy_white: None,
        accuracy_black: None,
        depth: coach.depth,
        thresholds: None,
        accuracy_config: None,
        moves,
    };
    db.save_review(profile, game_id, &review)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn record_ladder_in(
    db: &mut crate::data::Db,
    req: &LiveSaveRequest,
    game_id: i64,
) -> Result<(), String> {
    let Some(ladder) = &req.ladder else {
        return Ok(());
    };
    match db.bot_game_for(game_id) {
        Ok(Some(_)) => return Ok(()),
        Ok(None) => {}
        Err(e) => return Err(e.to_string()),
    }
    db.record_bot_game(
        req.profile,
        game_id,
        ladder.bot_id,
        ladder.colour,
        &req.result,
        &ladder.control,
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Save the current game off the UI thread, inserting once and updating
/// afterwards, then persist the coach grades and ladder record in the worker.
fn save_current(app: &mut App) {
    if app.live.as_ref().is_none_or(|s| s.save_job.is_some()) {
        return;
    }
    let req = match app.live.as_ref() {
        Some(state) => build_save_request(app, state),
        None => return,
    };
    let job = app.db_job(move |db| {
        let black = match &req.black_from_tags {
            Some(name) => name.clone(),
            None => match req.bot_id {
                Some(id) => db
                    .bot(id, req.profile)
                    .ok()
                    .flatten()
                    .map(|b| b.name)
                    .unwrap_or_else(|| req.engine_fallback.clone()),
                None => req.engine_fallback.clone(),
            },
        };
        let game_id = match req.existing {
            Some(id) => {
                db.update_game_pgn(req.profile, id, &req.pgn, &req.result)
                    .map_err(|e| e.to_string())?;
                id
            }
            None => {
                let played_at = chrono_free_now();
                let new_game = crate::data::NewGame {
                    white: &req.white,
                    black: &black,
                    white_elo: None,
                    black_elo: None,
                    result: &req.result,
                    time_control: Some(&req.time_control),
                    eco: None,
                    opening: None,
                    played_at,
                    pgn: &req.pgn,
                    time_class: req.time_class.as_deref(),
                    player_colour: Some(&req.player_colour),
                };
                db.save_game(req.profile, &new_game)
                    .map_err(|e| e.to_string())?
            }
        };
        let review_error = match &req.coach {
            Some(coach) => persist_coach_in(db, req.profile, game_id, coach).err(),
            None => None,
        };
        let ladder_error = record_ladder_in(db, &req, game_id).err();
        Ok(LiveSaveDone {
            game_id,
            review_error,
            ladder_error,
            ladder_recorded: true,
        })
    });
    if let Some(state) = app.live.as_mut() {
        state.save_job = Some(job);
    }
    pump_live_io(app);
}

/// Reopen a stored game: read the PGN, parse and replay it, all on a worker.
fn reopen(app: &mut App, id: i64) {
    if app.live.as_ref().is_some_and(|s| s.reopen_job.is_some()) {
        return;
    }
    let profile = app.active_profile;
    let job = app.db_job(move |db| {
        let pgn = match db.game_pgn(profile, id) {
            Ok(Some(pgn)) => pgn,
            Ok(None) => return Err("That game belongs to another profile".into()),
            Err(e) => return Err(format!("Could not read the game: {e}")),
        };
        let parsed = match chess_core::parse_pgn(&pgn) {
            Ok(games) if !games.is_empty() => games,
            Ok(_) => return Err("The stored game has no moves".into()),
            Err(e) => return Err(format!("Stored PGN could not be parsed: {e}")),
        };
        match chess_core::game_from_parsed(&parsed[0]) {
            Ok((game, skipped)) => Ok(ReopenDone {
                id,
                game,
                tags: PgnTags::from_map(&parsed[0].tags),
                skipped: skipped.len(),
            }),
            Err(e) => Err(format!("Could not replay the stored game: {e}")),
        }
    });
    if let Some(state) = app.live.as_mut() {
        state.reopen_job = Some(job);
        state.reopening = Some(id);
    }
    pump_live_io(app);
}

/// Persist a finished game once, without a toast for every repaint.
/// Autosave the game on every move while it is in progress, so the player
/// never needs a "Save game now" button. Finished games are handled by
/// `autosave_if_finished`, which also records the result and ladder entry.
fn autosave_if_needed(app: &mut App) {
    let should_save = app
        .live
        .as_ref()
        .is_some_and(|s| {
            !s.finished()
                && s.game.ply() > 0
                && s.autosaved_ply != Some(s.game.ply())
                && s.save_job.is_none()
        });
    if !should_save {
        return;
    }
    if let Some(state) = app.live.as_mut() {
        state.autosaved_ply = Some(state.game.ply());
        state.autosave_quiet = true;
    }
    save_current(app);
}

fn autosave_if_finished(app: &mut App) {
    let should_save = app
        .live
        .as_ref()
        .map(|s| match (s.finished(), s.saved_id, s.save_job.is_some()) {
            (_, _, true) => false,
            (false, _, _) => false,
            // Never saved: write it now, which also records the result.
            (true, None, _) => true,
            // Saved before the game ended: write the final move list, and the
            // record is still missing.
            (true, Some(_), _) => s.bot_id.is_some() && !s.ladder_recorded,
        })
        .unwrap_or(false);
    if should_save {
        save_current(app);
    }
}

fn export_pgn(app: &mut App, ui: &egui::Ui) {
    if app.live.as_ref().is_some_and(|s| s.export_job.is_some()) {
        return;
    }
    let pgn = current_pgn(app);
    if pgn.is_empty() {
        app.toast("There is no game to export yet", true);
        return;
    }
    let default_name = format!("chess-trainer-{}.pgn", pgn_date());
    let Some(path) = rfd::FileDialog::new()
        .set_file_name(&default_name)
        .add_filter("PGN", &["pgn"])
        .save_file()
    else {
        return;
    };
    let job = app.io_job(move || {
        std::fs::write(&path, pgn.as_bytes())
            .map(|_| path.display().to_string())
            .map_err(|e| format!("Could not write PGN: {e}"))
    });
    if let Some(state) = app.live.as_mut() {
        state.export_job = Some(job);
    }
    ui.ctx().request_repaint();
    pump_live_io(app);
}

/// Today's date as `YYYYMMDD`, for the export file name.
fn pgn_date() -> String {
    chess_core::pgn_date_from_unix(chrono_free_now() as u64).replace('.', "")
}

fn chrono_free_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_after(moves: &[&str]) -> LiveGameState {
        let mut state = LiveGameState::new();
        for mv in moves {
            state.game.play_uci(mv).expect("test move is legal");
        }
        state
    }

    #[test]
    fn a_fresh_game_is_the_players_turn_and_is_not_saved() {
        let state = LiveGameState::new();
        assert!(state.is_player_turn());
        assert_eq!(state.game.ply(), 0);
        assert!(state.saved_id.is_none());
        assert!(!state.flip);
    }

    #[test]
    fn a_player_move_updates_the_game_and_the_last_move_highlight() {
        let mut state = LiveGameState::new();
        // Mirrors what play_player_move does for the board state.
        let mv = state
            .game
            .find_move(Square::E2, Square::E4, None)
            .expect("e2e4 is legal");
        state.game.play(mv).unwrap();
        state.board.note_move(Square::E2, Square::E4);
        assert_eq!(state.game.ply(), 1);
        assert_eq!(state.board.last_move, Some((Square::E2, Square::E4)));
        assert!(!state.is_player_turn());
    }

    #[test]
    fn playing_black_flips_the_board_and_gives_the_engine_the_first_move() {
        let state = LiveGameState::started(LiveStart {
            colour: Color::Black,
            control: TimeControl::PRESETS[2].1,
            handicap: Handicap::default(),
            mode: GameMode::Bot,
            allow_hints: false,
        });
        assert_eq!(state.player_colour, Color::Black);
        assert!(state.flip);
        assert!(!state.is_player_turn(), "White moves first");
        assert_eq!(state.control, TimeControl::PRESETS[2].1);
        assert!(state.game.turn() == Color::White);
    }

    #[test]
    fn a_handicap_starts_from_a_position_the_rules_accept() {
        let state = LiveGameState::started(LiveStart {
            colour: Color::White,
            control: crate::session::UNTIMED,
            handicap: Handicap::no_queen(Color::White),
            mode: GameMode::Bot,
            allow_hints: false,
        });
        assert!(state.error.is_none());
        let white_queens = state.game.board().queens() & state.game.board().by_color(Color::White);
        assert!(white_queens.is_empty(), "White must have no queen");
        assert_eq!(
            state.game.fen().split(' ').next(),
            Some("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNB1KBNR"),
            "only White's back rank loses its queen"
        );
        assert!(!state.game.legal_moves().is_empty());
        assert!(state.handicap.queen);
    }

    #[test]
    fn obvious_recaptures_and_forced_moves_are_recognised() {
        let quiet = state_after(&["e2e4", "e7e5"]);
        assert!(!obvious_recapture(&quiet.game));
        let captured = state_after(&["e2e4", "d7d5", "e4d5"]);
        assert!(obvious_recapture(&captured.game));
        // A mate position has no legal moves, which also counts as forced.
        let mated = Game::from_fen("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1").unwrap();
        assert!(obvious_recapture(&mated));
    }

    #[test]
    fn eval_smoothing_interpolates_and_snaps_on_reset() {
        assert_eq!(smooth_eval_share(None, 0.7, 0.016), 0.7);
        let step = smooth_eval_share(Some(0.5), 0.7, 0.016);
        assert!(step > 0.5 && step < 0.7, "step {step}");
        // After several frames it converges to the target without overshoot.
        let mut value = Some(0.5);
        for _ in 0..120 {
            value = Some(smooth_eval_share(value, 0.7, 0.016));
        }
        assert!((value.unwrap() - 0.7).abs() < 0.001);
        // A long gap (paused overlay) jumps straight to the target.
        assert_eq!(smooth_eval_share(Some(0.1), 0.9, 1.0), 0.9);
        let theme = crate::theme::Theme::mono();
        let (dark, light) = eval_bar_colours(&theme);
        assert_eq!(dark, theme.surface_2.with_alpha(255));
        assert_eq!(light, theme.text.with_alpha(255));
        assert_ne!(dark, egui::Color32::from_rgb(22, 22, 22));
    }

    #[test]
    fn browsing_precomputes_the_position_once_per_ply() {
        let mut state = state_after(&["e2e4", "e7e5", "g1f3", "b8c6"]);
        state.set_browse_ply(Some(2));
        let (ply, game) = state.browse_game.as_ref().expect("browse position cached");
        assert_eq!(*ply, 2);
        assert_eq!(game.ply(), 2);
        assert_eq!(game.fen(), state.game.position_at(2).fen());
        state.browse_end();
        assert!(state.browse_game.is_none());
        state.set_browse_ply(Some(3));
        state.apply_uci_move("d2d4", false).unwrap();
        assert!(state.browse_game.is_none());
        assert_eq!(state.browse_ply, None);
    }

    #[test]
    fn a_due_zero_delay_go_is_scheduled_in_the_same_frame() {
        // With delay Off (zero), a scheduled search has ready_at in the past
        // when pumped in the same frame; the state machine is covered by the
        // Delay test in strength.rs and the end-to-end engine test below.
        let pending = PendingGo {
            action: PendingOpponent::Book("e2e4".into()),
            ready_at: Instant::now(),
        };
        assert!(Instant::now() >= pending.ready_at);
        assert_eq!(crate::engine::ThinkDelay::Off.delay_ms(1200, false), 0);
    }

    #[test]
    fn browsing_history_is_read_only_and_returns_to_live() {
        let mut state = state_after(&["e2e4", "e7e5", "g1f3", "b8c6"]);
        assert_eq!(state.browse_ply, None);
        assert!(state.browse_step(-1));
        assert_eq!(state.browse_ply, Some(3));
        assert_eq!(state.game.ply(), 4, "browsing never edits the game");
        // A second Left steps further back; Home jumps to the start; End
        // returns to the live position.
        assert!(state.browse_step(-1));
        assert_eq!(state.browse_ply, Some(2));
        assert!(state.browse_step(-1));
        assert_eq!(state.browse_ply, Some(1));
        assert!(state.browse_home());
        assert_eq!(state.browse_ply, Some(0));
        assert!(state.browse_step(1));
        assert_eq!(state.browse_ply, Some(1));
        assert!(state.browse_end());
        assert_eq!(state.browse_ply, None);
        assert!(!state.browse_end());
        // Asking for a ply at or beyond live snaps back to live.
        state.set_browse_ply(Some(99));
        assert_eq!(state.browse_ply, None);
        state.set_browse_ply(Some(2));
        assert_eq!(state.browse_ply, Some(2));
        // A new move clears the browse position and resumes the game.
        state.apply_uci_move("d2d4", false).expect("d4 is legal");
        assert_eq!(state.browse_ply, None, "a new move snaps back to live");
        assert_eq!(state.game.ply(), 5);
    }

    #[test]
    fn a_takeback_restores_the_position_and_the_turn_mark() {
        let mut state = LiveGameState::new();
        state
            .apply_player_move(Square::E2, Square::E4, None)
            .unwrap();
        state.apply_uci_move("e7e5", false).unwrap();
        assert_eq!(state.game.ply(), 2);
        state.takeback().expect("two plies can be taken back");
        assert_eq!(state.game.ply(), 0);
        assert!(state.is_player_turn());
        assert_eq!(state.marks.len(), 1, "only the first turn mark survives");
    }

    #[test]
    fn a_session_result_overrides_the_rules_result_in_the_pgn() {
        let state = LiveGameState::new();
        let mut resigned = LiveGameState::new();
        resigned.session = Some(SessionEnd::Resigned(Color::White));
        assert_eq!(resigned.result(), "0-1");
        assert_eq!(resigned.termination(), "abandoned");
        assert_eq!(state.result(), "*");
        assert_eq!(state.termination(), "normal");
    }

    #[test]
    fn ply_label_counts_singular_and_plural() {
        assert_eq!(ply_label(0), "0 plies");
        assert_eq!(ply_label(1), "1 ply");
        assert_eq!(ply_label(2), "2 plies");
    }

    #[test]
    fn status_line_reports_checkmate_not_a_turn() {
        let mut state = LiveGameState::new();
        state.game = Game::from_fen("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1").unwrap();
        assert!(status_line(&state).contains("checkmate"));
        assert!(!state.is_player_turn());
    }

    /// The whole Step 2 loop against the real binary: engine handshake, six
    /// legal plies, PGN export, database write, and reopening the stored game.
    #[test]
    fn engine_plays_a_legal_game_that_saves_and_reopens() {
        let Some(binary) = crate::engine::discover() else {
            eprintln!("no Stockfish found; skipping the end-to-end game test");
            return;
        };
        let mut manager = crate::engine::EngineManager::start(
            Some(binary),
            crate::engine::EngineMode::Split,
            crate::engine::EngineOptions::opponent(16),
        );
        let deadline = Instant::now() + std::time::Duration::from_secs(30);
        while Instant::now() < deadline && !manager.is_ready(EngineRole::Opponent) {
            manager.poll();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            manager.is_ready(EngineRole::Opponent),
            "engine never became ready"
        );

        let mut game = Game::new();
        for _ in 0..6 {
            let mut request = AnalyzeRequest::new(0, game.start().fen.clone());
            request.moves = game.uci_history();
            request.depth = Some(6);
            let id = manager
                .analyze(EngineRole::Opponent, request)
                .expect("search submitted");

            let deadline = Instant::now() + std::time::Duration::from_secs(30);
            let mut best = None;
            while Instant::now() < deadline && best.is_none() {
                for event in manager.poll() {
                    if let EngineEvent::BestMove { id: got, mv, .. } = event
                        && got == id
                    {
                        best = Some(mv);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let mv = best.expect("engine answered");
            game.play_uci(&mv)
                .unwrap_or_else(|e| panic!("engine move {mv} was illegal: {e}"));
        }
        assert_eq!(game.ply(), 6);

        // Save exactly the way the screen does, then reopen from the database.
        let db = crate::data::Db::open_in_memory().unwrap();
        let profile = db.profiles().unwrap()[0].id;
        let pgn = game.to_pgn(&PgnTags::with_players("Player", "Stockfish"));
        let row = crate::data::NewGame {
            white: "Player",
            black: "Stockfish",
            white_elo: None,
            black_elo: None,
            result: game.result_token(),
            time_control: None,
            eco: None,
            opening: None,
            played_at: chrono_free_now(),
            pgn: &pgn,
            time_class: None,
            player_colour: Some("white"),
        };
        let id = db.save_game(profile, &row).unwrap();
        let stored = db.game_pgn(profile, id).unwrap().expect("stored pgn");
        let parsed = chess_core::parse_pgn(&stored).unwrap();
        let (rebuilt, skipped) = chess_core::game_from_parsed(&parsed[0]).unwrap();
        assert!(skipped.is_empty(), "unexpected skipped moves: {skipped:?}");
        assert_eq!(rebuilt.uci_history(), game.uci_history());
        assert_eq!(rebuilt.fen(), game.fen());
    }

    #[test]
    fn the_export_tag_matches_the_rules_result() {
        let mut state = state_after(&["e2e4", "e7e5"]);
        // White queen g7, king g6, black king h8: checkmate.
        state.game = Game::from_fen("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1").unwrap();
        // A finished position exports the decisive token, not `*`.
        assert_eq!(state.game.result_token(), "1-0");
        // And a position still in progress exports `*`.
        let mut live = LiveGameState::new();
        live.game.play_uci("e2e4").unwrap();
        assert_eq!(live.game.result_token(), "*");
    }

    #[test]
    fn a_reopened_archive_keeps_its_players_when_it_is_saved_again() {
        // A game stored against a named opponent, as the ladder saves it.
        let stored = "[Event \"Chess Trainer \u{b7} Club band\"]\n\
             [White \"Player\"]\n[Black \"Pawn Sprout\"]\n[Result \"1-0\"]\n\
             [TimeControl \"300+2\"]\n\n1. e4 e5 2. Nf3 1-0";
        let parsed = chess_core::parse_pgn(stored).unwrap();
        let (game, skipped) = chess_core::game_from_parsed(&parsed[0]).unwrap();
        assert!(skipped.is_empty());

        let mut state = LiveGameState::new();
        state.game = game;
        // Reopening records the headers the row was archived with.
        state.pgn_tags = Some(PgnTags::from_map(&parsed[0].tags));
        state.archived_ply = Some(state.game.ply());

        // Re-saving an untouched archive is a no-op on its identity.
        let tags = refresh_archive_tags(&state, state.pgn_tags.clone().unwrap());
        let written = state.game.to_pgn(&tags);
        assert!(
            written.contains("[Black \"Pawn Sprout\"]"),
            "the archived opponent was renamed: {written}"
        );
        assert!(!written.contains("Stockfish 19"));
        assert!(written.contains("[Result \"1-0\"]"));
        assert!(written.contains("[TimeControl \"300+2\"]"));

        // Continuing the game adds a move; the opponent is no longer selected
        // in app state, which is exactly when the old code renamed the game.
        state.game.play_uci("b8c6").unwrap();
        let tags = refresh_archive_tags(&state, state.pgn_tags.clone().unwrap());
        let written = state.game.to_pgn(&tags);
        assert!(written.contains("[Black \"Pawn Sprout\"]"));
        // The move survives, so re-saving an archive is not a rewrite...
        assert!(written.contains("2. Nf3 Nc6"), "{written}");
        // ...and an unfinished line is archived as unfinished, not as 1-0.
        assert!(written.contains("[Result \"*\"]"), "{written}");
    }

    #[test]
    fn a_fresh_game_records_no_archive_identity_until_it_is_started() {
        // `new()` is the untimed harness game; it has no opponent identity, so
        // the PGN builder falls back to the live app state.
        assert!(LiveGameState::new().pgn_tags.is_none());
    }

    #[test]
    fn draw_noise_shrinks_as_bots_get_stronger() {
        use draw_offer::noise_std_dev;
        assert_eq!(noise_std_dev(Some(400)), 150.0);
        assert_eq!(noise_std_dev(Some(3190)), 10.0);
        assert_eq!(noise_std_dev(None), 10.0);
        let mid = noise_std_dev(Some(1800));
        assert!(mid < 150.0 && mid > 10.0, "mid noise is {mid}");
        assert!(noise_std_dev(Some(800)) > mid);
    }

    #[test]
    fn draw_decisions_use_the_configured_thresholds_and_move_number() {
        use draw_offer::{accepts, move_number};
        // Move 1: an equal position is declined, a losing one is accepted.
        assert!(!accepts(0, Some(2800), 0, 0.0));
        assert!(!accepts(-100, Some(2800), 0, 0.0));
        assert!(accepts(-150, Some(2800), 0, 0.0));
        // From move 15: <= +30 is accepted, above +30 stays declined.
        let ply = 28; // move 15
        assert_eq!(move_number(ply), 15);
        assert!(accepts(30, Some(2800), ply, 0.0));
        assert!(!accepts(31, Some(2800), ply, 0.0));
        assert!(accepts(-150, Some(2800), ply, 0.0));
        // Noise can push a near-threshold position either way.
        assert!(accepts(30, Some(400), ply, -1.0));
        assert!(!accepts(30, Some(400), ply, 1.0));
    }

    #[test]
    fn automatic_draws_finish_the_live_game_with_a_reason() {
        use chess_core::GameEnd;
        // Stalemate: black is not in check and has no legal move.
        let mut state = LiveGameState::new();
        state.game = Game::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
        assert_eq!(state.game.end(), Some(GameEnd::Stalemate));
        assert!(state.finished());
        assert_eq!(state.result(), "1/2-1/2");
        assert!(status_line(&state).contains("Stalemate"), "{}", status_line(&state));

        // Insufficient material: bare kings.
        let mut state = LiveGameState::new();
        state.game = Game::from_fen("8/8/8/4k3/8/8/8/4K3 w - - 0 1").unwrap();
        assert_eq!(state.game.end(), Some(GameEnd::InsufficientMaterial));
        assert!(state.finished());
        assert_eq!(state.result(), "1/2-1/2");

        // Threefold repetition from the initial position.
        let mut state = LiveGameState::new();
        for mv in [
            "g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8",
        ] {
            state.game.play_uci(mv).unwrap();
        }
        assert_eq!(state.game.end(), Some(GameEnd::ThreefoldRepetition));
        assert!(state.finished());
        assert!(status_line(&state).contains("Threefold"), "{}", status_line(&state));

        // Fifty-move rule from the halfmove clock.
        let mut state = LiveGameState::new();
        state.game = Game::from_fen("8/8/8/4k3/8/8/8/4K1R1 w - - 100 80").unwrap();
        assert_eq!(state.game.end(), Some(GameEnd::FiftyMoveRule));
        assert!(state.finished());
        assert_eq!(state.result(), "1/2-1/2");
    }

    #[test]
    fn result_outcome_and_reason_cover_session_and_rules_endings() {
        use chess_core::GameEnd;
        let mut state = LiveGameState::new();
        state.session = Some(SessionEnd::Resigned(Color::White));
        assert_eq!(result_outcome(&state), "You lose");
        assert_eq!(result_reason(&state), "White resigned");

        let mut state = LiveGameState::new();
        state.session = Some(SessionEnd::DrawAgreed);
        assert_eq!(result_outcome(&state), "Draw");
        assert_eq!(result_reason(&state), "Draw agreed");

        let mut state = LiveGameState::new();
        state.game = Game::from_fen("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1").unwrap();
        assert_eq!(state.game.end(), Some(GameEnd::Checkmate { winner: Color::White }));
        assert_eq!(result_outcome(&state), "You win");
        assert_eq!(result_reason(&state), "White wins by checkmate");

        let mut state = LiveGameState::new();
        for mv in [
            "g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8",
        ] {
            state.game.play_uci(mv).unwrap();
        }
        assert_eq!(result_outcome(&state), "Draw");
        assert_eq!(result_reason(&state), "Draw by repetition");
    }

    #[test]
    fn a_player_move_ticks_the_draw_offer_cooldown() {
        let mut state = LiveGameState::new();
        state.draw_cooldown = 2;
        state
            .apply_player_move(Square::E2, Square::E4, None)
            .expect("e2e4 is legal");
        assert_eq!(state.draw_cooldown, 1);
        let mut state = LiveGameState::new();
        state.draw_cooldown = 0;
        state
            .apply_player_move(Square::E2, Square::E4, None)
            .expect("e2e4 is legal");
        assert_eq!(state.draw_cooldown, 0);
    }
}

/// Narrow entry points for the adversarial integration tests, which live
/// outside this module and only need to drive the same paths the UI uses.
#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    pub(crate) fn reset_game(app: &mut App) {
        super::reset_game(app);
    }

    pub(crate) fn play_player_move(app: &mut App, from: Square, to: Square) {
        super::play_player_move(app, from, to, None);
    }

    pub(crate) fn resolve_premove(app: &mut App) {
        super::resolve_premove(app);
    }

    pub(crate) fn handle_engine_events(app: &mut App) {
        super::handle_engine_events(app);
    }

    pub(crate) fn opponent_request(state: &LiveGameState) -> Option<u64> {
        state.opponent_request
    }

    pub(crate) fn set_opponent_request(state: &mut LiveGameState, id: Option<u64>) {
        state.opponent_request = id;
    }

    pub(crate) fn pending_go(state: &LiveGameState) -> bool {
        state.pending_go.is_some()
    }

    pub(crate) fn failures(state: &LiveGameState) -> u32 {
        state.failures
    }

    pub(crate) fn set_premove(state: &mut LiveGameState, premove: Option<(Square, Square)>) {
        state.board.premove = premove;
    }

    pub(crate) fn premove(state: &LiveGameState) -> Option<(Square, Square)> {
        state.board.premove
    }

    pub(crate) fn takeback(state: &mut LiveGameState) -> Result<(), String> {
        state.takeback()
    }

    pub(crate) fn marks_count(state: &LiveGameState) -> usize {
        state.marks.len()
    }

    pub(crate) fn score_text(score: Score, to_move: Color) -> String {
        super::score_text(score, to_move)
    }

    pub(crate) fn white_eval_share(score: Score, to_move: Color) -> f32 {
        super::white_eval_share(score, to_move)
    }
}
