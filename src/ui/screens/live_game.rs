//! Screen 3 and Screen 11: Live Game, in the single monochrome theme.
//!
//! One implementation serves both routes. The opponent's every move is a real
//! Stockfish search result; nothing on the board is simulated.
//!
//! Step 2 scope: a legal game against the full-strength engine, move history,
//! FEN/SAN, board flipping, reset, PGN export, and saving/reopening games in
//! the profile's database.

use std::time::{Duration, Instant};

use egui::{RichText, vec2};
use shakmaty::{Color, Role, Square};

use crate::app::shell::page_header;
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
    CoachState, MOVETIME_MS, MULTIPV, MoveRecord, MoveReport, Strictness, pv_san,
};
use crate::review::{self, Classification};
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

/// Shell chrome used to derive the board size from the window itself rather
/// than from the scroll viewport, so the board never jumps when panel content
/// changes. These mirror `app::shell`.
const SIDEBAR_W: f32 = crate::theme::RAIL_SLOT_W;
const TOPBAR_H: f32 = 58.0;
const FOOTER_H: f32 = 30.0;
const PAGE_PAD: f32 = 28.0;
/// Leave room for a vertical scrollbar so the two columns always fit.
const SCROLLBAR_SAFE: f32 = 10.0;

/// Fixed board-card slots. Every row is allocated at its own height, so a
/// status, error, notice or eval-bar change never moves the board.
const BOARD_CARD_PAD: f32 = 14.0;
const BOARD_CHIP_H: f32 = 34.0;
const BOARD_NOTICE_H: f32 = 18.0;
const BOARD_STATUS_H: f32 = 18.0;
const BOARD_ERROR_H: f32 = 16.0;
const BOARD_INPUT_H: f32 = 34.0;
const BOARD_FEN_H: f32 = 16.0;
const BOARD_GAP: f32 = 8.0;
const BOARD_SMALL_GAP: f32 = 4.0;
const EVAL_BAR_W: f32 = 14.0;
const EVAL_BAR_GAP: f32 = 6.0;
/// Card padding plus every fixed row and gap, excluding the square itself.
const BOARD_CARD_CHROME: f32 = 2.0 * BOARD_CARD_PAD
    + BOARD_CHIP_H
    + 2.0
    + BOARD_NOTICE_H
    + BOARD_GAP
    + BOARD_GAP
    + BOARD_STATUS_H
    + BOARD_ERROR_H
    + 6.0
    + BOARD_INPUT_H
    + BOARD_SMALL_GAP
    + BOARD_FEN_H;

/// Fixed player row height so the thinking slot can toggle without resizing.
const PLAYER_ROW_H: f32 = 52.0;
/// Search budget for an on-demand hint (milliseconds).
const HINT_MOVETIME_MS: u64 = 500;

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

    /// Whether the Hint button is available right now: hints allowed for this
    /// game, the game is live, and it is the player's turn.
    pub fn can_hint(&self) -> bool {
        self.allow_hints && !self.finished() && self.is_player_turn()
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
        let sacrifice = review::is_sacrifice(self.game.position(), mv);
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
                    sacrifice,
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
        let sacrifice = parsed_mv.is_some_and(|m| review::is_sacrifice(self.game.position(), m));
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
                    sacrifice,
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
    ensure_saved_games(app);

    let hunting_export = app.live.as_ref().is_some_and(|s| s.export_job.is_some());
    let opponent = app.engine.engine_info().map(|i| i.name.clone());
    let (colour, control, handicap) = app
        .live
        .as_ref()
        .map(|s| (s.player_colour, s.control, s.handicap))
        .unwrap_or((Color::White, TimeControl::PRESETS[0].1, Handicap::default()));
    let mut detail = format!(
        "You play {} · {} · {} theme · moves saved to this profile",
        colour_name(colour),
        control.label(),
        theme.name
    );
    if !handicap.is_none() {
        detail = format!("{detail} · {}", handicap.summary());
    }
    let live_review = app.live.as_ref().is_some_and(|s| s.live_review());
    let title = if live_review { "Coach Game" } else { "Live Game" };
    let subtitle = match &app.opponent {
        Some(bot) => format!("{} · {} · {detail}", bot.name, bot.band().label()),
        None => match &opponent {
            Some(name) => format!("{name} · full strength · {detail}"),
            None => format!("waiting for the engine · {detail}"),
        },
    };

    let header_top = ui.cursor().top();
    let pgn_open_id = egui::Id::unique("live-pgn-menu-open");
    let mut pgn_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(pgn_open_id))
        .unwrap_or(false);
    let mut pgn_button_rect = egui::Rect::NOTHING;
    page_header(ui, &theme, title, &subtitle, |ui| {
        if widgets::button(ui, &theme, "New game", ButtonKind::Secondary).clicked() {
            let bot = app.opponent.clone();
            let mode = app.live.as_ref().map(|s| s.mode).unwrap_or(GameMode::Bot);
            app.open_game_setup_mode(bot, mode, ui.ctx());
        }
        let pgn_btn = widgets::button(ui, &theme, "PGN", ButtonKind::Ghost);
        if pgn_btn.clicked() {
            pgn_open = !pgn_open;
        }
        pgn_button_rect = pgn_btn.rect;
    });
    let header_h = (ui.cursor().top() - header_top).max(0.0);

    // Secondary export actions live in a small menu behind the PGN button,
    // so the header keeps a single control next to New game.
    let mut copy_pgn = false;
    let mut export_clicked = false;
    if pgn_open {
        let ctx = ui.ctx().clone();
        let pos = pgn_button_rect.left_bottom() + vec2(0.0, 4.0);
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let area = egui::Area::new(egui::Id::unique("live-pgn-menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(&ctx, |ui| {
                egui::Frame::NONE
                    .fill(theme.surface.c())
                    .stroke(egui::Stroke::new(1.0, theme.border.c()))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(150.0);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        if widgets::button(ui, &theme, "Copy PGN", ButtonKind::Ghost).clicked() {
                            copy_pgn = true;
                            close = true;
                        }
                        let export_label = if hunting_export {
                            "Exporting…"
                        } else {
                            "Export PGN"
                        };
                        if widgets::button(ui, &theme, export_label, ButtonKind::Ghost).clicked()
                            && !hunting_export
                        {
                            export_clicked = true;
                            close = true;
                        }
                    });
            });
        let pointer_click = ctx.input(|i| i.pointer.any_click());
        if pointer_click
            && let Some(pos) = ctx.pointer_interact_pos()
            && !pgn_button_rect.contains(pos)
            && !area.response.rect.contains(pos)
        {
            close = true;
        }
        if close {
            pgn_open = false;
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(pgn_open_id, pgn_open));
    if copy_pgn {
        let pgn = current_pgn(app);
        ui.ctx().copy_text(pgn);
        app.toast("PGN copied to clipboard", false);
    }
    if export_clicked && !hunting_export {
        export_pgn(app, ui);
    }

    // Size the board from the window and the fixed shell chrome, never from
    // scroll-viewport content. The right rail is a narrow fixed-width column
    // and the board card reserves every slot around the square, so nothing
    // inside the game can change the square's size or position between moves.
    let window = ui.ctx().content_rect();
    let total_w =
        (window.width() - SIDEBAR_W - 2.0 * PAGE_PAD - SCROLLBAR_SAFE).max(320.0);
    let total_h =
        (window.height() - TOPBAR_H - FOOTER_H - 2.0 * PAGE_PAD - header_h).max(260.0);
    let rail_w = 300.0_f32.min((total_w * 0.34).max(230.0));
    let max_side_w = (total_w
        - rail_w
        - widgets::GAP
        - 2.0 * BOARD_CARD_PAD
        - EVAL_BAR_W
        - EVAL_BAR_GAP)
        .max(160.0);
    let max_side_h = (total_h - BOARD_CARD_CHROME).max(160.0);
    let board_side = max_side_h.min(max_side_w);
    // The board card hugs the square and, in a coach game, its eval-bar slot.
    // The square itself is always sized from the same formula so switching
    // modes never changes the board size. The card and narrow rail are centred
    // together as one group in the window.
    let bar_slot_w = if live_review {
        EVAL_BAR_W + EVAL_BAR_GAP
    } else {
        0.0
    };
    let card_w = 2.0 * BOARD_CARD_PAD + bar_slot_w + board_side;
    let group_w = card_w + widgets::GAP + rail_w;
    let offset = ((total_w - group_w) * 0.5).max(0.0);

    let mut action = None;
    let mut command = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(offset);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.set_width(card_w);
            board_card(app, ui, &theme, board_side, &mut action);
        });
        ui.add_space(widgets::GAP);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.set_width(rail_w);
            players_card(app, ui, &theme, &opponent);
            ui.add_space(widgets::GAP);
            command = game_card(app, ui, &theme);
            ui.add_space(widgets::GAP);
            if live_review {
                analysis_card(app, ui, &theme);
                ui.add_space(widgets::GAP);
                saved_card(app, ui, &theme);
            } else {
                // Bot game: just the move list, with no review or coach UI.
                plain_moves_card(app, ui, &theme);
            }
        });
    });

    if let Some(action) = action {
        match action {
            BoardAction::Move {
                from,
                to,
                promotion,
            } => {
                play_player_move(app, from, to, promotion);
            }
            // The promotion picker below the board completes this action.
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
            GameCommand::Takeback => take_back(app),
        }
    }

    // A pending promotion is drawn here so the picker can borrow the state.
    let promotion = app.live.as_ref().and_then(|s| s.board.pending_promotion);
    if let Some((from, to)) = promotion {
        let theme = theme.clone();
        let chosen = match app.live.as_mut() {
            Some(state) => widgets::card(ui, &theme, 10.0, |ui| {
                ui.horizontal(|ui| {
                    widgets::section_label(ui, &theme, "Promote to");
                    board::promotion_picker(ui, &theme, &mut state.pieces, state.game.turn(), 44.0)
                })
                .inner
            }),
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
    pump_live_io(app);
    result_screen(app, ui, &theme);
}

/// The outcome from the player's point of view.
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

/// Minimal result screen shown once a game has ended: outcome, reason, and
/// the two follow-up actions. Review only starts when the button is pressed.
fn result_screen(app: &mut App, ui: &egui::Ui, theme: &crate::theme::Theme) {
    let Some(state) = app.live.as_ref() else {
        return;
    };
    if !state.finished() {
        return;
    }
    let outcome = result_outcome(state);
    let reason = result_reason(state);
    let token = state.result();
    let saved = state.saved_id;
    let saving = state.save_job.is_some();
    let mode = state.mode;
    let mut review = None;
    let mut new_game = false;

    egui::Window::new("result-screen")
        .id(egui::Id::unique("live-result-screen"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(
            egui::Frame::NONE
                .fill(theme.surface.c())
                .stroke(egui::Stroke::new(1.0, theme.border.c()))
                .corner_radius(egui::CornerRadius::same(theme.radius.min(20.0) as u8))
                .inner_margin(egui::Margin::same(20)),
        )
        .show(ui.ctx(), |ui| {
            ui.set_width(300.0);
            widgets::section_label(ui, theme, "Game over");
            ui.add_space(4.0);
            ui.label(
                RichText::new(outcome)
                    .font(fonts::heading(22.0))
                    .color(theme.text.c()),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new(reason)
                    .font(egui::FontId::proportional(12.5))
                    .color(theme.text_dim.c()),
            );
            ui.label(
                RichText::new(token)
                    .font(fonts::mono(11.0))
                    .color(theme.text_dim.c()),
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                match saved.filter(|_| !saving) {
                    Some(id) => {
                        if widgets::button(ui, theme, "Review game", ButtonKind::Primary).clicked()
                        {
                            review = Some(id);
                        }
                    }
                    None => {
                        let _ = widgets::disabled_button(ui, theme, "Review game");
                    }
                }
                if widgets::button(ui, theme, "New game", ButtonKind::Secondary).clicked() {
                    new_game = true;
                }
            });
        });

    if let Some(id) = review {
        open_game_review(app, ui.ctx(), id);
    }
    if new_game {
        let bot = app.opponent.clone();
        app.open_game_setup_mode(bot, mode, ui.ctx());
    }
}

/// What the game card asked the caller to do after its buttons are drawn.
enum GameCommand {
    Resign,
    Draw,
    Takeback,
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

fn board_card(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    side: f32,
    action: &mut Option<BoardAction>,
) {
    let _span = tracing::trace_span!("live_board_card").entered();
    let Some(state) = app.live.as_mut() else {
        return;
    };
    let mode = state.mode();
    let live_review = state.live_review();
    let mut overlay = coach_overlay(state);
    overlay.animate = !app.perf.reduced_motion && app.perf.animations;
    if state.browse_ply.is_some() {
        // History browsing is read-only: no live hint arrow or badges.
        overlay.arrow = None;
        overlay.marks.clear();
    }
    let mut reset_pending = false;
    let mut typed_submit = false;
    let options_id = egui::Id::unique("live-board-options-open");

    widgets::card(ui, theme, BOARD_CARD_PAD, |ui| {
        // Every slot below is allocated at a fixed height, so height never
        // depends on the content currently inside it.
        ui.spacing_mut().item_spacing.y = 0.0;
        let inner_w = ui.available_width();
        let mut flip_now = false;
        let mut toggle_blindfold = false;
        let mut options_open = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(options_id))
            .unwrap_or(false);
        ui.allocate_ui_with_layout(
            vec2(inner_w, BOARD_CHIP_H),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                widgets::chip(
                    ui,
                    theme,
                    &format!(
                        "{} · {}",
                        state.control.label(),
                        if state.bot_id.is_some() {
                            "Ladder game"
                        } else {
                            "Engine game"
                        }
                    ),
                    theme.text_dim.c(),
                );
                if live_review
                    && state.coach.show_eval
                    && let Some(text) = eval_chip(state)
                {
                    widgets::chip(ui, theme, &text, theme.text_dim.c());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let move_number = state.game.ply() / 2 + 1;
                    widgets::chip(
                        ui,
                        theme,
                        &format!("move {move_number} · {}", state.result()),
                        theme.text_dim.c(),
                    );
                    let options_kind = if options_open {
                        ButtonKind::Secondary
                    } else {
                        ButtonKind::Ghost
                    };
                    if widgets::button(ui, theme, "Options", options_kind).clicked() {
                        options_open = !options_open;
                    }
                });
            },
        );

        ui.add_space(2.0);
        // Reserved notice slot: blindfold warning or history-browse banner.
        let notice = if let Some(ply) = state.browse_ply {
            Some(format!(
                "Browsing move {ply} of {} · read-only · press End or play on to return to the game",
                state.game.ply()
            ))
        } else if state.blindfold {
            Some("Blindfold: pieces hidden. Click squares blind or type a move below.".to_string())
        } else {
            None
        };
        ui.allocate_ui_with_layout(
            vec2(inner_w, BOARD_NOTICE_H),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                if let Some(text) = notice {
                    let colour = if state.blindfold {
                        theme.accent.c()
                    } else {
                        theme.text_dim.c()
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(text)
                                .font(egui::FontId::proportional(11.0))
                                .color(colour),
                        )
                        .truncate(),
                    );
                }
            },
        );
        ui.add_space(BOARD_GAP);

        let show_eval_bar = live_review
            && state.coach.show_eval
            && state
                .coach
                .eval_at(state.game.ply())
                .and_then(|e| e.score())
                .is_some();
        if let Some(ply) = state.browse_ply
            && state.browse_game.as_ref().map(|(p, _)| *p) != Some(ply)
        {
            let game = state.game.position_at(ply);
            state.browse_game = Some((ply, game));
        }
        ui.allocate_ui_with_layout(
            vec2(inner_w, side),
            egui::Layout::left_to_right(egui::Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                // In a coach game the eval bar slot is always allocated,
                // whether a score is available or the bar is hidden, so the
                // board never shifts. Bot games have no eval bar at all.
                if live_review {
                    eval_bar(ui, theme, state, side, show_eval_bar);
                    ui.add_space(EVAL_BAR_GAP);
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
                    theme,
                    &mut state.pieces,
                    shown,
                    state.flip,
                    side,
                    &mut state.board,
                    &overlay,
                    mode,
                );
                if got.is_some() {
                    *action = got;
                }
            },
        );

        ui.add_space(BOARD_GAP);
        ui.allocate_ui_with_layout(
            vec2(inner_w, BOARD_STATUS_H),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let status = status_line(state);
                let colour = if state.error.is_some() {
                    theme.bad.c()
                } else {
                    theme.text.c()
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(status)
                            .font(fonts::heading(12.5))
                            .color(colour),
                    )
                    .truncate(),
                );
            },
        );
        // Reserved error slot: an error never pushes the field or FEN down.
        ui.allocate_ui_with_layout(
            vec2(inner_w, BOARD_ERROR_H),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                if let Some(err) = &state.error {
                    ui.add(
                        egui::Label::new(
                            RichText::new(err)
                                .font(egui::FontId::proportional(11.5))
                                .color(theme.bad.c()),
                        )
                        .truncate(),
                    );
                }
            },
        );

        ui.add_space(6.0);
        ui.allocate_ui_with_layout(
            vec2(inner_w, BOARD_INPUT_H),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let field_w = (inner_w - 70.0).max(120.0);
                let response = widgets::text_field_sized(
                    ui,
                    theme,
                    &mut state.typed_move,
                    "Type a move: e2e4 or Nf3",
                    false,
                    field_w,
                );
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    typed_submit = true;
                }
                if widgets::button(ui, theme, "Move", ButtonKind::Primary).clicked() {
                    typed_submit = true;
                }
            },
        );
        ui.add_space(BOARD_SMALL_GAP);
        ui.allocate_ui_with_layout(
            vec2(inner_w, BOARD_FEN_H),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(state.game.fen())
                            .font(fonts::mono(10.5))
                            .color(theme.text_dim.c()),
                    )
                    .truncate(),
                );
            },
        );

        // Secondary board options stay collapsed behind the Options toggle
        // below the board, so the board itself never moves.
        if options_open {
            ui.add_space(BOARD_SMALL_GAP);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if widgets::button_with_icon(ui, theme, "flip", "Flip", ButtonKind::Ghost).clicked()
                {
                    flip_now = true;
                }
                if widgets::button(
                    ui,
                    theme,
                    if state.blindfold {
                        "Show pieces"
                    } else {
                        "Blindfold"
                    },
                    if state.blindfold {
                        ButtonKind::Secondary
                    } else {
                        ButtonKind::Ghost
                    },
                )
                .clicked()
                {
                    toggle_blindfold = true;
                }
                if widgets::button(ui, theme, "Reset", ButtonKind::Ghost).clicked() {
                    reset_pending = true;
                }
            });
        }

        if flip_now {
            state.flip = !state.flip;
        }
        if toggle_blindfold {
            state.blindfold = !state.blindfold;
            state.board.cancel_interaction();
        }
        ui.ctx().data_mut(|d| d.insert_temp(options_id, options_open));
    });
    if typed_submit {
        submit_typed_move(app);
    }
    if reset_pending {
        reset_game(app);
        *action = None;
    }
}

fn players_card(
    app: &App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    opponent: &Option<String>,
) {
    let Some(state) = app.live.as_ref() else {
        return;
    };
    let player = app
        .active_profile()
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Player".into());
    let engine_name = app
        .opponent
        .as_ref()
        .map(|b| b.name.clone())
        .or_else(|| opponent.clone())
        .unwrap_or_else(|| "Stockfish".into());
    let engine_detail = detail_for(app);
    let engine_colour = if state.player_colour == Color::White {
        Color::Black
    } else {
        Color::White
    };
    let timed = !state.clock.is_untimed();
    let engine_to_move = !state.finished() && state.game.turn() == engine_colour;
    let player_to_move = !state.finished() && state.game.turn() == state.player_colour;
    let engine_thinking = engine_to_move && state.thinking;
    let clock = |colour: Color| {
        if timed {
            Some(state.clock.display(colour))
        } else {
            None
        }
    };
    let player_clock = clock(state.player_colour);
    let engine_clock = clock(engine_colour);
    let player_flagged = timed && state.clock.remaining(state.player_colour) <= 0;
    let engine_flagged = timed && state.clock.remaining(engine_colour) <= 0;

    widgets::card(ui, theme, 14.0, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if state.flip {
            player_row(
                ui,
                theme,
                &player,
                "You",
                player_to_move,
                false,
                player_clock.as_deref(),
                player_flagged,
            );
            ui.add_space(8.0);
            widgets::divider(ui, theme);
            ui.add_space(8.0);
            player_row(
                ui,
                theme,
                &engine_name,
                &engine_detail,
                engine_to_move,
                engine_thinking,
                engine_clock.as_deref(),
                engine_flagged,
            );
        } else {
            player_row(
                ui,
                theme,
                &engine_name,
                &engine_detail,
                engine_to_move,
                engine_thinking,
                engine_clock.as_deref(),
                engine_flagged,
            );
            ui.add_space(8.0);
            widgets::divider(ui, theme);
            ui.add_space(8.0);
            player_row(
                ui,
                theme,
                &player,
                "You",
                player_to_move,
                false,
                player_clock.as_deref(),
                player_flagged,
            );
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!(
                "{} played · {}",
                ply_label(state.game.ply()),
                state.control.label()
            ))
            .font(fonts::mono(10.5))
            .color(theme.text_dim.c()),
        );
    });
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

#[allow(clippy::too_many_arguments)]
fn player_row(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    name: &str,
    detail: &str,
    to_move: bool,
    thinking: bool,
    time: Option<&str>,
    flagged: bool,
) {
    let total_w = ui.available_width();
    let clock_w = if time.is_some() { 64.0 } else { 0.0 };
    let mid_w = (total_w
        - 30.0
        - 10.0
        - if time.is_some() { clock_w + 10.0 } else { 0.0 })
    .max(60.0);
    ui.allocate_ui_with_layout(
        vec2(total_w, PLAYER_ROW_H),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let (rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::hover());
            ui.painter()
                .circle_filled(rect.center(), 14.0, theme.accent.with_alpha(24));
            ui.painter().circle_stroke(
                rect.center(),
                14.0,
                egui::Stroke::new(1.0, theme.accent.with_alpha(120)),
            );
            let initials: String = name
                .split_whitespace()
                .filter_map(|w| w.chars().find(|c| c.is_alphabetic()))
                .take(2)
                .collect();
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                initials.to_uppercase(),
                fonts::heading(11.0),
                theme.accent.c(),
            );
            ui.allocate_ui_with_layout(
                vec2(mid_w, PLAYER_ROW_H),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.allocate_ui_with_layout(
                        vec2(mid_w, 18.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(name)
                                        .font(fonts::heading(13.0))
                                        .color(theme.text.c()),
                                )
                                .truncate(),
                            );
                        },
                    );
                    ui.allocate_ui_with_layout(
                        vec2(mid_w, 14.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(detail)
                                        .font(fonts::mono(9.5))
                                        .color(theme.text_dim.c()),
                                )
                                .truncate(),
                            );
                        },
                    );
                    // Reserved status/thinking slot: same height and width
                    // whether the opponent is thinking or not.
                    ui.allocate_ui_with_layout(
                        vec2(mid_w, 16.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            let (dot_rect, _) =
                                ui.allocate_exact_size(vec2(8.0, 16.0), egui::Sense::hover());
                            if thinking {
                                let t = ui.input(|i| i.time);
                                let pulse = 0.5 + 0.5 * (t * 4.0).sin() as f32;
                                ui.painter().circle_filled(
                                    dot_rect.center(),
                                    3.0,
                                    theme.accent.with_alpha((90.0 + 130.0 * pulse) as u8),
                                );
                                ui.ctx().request_repaint_after(Duration::from_millis(60));
                            }
                            let (label, colour) = if thinking {
                                ("Opponent is thinking…".to_string(), theme.text.c())
                            } else if to_move {
                                ("To move".to_string(), theme.text.c())
                            } else {
                                ("Waiting".to_string(), theme.text_dim.c())
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(label)
                                        .font(egui::FontId::proportional(10.5))
                                        .color(colour),
                                )
                                .truncate(),
                            );
                        },
                    );
                },
            );
            if let Some(time) = time {
                let colour = if flagged {
                    theme.bad.c()
                } else if to_move {
                    theme.text.c()
                } else {
                    theme.text_dim.c()
                };
                ui.allocate_ui_with_layout(
                    vec2(clock_w, PLAYER_ROW_H),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(time).font(fonts::mono(17.0)).color(colour))
                                .truncate(),
                        );
                    },
                );
            }
        },
    );
}

fn game_card(app: &mut App, ui: &mut egui::Ui, theme: &crate::theme::Theme) -> Option<GameCommand> {
    let (
        ply,
        saved,
        plan,
        book,
        session,
        finished,
        player_turn,
        can_takeback,
        confirm,
        saving,
        can_hint,
        hint_pending,
        hint_shown,
        draw_pending,
        draw_cooldown,
    ) = {
        let state = app.live.as_ref()?;
        (
            state.game.ply(),
            state.saved_id,
            state.plan.mechanism(),
            state
                .book
                .as_ref()
                .filter(|b| !b.is_empty())
                .map(|b| b.title),
            state.session,
            state.finished(),
            state.is_player_turn(),
            state.game.ply() >= 2,
            state.confirm_resign,
            state.save_job.is_some(),
            state.can_hint(),
            state.hint_pending.is_some(),
            state.hint_arrow.is_some(),
            state.draw_pending.is_some(),
            state.draw_cooldown,
        )
    };

    let mut command = None;
    let mut confirm_resign = confirm;
    let mut resign_now = false;
    let mut hint_now = false;

    widgets::card(ui, theme, 14.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "This game");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::chip(ui, theme, &format!("ply {ply}"), theme.text_dim.c());
            });
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new(plan)
                .font(fonts::mono(10.0))
                .color(theme.text_dim.c()),
        );
        if let Some(title) = book {
            // The repertoire the opponent is actually rehearsing.
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!("Book · {title}"))
                    .font(fonts::mono(10.0))
                    .color(theme.text_dim.c()),
            );
        }
        ui.add_space(2.0);
        ui.label(
            RichText::new(if saving {
                "Saving game…".to_string()
            } else {
                match saved {
                    Some(id) => format!("Saved · game #{id}"),
                    None if ply > 0 => "Unsaved · saves when the game ends".to_string(),
                    None => "No moves yet".to_string(),
                }
            })
            .font(fonts::mono(10.5))
            .color(theme.text_dim.c()),
        );
        if let Some(session) = session {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("Result · {}", session.label()))
                    .font(fonts::mono(11.0))
                    .color(theme.text_dim.c()),
            );
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            // On-demand hint: only exists when setup allowed hints for this
            // game, and only while it is the player's turn. Never automatic.
            if can_hint {
                if hint_pending || hint_shown {
                    let _ = widgets::disabled_button(ui, theme, "Hint");
                } else if widgets::button(ui, theme, "Hint", ButtonKind::Secondary).clicked() {
                    hint_now = true;
                }
            }
            let save_label = if saving { "Saving…" } else { "Save game now" };
            if widgets::button(ui, theme, save_label, ButtonKind::Secondary).clicked() && !saving {
                save_current(app);
            }
            if can_takeback && widgets::button(ui, theme, "Take back", ButtonKind::Ghost).clicked()
            {
                command = Some(GameCommand::Takeback);
            }
            if !finished && player_turn {
                if draw_pending || draw_cooldown > 0 {
                    let _ = widgets::disabled_button(ui, theme, "Offer draw");
                } else if widgets::button(ui, theme, "Offer draw", ButtonKind::Ghost).clicked() {
                    command = Some(GameCommand::Draw);
                }
            }
            if !finished && !confirm_resign
                && widgets::button(ui, theme, "Resign", ButtonKind::Secondary).clicked()
            {
                confirm_resign = true;
            }
        });
        // Resign asks first, so a misclick cannot end the game.
        if confirm_resign && !finished {
            ui.add_space(6.0);
            ui.label(
                RichText::new("Resign this game?")
                    .font(fonts::heading(12.5))
                    .color(theme.text.c()),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, theme, "Confirm", ButtonKind::Danger).clicked() {
                    resign_now = true;
                    confirm_resign = false;
                }
                if widgets::button(ui, theme, "Cancel", ButtonKind::Ghost).clicked() {
                    confirm_resign = false;
                }
            });
        }
    });

    if let Some(state) = app.live.as_mut() {
        state.confirm_resign = confirm_resign;
    }
    if resign_now {
        command = Some(GameCommand::Resign);
    }
    if hint_now {
        request_hint(app);
    }
    command
}

/// Ask the coach engine for one hint in the current position. Only called
/// from the Hint button; never scheduled automatically.
fn request_hint(app: &mut App) {
    let Some(state) = app.live.as_ref() else {
        return;
    };
    if !state.can_hint() {
        return;
    }
    if state.hint_pending.is_some() || state.hint_arrow.is_some() {
        return;
    }
    if !app.engine.is_ready(EngineRole::Coach) {
        if let Some(state) = app.live.as_mut() {
            state.error = Some("the hint engine is still starting".into());
        }
        return;
    }
    let mut request = AnalyzeRequest::new(0, state.game.start().fen.clone());
    request.moves = state.game.uci_history();
    request.movetime_ms = Some(HINT_MOVETIME_MS);
    request.multipv = Some(1);
    let hint_ply = state.game.ply();
    match app.engine.analyze(EngineRole::Coach, request) {
        Some(id) => {
            if let Some(state) = app.live.as_mut() {
                state.hint_pending = Some((id, hint_ply));
                state.hint_arrow = None;
                state.error = None;
            }
        }
        None => {
            if let Some(state) = app.live.as_mut() {
                state.error = Some("the hint engine is not accepting work".into());
            }
        }
    }
}

/// The rail's analysis card: Moves, Coach and Lines.
fn analysis_card(app: &mut App, ui: &mut egui::Ui, theme: &crate::theme::Theme) {
    let Some(state) = app.live.as_ref() else {
        return;
    };
    if !state.live_review() {
        return;
    }
    let mut tab = state.rail_tab;
    let mut strict = state.coach.strictness;
    let mut show_eval = state.coach.show_eval;
    let mut show_arrow = state.coach.show_arrow;
    let mut changed = false;
    let mut strict_changed = false;
    let analysing = state.coach.analysing;
    let depth = state.coach.eval_at(state.game.ply()).map(|e| e.depth);
    let graded = state.coach.graded_count();

    widgets::card(ui, theme, 12.0, |ui| {
        widgets::segmented(
            ui,
            theme,
            ui.scope_id().with("rail-tabs"),
            &["Moves", "Coach", "Lines"],
            &mut tab,
        );
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            if toggle_chip(ui, theme, "Eval", show_eval) {
                show_eval = !show_eval;
                changed = true;
            }
            ui.add_space(4.0);
            if toggle_chip(ui, theme, "Arrow", show_arrow) {
                show_arrow = !show_arrow;
                changed = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if analysing {
                    ui.spinner();
                }
                let label = match depth {
                    Some(d) => format!("depth {d}"),
                    None => "no eval".into(),
                };
                widgets::chip(ui, theme, &label, theme.text_dim.c());
                if graded > 0 {
                    widgets::chip(ui, theme, &format!("{graded} graded"), theme.text_dim.c());
                }
            });
        });
        ui.add_space(4.0);
        match tab {
            0 => moves_tab(app, ui, theme),
            1 => coach_tab(app, ui, theme, &mut strict, &mut strict_changed),
            _ => lines_tab(app, ui, theme, analysing),
        }
    });

    if let Some(state) = app.live.as_mut() {
        state.rail_tab = tab;
        state.coach.strictness = strict;
        state.coach.show_eval = show_eval;
        state.coach.show_arrow = show_arrow;
    }
    if changed || strict_changed {
        save_coach_settings(app);
    }
}

/// Bot-game move list: plain SAN moves only, with no badges, tooltips or coach
/// tabs.
fn plain_moves_card(app: &App, ui: &mut egui::Ui, theme: &crate::theme::Theme) {
    let Some(state) = app.live.as_ref() else {
        return;
    };
    widgets::card(ui, theme, 12.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Moves");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::chip(
                    ui,
                    theme,
                    &format!("ply {}", state.game.ply()),
                    theme.text_dim.c(),
                );
            });
        });
        ui.add_space(4.0);
        let pairs = state.game.move_pairs();
        if pairs.is_empty() {
            ui.label(
                RichText::new("Make a move to start the game.")
                    .font(egui::FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("live-moves-plain")
            .max_height(310.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("live-move-grid-plain")
                    .num_columns(3)
                    .spacing([10.0, 3.0])
                    .show(ui, |ui| {
                        for (n, white, black) in pairs {
                            ui.label(
                                RichText::new(format!("{n}."))
                                    .font(fonts::mono(11.0))
                                    .color(theme.text_dim.c()),
                            );
                            plain_move_cell(ui, theme, white);
                            plain_move_cell(ui, theme, black);
                            ui.end_row();
                        }
                    });
            });
    });
}

fn plain_move_cell(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    entry: Option<&chess_core::Entry>,
) {
    match entry {
        None => {
            ui.label(" ");
        }
        Some(entry) => {
            ui.horizontal(|ui| {
                ui.set_min_width(86.0);
                ui.label(
                    RichText::new(&entry.san)
                        .font(fonts::mono(11.5))
                        .color(theme.text.c()),
                );
            });
        }
    }
}

/// Every move, with the badge of its classification where one exists.
fn moves_tab(app: &App, ui: &mut egui::Ui, theme: &crate::theme::Theme) {
    let Some(state) = app.live.as_ref() else {
        return;
    };
    let pairs = state.game.move_pairs();
    if pairs.is_empty() {
        ui.label(
            RichText::new("Make a move to start the game.")
                .font(egui::FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("live-moves")
        .max_height(310.0)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Grid::new("live-move-grid")
                .num_columns(3)
                .spacing([10.0, 3.0])
                .show(ui, |ui| {
                    for (n, white, black) in pairs {
                        ui.label(
                            RichText::new(format!("{n}."))
                                .font(fonts::mono(11.0))
                                .color(theme.text_dim.c()),
                        );
                        let base = (n as usize - 1) * 2;
                        move_cell(ui, theme, white, state.coach.report_at(base));
                        move_cell(ui, theme, black, state.coach.report_at(base + 1));
                        ui.end_row();
                    }
                });
        });
}

fn move_cell(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    entry: Option<&chess_core::Entry>,
    report: Option<&MoveReport>,
) {
    match entry {
        None => {
            ui.label(" ");
        }
        Some(entry) => {
            ui.horizontal(|ui| {
                ui.set_min_width(86.0);
                let san = ui.label(
                    RichText::new(&entry.san)
                        .font(fonts::mono(11.5))
                        .color(theme.text.c()),
                );
                if let Some(report) = report {
                    san.on_hover_ui(|ui| report_tooltip(ui, theme, report));
                    let badge = crate::ui::badges::badge(ui, report.class, 15.0);
                    badge.on_hover_ui(|ui| report_tooltip(ui, theme, report));
                }
            });
        }
    }
}

/// What the coach knew about one move: both evaluations, what the move cost
/// and what Stockfish would have played instead.
fn report_tooltip(ui: &mut egui::Ui, theme: &crate::theme::Theme, report: &MoveReport) {
    // Both stored scores are from the mover's own point of view.
    let mover = if report.ply.is_multiple_of(2) {
        Color::White
    } else {
        Color::Black
    };
    ui.label(
        RichText::new(format!(
            "{} · {}",
            report.note.classification.label(),
            colour_name(mover)
        ))
        .font(fonts::heading(11.0))
        .color(crate::ui::badges::colour(report.class)),
    );
    ui.label(
        RichText::new(format!(
            "{} to {}",
            score_text(report.eval_before, mover),
            score_text(report.eval_after, mover)
        ))
        .font(fonts::mono(10.5))
        .color(theme.text.c()),
    );
    if report.note.loss_pct >= 0.5 {
        ui.label(
            RichText::new(format!(
                "Cost {:.0}% of the expected score",
                report.note.loss_pct
            ))
            .font(egui::FontId::proportional(10.5))
            .color(theme.text_dim.c()),
        );
    }
    if let Some(engine) = &report.note.engine {
        ui.label(
            RichText::new(engine)
                .font(egui::FontId::proportional(10.5))
                .color(theme.text_dim.c()),
        );
    }
}

/// The coach's notes, newest first, filtered by the chosen strictness.
fn coach_tab(
    app: &App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    strict: &mut Strictness,
    changed: &mut bool,
) {
    let mut index = Strictness::ALL
        .iter()
        .position(|s| s == strict)
        .unwrap_or(2);
    if widgets::segmented(
        ui,
        theme,
        ui.scope_id().with("coach-strictness"),
        &["Silent", "Blunders", "Full"],
        &mut index,
    ) {
        *strict = Strictness::ALL[index];
        *changed = true;
    }
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        widgets::chip(ui, theme, strict.label(), theme.text_dim.c());
        ui.label(
            RichText::new(strict.description())
                .font(egui::FontId::proportional(10.5))
                .color(theme.text_dim.c()),
        );
    });

    let Some(state) = app.live.as_ref() else {
        return;
    };
    if let Some(err) = &state.coach.last_error {
        ui.add_space(3.0);
        ui.label(
            RichText::new(err)
                .font(egui::FontId::proportional(11.0))
                .color(theme.bad.c()),
        );
    }
    if *strict == Strictness::Silent {
        return;
    }
    ui.add_space(6.0);
    let notes: Vec<&MoveReport> = state
        .coach
        .reports()
        .rev()
        .filter(|r| strict.shows(r.class))
        .collect();
    if notes.is_empty() {
        ui.label(
            RichText::new(if state.coach.analysing {
                app.locale
                    .pick("Analysing this position…", "Analyzing this position…")
            } else {
                "Nothing to flag yet."
            })
            .font(egui::FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("live-coach")
        .max_height(330.0)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for report in notes {
                ui.horizontal(|ui| {
                    crate::ui::badges::badge(ui, report.class, 16.0);
                    widgets::chip(
                        ui,
                        theme,
                        report.class.label(),
                        crate::ui::badges::colour(report.class),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{} {}", report.move_label(), report.san))
                                .font(fonts::mono(11.0))
                                .color(theme.text.c()),
                        );
                    });
                });
                ui.horizontal(|ui| {
                    if let Some(primary) = report.note.primary {
                        widgets::chip(ui, theme, primary.label(), theme.text_dim.c());
                    }
                    let others: Vec<&str> = report
                        .note
                        .observations
                        .iter()
                        .skip(1)
                        .map(|o| o.theme.label())
                        .take(3)
                        .collect();
                    if !others.is_empty() {
                        ui.label(
                            RichText::new(others.join(" · "))
                                .font(egui::FontId::proportional(10.0))
                                .color(theme.text_dim.c()),
                        );
                    }
                });
                ui.add_space(3.0);
                for (i, paragraph) in report.note.paragraphs().iter().enumerate() {
                    let colour = if i == 0 {
                        theme.text.c()
                    } else {
                        theme.text_dim.c()
                    };
                    ui.label(
                        RichText::new(paragraph)
                            .font(egui::FontId::proportional(11.0))
                            .color(colour),
                    );
                }
                ui.add_space(6.0);
                widgets::divider(ui, theme);
            }
        });
}

/// MultiPV lines for the position on the board, with the principal variation
/// played out in SAN.
fn lines_tab(app: &App, ui: &mut egui::Ui, theme: &crate::theme::Theme, analysing: bool) {
    let Some(state) = app.live.as_ref() else {
        return;
    };
    let position = state.game.position();
    let Some(eval) = state.coach.eval_at(state.game.ply()) else {
        ui.label(
            RichText::new(if analysing {
                app.locale.pick(
                    "The coach engine is analysing this position…",
                    "The coach engine is analyzing this position…",
                )
            } else {
                "No evaluation for this position yet."
            })
            .font(egui::FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        return;
    };
    if let Some(score) = eval.score() {
        widgets::mono(
            ui,
            theme,
            &format!(
                "{} · depth {} · {} lines",
                score_text(score, state.game.turn()),
                eval.depth,
                eval.lines.len()
            ),
            11.0,
            Some(theme.text_dim.c()),
        );
    }
    if let (Some(best), Some(second)) = (eval.best(), eval.second()) {
        let gap = review::expectation(best.score.centipawns())
            - review::expectation(second.score.centipawns());
        if gap >= review::GREAT_GAP {
            ui.add_space(3.0);
            widgets::chip(
                ui,
                theme,
                &format!("only move · {:.0}% ahead of the next", gap * 100.0),
                crate::ui::badges::colour(Classification::Great),
            );
        }
    }
    ui.add_space(4.0);
    egui::ScrollArea::vertical()
        .id_salt("live-lines")
        .max_height(310.0)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (i, line) in eval.lines.iter().enumerate() {
                ui.horizontal(|ui| {
                    widgets::chip(ui, theme, &format!("{}", i + 1), theme.text_dim.c());
                    ui.label(
                        RichText::new(score_text(line.score, state.game.turn()))
                            .font(fonts::mono(11.0))
                            .color(theme.text.c()),
                    );
                });
                let pv: Vec<String> = if line.pv.is_empty() {
                    vec![line.uci.clone()]
                } else {
                    line.pv.clone()
                };
                let text = pv_san(position, &pv, 7).join(" ");
                ui.label(
                    RichText::new(text)
                        .font(fonts::mono(10.5))
                        .color(theme.text_dim.c()),
                );
                ui.add_space(6.0);
            }
        });
}

/// White-relative score text, with mate shown as M rather than centipawns.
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

fn eval_chip(state: &LiveGameState) -> Option<String> {
    let score = state.coach.eval_at(state.game.ply())?.score()?;
    Some(format!("eval {}", score_text(score, state.game.turn())))
}

/// White's share of the expected score for the evaluation bar, from a score
/// that is relative to the side to move.
fn white_eval_share(score: Score, to_move: Color) -> f32 {
    let cp = score.centipawns();
    let white_cp = if to_move == Color::White { cp } else { -cp };
    review::expectation(white_cp) as f32
}

/// Time constant of the evaluation-bar smoothing (seconds).
pub(crate) const EVAL_SMOOTH_TAU: f64 = 0.12;

/// Move the displayed share toward the new target without snapping, except
/// on the first frame, a stale gap or a new game.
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
pub(crate) fn eval_bar_colours(theme: &crate::theme::Theme) -> (egui::Color32, egui::Color32) {
    (theme.surface_2.with_alpha(255), theme.text.with_alpha(255))
}

/// The vertical evaluation bar: white share from the bottom.
fn eval_bar(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    state: &mut LiveGameState,
    height: f32,
    show: bool,
) {
    // Always allocate the slot first so hiding the bar never moves the board.
    let (rect, _) = ui.allocate_exact_size(vec2(EVAL_BAR_W, height), egui::Sense::hover());
    let radius = egui::CornerRadius::same(4);
    let mut painted = false;
    if show
        && let Some(score) = state
            .coach
            .eval_at(state.game.ply())
            .and_then(|e| e.score())
    {
        let target = white_eval_share(score, state.game.turn());
        let now = ui.input(|i| i.time);
        let dt = state
            .eval_smooth_at
            .map(|t| (now - t).max(0.0))
            .unwrap_or(1.0);
        let share = smooth_eval_share(state.eval_smooth, target, dt);
        state.eval_smooth = Some(share);
        state.eval_smooth_at = Some(now);
        if (share - target).abs() > 0.001 {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        } else {
            state.eval_smooth = Some(target);
        }
        let (dark_side, light_side) = eval_bar_colours(theme);
        let painter = ui.painter();
        let split = rect.bottom() - rect.height() * share;
        if split > rect.top() + 1.0 {
            painter.rect_filled(
                egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), split)),
                radius,
                dark_side,
            );
        }
        if split < rect.bottom() - 1.0 {
            painter.rect_filled(
                egui::Rect::from_min_max(egui::pos2(rect.left(), split), rect.max),
                radius,
                light_side,
            );
        }
        painter.line_segment(
            [
                egui::pos2(rect.left(), rect.center().y),
                egui::pos2(rect.right(), rect.center().y),
            ],
            egui::Stroke::new(1.0, theme.accent.with_alpha(90)),
        );
        painted = true;
    }
    let painter = ui.painter();
    if !painted {
        painter.rect_filled(rect, radius, theme.bg.c());
    }
    painter.rect_stroke(
        rect,
        radius,
        egui::Stroke::new(1.0, theme.border.c()),
        egui::StrokeKind::Inside,
    );
}

/// The hint arrow and the two most recent classification badges.
fn coach_overlay(state: &LiveGameState) -> BoardOverlay {
    let mut overlay = BoardOverlay {
        blindfold: state.blindfold,
        ..BoardOverlay::default()
    };
    // An on-demand hint arrow, only when this game allowed hints. It is set
    // by the Hint button and cleared on the next move.
    if state.allow_hints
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

/// A small clickable chip, used for the Eval and Arrow toggles.
fn toggle_chip(ui: &mut egui::Ui, theme: &crate::theme::Theme, label: &str, on: bool) -> bool {
    let colour = if on {
        theme.accent.c()
    } else {
        theme.text_dim.c()
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::heading(10.5), colour);
    let size = galley.size() + egui::vec2(16.0, 7.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let fill = if on {
        theme.accent.with_alpha(34)
    } else {
        theme.text.with_alpha(8)
    };
    let stroke = if on {
        theme.accent.with_alpha(150)
    } else {
        theme.border.c()
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(6), fill);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(6),
        egui::Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        fonts::heading(10.5),
        colour,
    );
    response.clicked()
}

fn saved_card(app: &mut App, ui: &mut egui::Ui, theme: &crate::theme::Theme) {
    let Some(state) = app.live.as_ref() else {
        return;
    };
    let loading = !state.saved_games_loaded;
    let games = state.saved_games.clone();
    let opening = state.reopening;
    let error = state.saved_games_error.clone();
    widgets::card(ui, theme, 14.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Saved games");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, theme, "All games", ButtonKind::Ghost).clicked() {
                    app.navigate(Route::Accounts, ui.ctx());
                }
            });
        });
        ui.add_space(4.0);
        if loading && games.is_empty() {
            ui.label(
                RichText::new("Loading saved games…")
                    .font(egui::FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        if let Some(error) = error {
            ui.label(
                RichText::new(format!("Could not list saved games: {error}"))
                    .font(egui::FontId::proportional(11.5))
                    .color(theme.bad.c()),
            );
            return;
        }
        if games.is_empty() {
            ui.label(
                RichText::new("Games appear here once played.")
                    .font(egui::FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        for game in games {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} · {} · {} plies",
                        game.title(),
                        game.result_label(),
                        game.ply_count
                    ))
                    .font(egui::FontId::proportional(11.5))
                    .color(theme.text.c()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if opening == Some(game.id) {
                        "Opening…"
                    } else {
                        "Open"
                    };
                    if widgets::button(ui, theme, label, ButtonKind::Ghost).clicked()
                        && opening.is_none()
                    {
                        reopen(app, game.id);
                    }
                });
            });
        }
    });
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
}

/// Submit the typed move input as UCI or SAN.
fn submit_typed_move(app: &mut App) {
    let text = match app.live.as_ref() {
        Some(state) if !state.typed_move.trim().is_empty() => state.typed_move.trim().to_string(),
        _ => return,
    };
    let parsed = app
        .live
        .as_ref()
        .and_then(|state| state.game.parse_move_input(&text));
    let Some(mv) = parsed else {
        if let Some(state) = app.live.as_mut() {
            state.error = Some(format!(
                "Could not read the move '{text}'. Use UCI (e2e4) or SAN (Nf3)."
            ));
        }
        return;
    };
    let from = chess_core::move_from(mv);
    let to = chess_core::move_to(mv);
    let promotion = chess_core::promotion_role(mv);
    if let Some(state) = app.live.as_mut() {
        state.typed_move.clear();
    }
    if let (Some(from), Some(to)) = (from, to) {
        play_player_move(app, from, to, promotion);
    }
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
                app.toast(format!("Game saved (#{})", done.game_id), false);
            }
            Err(e) => {
                if let Some(state) = app.live.as_mut() {
                    state.saved_games_loaded = false;
                }
                app.toast(format!("Could not save the game: {e}"), true);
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
