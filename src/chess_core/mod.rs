//! Chess rules layer.
//!
//! All rules come from `shakmaty`: legal move generation, SAN, FEN, castling,
//! en passant, promotion, insufficient material and Zobrist hashing. This
//! module adds the things a game session needs on top of a bare position:
//! an ordered history, threefold repetition, the fifty-move claim, PGN, and
//! the small conversions the board and the engine speak (square indices, UCI
//! coordinates).
//!
//! Nothing here talks to the UI, and nothing here invents a chess rule that
//! shakmaty already implements.

pub mod pgn_tree;
pub mod tree;

use std::fmt;

use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::zobrist::Zobrist64;
use shakmaty::{
    Board, CastlingMode, Chess, Color, EnPassantMode, KnownOutcome, Move, Outcome, Position, Role,
    Square,
};

/// A position a game can be started from.
///
/// Stored so a game can be reset, exported and replayed, and so handicap
/// starts (Step 4) only need a different setup, not a different game type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartPosition {
    pub fen: String,
}

impl StartPosition {
    pub fn standard() -> Self {
        Self {
            fen: Fen::from_position(&Chess::default(), EnPassantMode::Legal).to_string(),
        }
    }

    pub fn from_fen(fen: &str) -> Result<Self, CoreError> {
        let parsed = parse_fen(fen)?;
        Ok(Self {
            fen: Fen::from_position(&parsed, EnPassantMode::Legal).to_string(),
        })
    }

    fn position(&self) -> Result<Chess, CoreError> {
        parse_fen(&self.fen)
    }
}

/// How a game ended under the rules of chess.
///
/// Resignation, agreed draws and time forfeits are session events, not rules
/// events, so they are tracked by the gameplay session instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameEnd {
    Checkmate { winner: Color },
    Stalemate,
    InsufficientMaterial,
    ThreefoldRepetition,
    FiftyMoveRule,
}

impl GameEnd {
    /// PGN result token for this ending.
    pub fn result(self) -> &'static str {
        match self {
            GameEnd::Checkmate {
                winner: Color::White,
            } => "1-0",
            GameEnd::Checkmate {
                winner: Color::Black,
            } => "0-1",
            GameEnd::Stalemate
            | GameEnd::InsufficientMaterial
            | GameEnd::ThreefoldRepetition
            | GameEnd::FiftyMoveRule => "1/2-1/2",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GameEnd::Checkmate { .. } => "Checkmate",
            GameEnd::Stalemate => "Stalemate",
            GameEnd::InsufficientMaterial => "Insufficient material",
            GameEnd::ThreefoldRepetition => "Threefold repetition",
            GameEnd::FiftyMoveRule => "Fifty-move rule",
        }
    }
}

/// One played move, kept with the SAN the interface and PGN both use.
#[derive(Clone, Debug)]
pub struct Entry {
    pub mv: Move,
    pub uci: String,
    pub san: String,
}

/// A game in progress: a start position, the moves played, and the current
/// position. Cloning is cheap enough for the review board later on.
#[derive(Clone, Debug)]
pub struct Game {
    start: StartPosition,
    pos: Chess,
    entries: Vec<Entry>,
    /// Hash of the start position and of every position reached since.
    hashes: Vec<u64>,
}

impl Default for Game {
    fn default() -> Self {
        Self::new()
    }
}

impl Game {
    pub fn new() -> Self {
        Self::from_start(StartPosition::standard()).expect("standard start position parses")
    }

    pub fn from_fen(fen: &str) -> Result<Self, CoreError> {
        Self::from_start(StartPosition::from_fen(fen)?)
    }

    pub fn from_start(start: StartPosition) -> Result<Self, CoreError> {
        let pos = start.position()?;
        let hash = pos.zobrist_hash::<Zobrist64>(EnPassantMode::Legal).0;
        Ok(Self {
            start,
            pos,
            entries: Vec::new(),
            hashes: vec![hash],
        })
    }

    pub fn start(&self) -> &StartPosition {
        &self.start
    }

    pub fn position(&self) -> &Chess {
        &self.pos
    }

    pub fn board(&self) -> &Board {
        self.pos.board()
    }

    pub fn turn(&self) -> Color {
        self.pos.turn()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn ply(&self) -> usize {
        self.entries.len()
    }

    /// The move that produced the current position, if any.
    pub fn last_entry(&self) -> Option<&Entry> {
        self.entries.last()
    }

    pub fn legal_moves(&self) -> Vec<Move> {
        self.pos.legal_moves().into_iter().collect()
    }

    /// Legal moves that start on `from`, used by the board's selection.
    pub fn moves_from(&self, from: Square) -> Vec<Move> {
        self.legal_moves()
            .into_iter()
            .filter(|m| move_from(*m) == Some(from))
            .collect()
    }

    /// The single legal move that matches a from/to pair, if one exists.
    ///
    /// When a pawn reaches the last rank several moves share the same from/to
    /// pair and differ only in promotion piece, so the caller supplies the
    /// role it wants; `None` picks the queen, which is what the board's
    /// quick-drag path uses.
    pub fn find_move(&self, from: Square, to: Square, promotion: Option<Role>) -> Option<Move> {
        let candidates: Vec<Move> = self
            .legal_moves()
            .into_iter()
            .filter(|m| move_from(*m) == Some(from) && move_to(*m) == Some(to))
            .collect();
        if candidates.is_empty() {
            return None;
        }
        if candidates.len() == 1 {
            return candidates.first().copied();
        }
        let wanted = promotion.unwrap_or(Role::Queen);
        candidates
            .into_iter()
            .find(|m| promotion_role(*m) == Some(wanted))
    }

    pub fn requires_promotion(&self, from: Square, to: Square) -> bool {
        self.moves_from(from)
            .iter()
            .any(|m| move_to(*m) == Some(to) && promotion_role(*m).is_some())
    }

    pub fn play(&mut self, mv: Move) -> Result<&Entry, CoreError> {
        let san = SanPlus::from_move(self.pos.clone(), mv).to_string();
        let next = self.pos.clone().play(mv)?;
        let hash = next.zobrist_hash::<Zobrist64>(EnPassantMode::Legal).0;
        self.pos = next;
        self.hashes.push(hash);
        self.entries.push(Entry {
            mv,
            uci: move_to_uci(mv),
            san,
        });
        Ok(self.entries.last().expect("just pushed"))
    }

    /// Play a move given in UCI coordinates, e.g. `e2e4` or `e7e8q`.
    pub fn play_uci(&mut self, uci: &str) -> Result<&Entry, CoreError> {
        let mv = self
            .legal_moves()
            .into_iter()
            .find(|m| move_to_uci(*m).eq_ignore_ascii_case(uci))
            .ok_or_else(|| CoreError::IllegalMove(uci.to_string()))?;
        self.play(mv)
    }

    /// A copy of this game rewound (or played forward) to `ply` moves.
    ///
    /// Used for read-only history browsing, which must not disturb the live
    /// game or its clocks.
    pub fn position_at(&self, ply: usize) -> Self {
        let target = ply.min(self.entries.len());
        let mut game = Self::from_start(self.start.clone()).unwrap_or_else(|_| Self::new());
        for entry in &self.entries[..target] {
            if game.play(entry.mv).is_err() {
                break;
            }
        }
        game
    }

    /// Take back the last move.
    pub fn undo(&mut self) -> Option<Entry> {
        let entry = self.entries.pop()?;
        self.hashes.pop();
        let replay_start = self.start.position().ok()?;
        let mut pos = replay_start;
        for e in &self.entries {
            pos = pos.play(e.mv).ok()?;
        }
        self.pos = pos;
        Some(entry)
    }

    /// Take back several plies, returning how many were actually removed.
    pub fn take_back(&mut self, plies: usize) -> usize {
        let mut taken = 0;
        for _ in 0..plies {
            if self.undo().is_none() {
                break;
            }
            taken += 1;
        }
        taken
    }

    pub fn is_check(&self) -> bool {
        self.pos.is_check()
    }

    pub fn is_checkmate(&self) -> bool {
        self.pos.is_checkmate()
    }

    pub fn is_stalemate(&self) -> bool {
        self.pos.is_stalemate()
    }

    /// How often the current position has occurred, counting the present one.
    pub fn repetition_count(&self) -> usize {
        let Some(current) = self.hashes.last() else {
            return 1;
        };
        self.hashes.iter().filter(|h| *h == current).count()
    }

    pub fn is_threefold(&self) -> bool {
        self.repetition_count() >= 3
    }

    pub fn is_fifty_move(&self) -> bool {
        self.pos.halfmoves() >= 100
    }

    /// The rules-level end of the game, if it has ended.
    pub fn end(&self) -> Option<GameEnd> {
        if let Outcome::Known(outcome) = self.pos.outcome() {
            return Some(match outcome {
                KnownOutcome::Decisive { winner } => GameEnd::Checkmate { winner },
                KnownOutcome::Draw => {
                    if self.pos.is_stalemate() {
                        GameEnd::Stalemate
                    } else {
                        GameEnd::InsufficientMaterial
                    }
                }
            });
        }
        if self.is_threefold() {
            return Some(GameEnd::ThreefoldRepetition);
        }
        if self.is_fifty_move() {
            return Some(GameEnd::FiftyMoveRule);
        }
        None
    }

    #[allow(dead_code)] // rules-API convenience; the UI checks `end()` directly.
    pub fn is_over(&self) -> bool {
        self.end().is_some()
    }

    /// FEN of the current position.
    pub fn fen(&self) -> String {
        Fen::from_position(&self.pos, EnPassantMode::Legal).to_string()
    }

    /// FEN of the position after `uci`, without changing this game.
    ///
    /// The strength layer inspects a candidate move before playing it: the
    /// position it creates decides whether the opponent has a one-move mate
    /// available. `None` means the move is not legal here.
    pub fn fen_after_uci(&self, uci: &str) -> Option<String> {
        let mv = self
            .legal_moves()
            .into_iter()
            .find(|m| move_to_uci(*m).eq_ignore_ascii_case(uci))?;
        let next = self.pos.clone().play(mv).ok()?;
        Some(Fen::from_position(&next, EnPassantMode::Legal).to_string())
    }

    /// Parse a player's typed move as UCI (`e2e4`, `e7e8q`) or SAN (`Nf3`).
    pub fn parse_move_input(&self, text: &str) -> Option<Move> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if let Some(mv) = parse_uci(&self.pos, text) {
            return Some(mv);
        }
        shakmaty::san::San::from_ascii(text.as_bytes())
            .ok()
            .and_then(|san| san.to_move(&self.pos).ok())
    }

    /// Zobrist hash of the current position.
    pub fn hash(&self) -> u64 {
        self.hashes.last().copied().unwrap_or_default()
    }

    /// The SAN mainline, e.g. `["e4", "e5", "Nf3"]`.
    #[allow(dead_code)] // rules-API convenience; entries already carry SAN.
    pub fn san_history(&self) -> Vec<String> {
        self.entries.iter().map(|e| e.san.clone()).collect()
    }

    /// UCI mainline, used for `position ... moves` and for reopening games.
    pub fn uci_history(&self) -> Vec<String> {
        self.entries.iter().map(|e| e.uci.clone()).collect()
    }

    /// The final position of a game that has a result under the rules.
    pub fn result_token(&self) -> &'static str {
        match self.end() {
            Some(end) => end.result(),
            None => "*",
        }
    }

    /// Export the game as PGN, preserving the start position when it is not
    /// the standard one.
    pub fn to_pgn(&self, tags: &PgnTags) -> String {
        let mut out = String::new();
        let mut set = |key: &str, value: &str| {
            out.push_str(&format!("[{key} \"{}\"]\n", escape_tag(value)));
        };
        set("Event", &tags.event);
        set("Site", &tags.site);
        set("Date", &tags.date);
        set("Round", &tags.round);
        set("White", &tags.white);
        set("Black", &tags.black);
        set(
            "Result",
            tags.result.as_deref().unwrap_or(self.result_token()),
        );
        if let Some(eco) = &tags.eco {
            set("ECO", eco);
        }
        if let Some(opening) = &tags.opening {
            set("Opening", opening);
        }
        if !tags.time_control.is_empty() {
            set("TimeControl", &tags.time_control);
        }
        if let Some(termination) = &tags.termination {
            set("Termination", termination);
        }
        if self.start.fen != StartPosition::standard().fen {
            set(
                "FEN",
                &format!(
                    "{} 0 1",
                    self.start
                        .fen
                        .split(" 0 1")
                        .next()
                        .unwrap_or(&self.start.fen)
                ),
            );
            set("SetUp", "1");
        }
        out.push('\n');

        for (i, entry) in self.entries.iter().enumerate() {
            if i % 2 == 0 {
                out.push_str(&format!("{}. ", i / 2 + 1));
            }
            out.push_str(&entry.san);
            out.push(' ');
        }
        out.push_str(tags.result.as_deref().unwrap_or(self.result_token()));
        out.push('\n');
        out
    }

    /// The move list as numbered pairs, for the move table.
    pub fn move_pairs(&self) -> Vec<(u32, Option<&Entry>, Option<&Entry>)> {
        let mut rows = Vec::new();
        let mut i = 0;
        let mut number = 1;
        while i < self.entries.len() {
            let white = self.entries.get(i);
            let black = self.entries.get(i + 1);
            rows.push((number, white, black));
            i += 2;
            number += 1;
        }
        rows
    }
}

/// PGN header values. Empty strings are written as `?` where PGN requires it.
#[derive(Clone, Debug)]
pub struct PgnTags {
    pub event: String,
    pub site: String,
    pub date: String,
    pub round: String,
    pub white: String,
    pub black: String,
    pub result: Option<String>,
    pub eco: Option<String>,
    pub opening: Option<String>,
    pub time_control: String,
    pub termination: Option<String>,
}

impl Default for PgnTags {
    fn default() -> Self {
        Self {
            event: "Chess Trainer".into(),
            site: "Chess Trainer".into(),
            date: "????.??.??".into(),
            round: "-".into(),
            white: "Player".into(),
            black: "Stockfish 19".into(),
            result: None,
            eco: None,
            opening: None,
            time_control: String::new(),
            termination: None,
        }
    }
}

impl PgnTags {
    pub fn with_players(white: impl Into<String>, black: impl Into<String>) -> Self {
        Self {
            white: white.into(),
            black: black.into(),
            ..Default::default()
        }
    }

    /// Read the headers of a parsed game, keeping the names it was archived
    /// under. A missing header keeps the default, so a hand-written PGN still
    /// produces a complete set.
    pub fn from_map(tags: &std::collections::BTreeMap<String, String>) -> Self {
        let get = |name: &str| tags.get(name).cloned().unwrap_or_default();
        let opt = |name: &str| tags.get(name).filter(|v| !v.is_empty()).cloned();
        let mut out = Self::default();
        if !get("Event").is_empty() {
            out.event = get("Event");
        }
        if !get("Site").is_empty() {
            out.site = get("Site");
        }
        if !get("Date").is_empty() {
            out.date = get("Date");
        }
        if !get("Round").is_empty() {
            out.round = get("Round");
        }
        if !get("White").is_empty() {
            out.white = get("White");
        }
        if !get("Black").is_empty() {
            out.black = get("Black");
        }
        if !get("TimeControl").is_empty() {
            out.time_control = get("TimeControl");
        }
        out.result = opt("Result");
        out.eco = opt("ECO");
        out.opening = opt("Opening");
        out.termination = opt("Termination");
        out
    }

    /// Today's date in the PGN `YYYY.MM.DD` form.
    pub fn dated(mut self) -> Self {
        #[cfg(feature = "capture-tool")]
        let captured = crate::capture::fixed_now_secs_u64();
        #[cfg(not(feature = "capture-tool"))]
        let captured: Option<u64> = None;
        let now = captured.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
        });
        self.date = pgn_date_from_unix(now);
        self
    }
}

/// Convert a Unix timestamp to the PGN date format, in UTC.
pub fn pgn_date_from_unix(secs: u64) -> String {
    let days = secs / 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    format!("{year:04}.{month:02}.{day:02}")
}

/// Howard Hinnant's days-to-civil algorithm, so no date crate is needed.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn escape_tag(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// One game read out of a PGN file, with enough context to rebuild it.
#[derive(Clone, Debug, Default)]
pub struct ParsedGame {
    pub tags: std::collections::BTreeMap<String, String>,
    pub start_fen: Option<String>,
    pub sans: Vec<String>,
    pub result: Option<String>,
}

/// Rebuild a playable game from a parsed PGN game.
///
/// Returns the game and every SAN that could not be replayed, so a partially
/// corrupt file is reported rather than silently truncated.
pub fn game_from_parsed(parsed: &ParsedGame) -> Result<(Game, Vec<String>), CoreError> {
    crate::ui_thread_guard!("game_from_parsed (PGN replay)");
    let mut game = match &parsed.start_fen {
        Some(fen) => Game::from_fen(fen)?,
        None => Game::new(),
    };
    let mut skipped = Vec::new();
    for san in &parsed.sans {
        match san_to_move(&game, san) {
            Some(mv) => {
                if game.play(mv).is_err() {
                    skipped.push(san.clone());
                }
            }
            None => skipped.push(san.clone()),
        }
    }
    Ok((game, skipped))
}

fn san_to_move(game: &Game, san: &str) -> Option<Move> {
    let parsed = SanPlus::from_ascii(san.as_bytes()).ok()?;
    parsed.san.to_move(game.position()).ok()
}

/// Parse every game in a PGN document.
///
/// Parsing uses pgn-reader; replaying the SAN uses shakmaty. Variations are
/// skipped here because Step 2 only needs mainlines; Step 6 adds the variation
/// tree.
pub fn parse_pgn(pgn: &str) -> Result<Vec<ParsedGame>, CoreError> {
    crate::ui_thread_guard!("parse_pgn (PGN parse)");
    use pgn_reader::{RawTag, Reader, SanPlus as PgnSanPlus, Skip, Visitor};
    use std::ops::ControlFlow;

    struct Collector {
        tags: Vec<(String, String)>,
    }

    impl Visitor for Collector {
        type Tags = Vec<(String, String)>;
        type Movetext = Vec<String>;
        type Output = ParsedGame;

        fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
            ControlFlow::Continue(Vec::new())
        }

        fn tag(
            &mut self,
            tags: &mut Self::Tags,
            name: &[u8],
            value: RawTag<'_>,
        ) -> ControlFlow<Self::Output> {
            if let (Ok(name), Ok(value)) = (
                std::str::from_utf8(name),
                std::str::from_utf8(&value.decode()),
            ) {
                tags.push((name.to_string(), value.to_string()));
            }
            ControlFlow::Continue(())
        }

        fn begin_movetext(
            &mut self,
            tags: Self::Tags,
        ) -> ControlFlow<Self::Output, Self::Movetext> {
            self.tags = tags;
            ControlFlow::Continue(Vec::new())
        }

        fn san(
            &mut self,
            movetext: &mut Self::Movetext,
            san_plus: PgnSanPlus,
        ) -> ControlFlow<Self::Output> {
            movetext.push(san_plus.to_string());
            ControlFlow::Continue(())
        }

        fn begin_variation(
            &mut self,
            _movetext: &mut Self::Movetext,
        ) -> ControlFlow<Self::Output, Skip> {
            ControlFlow::Continue(Skip(true))
        }

        fn end_game(&mut self, movetext: Self::Movetext) -> Self::Output {
            let mut game = ParsedGame::default();
            for (name, value) in std::mem::take(&mut self.tags) {
                game.tags.insert(name, value);
            }
            game.start_fen = game.tags.get("FEN").cloned();
            game.result = game.tags.get("Result").cloned();
            game.sans = movetext;
            game
        }
    }

    let mut reader = Reader::new(std::io::Cursor::new(pgn.as_bytes()));
    let mut collector = Collector { tags: Vec::new() };
    let mut games = Vec::new();
    loop {
        match reader.read_game(&mut collector) {
            Ok(Some(game)) => games.push(game),
            Ok(None) => break,
            Err(e) => return Err(CoreError::Pgn(e.to_string())),
        }
    }
    if games.is_empty() && !pgn.trim().is_empty() {
        return Err(CoreError::Pgn("no games found in input".into()));
    }
    Ok(games)
}

/// Errors raised by the rules layer.
#[derive(Debug)]
pub enum CoreError {
    Fen(String),
    IllegalMove(String),
    Pgn(String),
    Shakmaty(Box<shakmaty::PlayError<Chess>>),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::Fen(e) => write!(f, "invalid FEN: {e}"),
            CoreError::IllegalMove(m) => write!(f, "illegal move: {m}"),
            CoreError::Pgn(e) => write!(f, "PGN error: {e}"),
            CoreError::Shakmaty(e) => write!(f, "illegal move: {e}"),
        }
    }
}

impl std::error::Error for CoreError {}

impl From<shakmaty::PlayError<Chess>> for CoreError {
    fn from(e: shakmaty::PlayError<Chess>) -> Self {
        CoreError::Shakmaty(Box::new(e))
    }
}

/// True when the side to move in `fen` can mate with a single legal move.
///
/// This is the weakening layer's threat check, not a search: it answers only
/// "is there a mate in one here", which is the threat a beginner bot fails to
/// notice.
pub fn has_mate_in_one(fen: &str) -> bool {
    let Ok(pos) = parse_fen(fen) else {
        return false;
    };
    pos.legal_moves().iter().any(|&mv| {
        pos.clone()
            .play(mv)
            .map(|next| next.is_checkmate())
            .unwrap_or(false)
    })
}

fn parse_fen(fen: &str) -> Result<Chess, CoreError> {
    let parsed: Fen = fen
        .parse()
        .map_err(|e: shakmaty::fen::ParseFenError| CoreError::Fen(e.to_string()))?;
    parsed
        .into_position(CastlingMode::Standard)
        .map_err(|e| CoreError::Fen(e.to_string()))
}

/// The origin square of a move, for selection and highlighting.
pub fn move_from(mv: Move) -> Option<Square> {
    match mv {
        Move::Normal { from, .. } | Move::EnPassant { from, .. } => Some(from),
        Move::Castle { king, .. } => Some(king),
        Move::Put { .. } => None,
    }
}

/// The destination square of a move.
pub fn move_to(mv: Move) -> Option<Square> {
    match mv {
        Move::Normal { to, .. } | Move::EnPassant { to, .. } | Move::Put { to, .. } => Some(to),
        Move::Castle { king, rook } => {
            // Castling is written as the king's target square: g-file when the
            // rook is on the king's right, c-file when it is on the left.
            let kingside = rook.file() > king.file();
            let file = if kingside {
                shakmaty::File::G
            } else {
                shakmaty::File::C
            };
            Some(Square::from_coords(file, king.rank()))
        }
    }
}

/// The promotion role of a move, if it promotes.
pub fn promotion_role(mv: Move) -> Option<Role> {
    match mv {
        Move::Normal { promotion, .. } => promotion,
        _ => None,
    }
}

/// UCI long algebraic notation, e.g. `e2e4`, `e7e8q`.
pub fn move_to_uci(mv: Move) -> String {
    let square = |s: Square| s.to_string();
    match mv {
        Move::Normal {
            from,
            to,
            promotion,
            ..
        } => match promotion {
            Some(role) => format!("{}{}{}", square(from), square(to), role_char(role)),
            None => format!("{}{}", square(from), square(to)),
        },
        Move::EnPassant { from, to } => format!("{}{}", square(from), square(to)),
        Move::Castle { king, .. } => {
            let target = move_to(mv).unwrap_or(king);
            format!("{}{}", square(king), square(target))
        }
        Move::Put { role, to } => format!("{}@{}", role_char(role), square(to)),
    }
}

/// Parse a UCI move string against a position.
///
/// Engine output and opening-book entries arrive as text; this validates them
/// with the same rules the board uses, so nothing unmarked ever reaches the
/// game. Returns `None` for malformed or illegal moves.
pub fn parse_uci(position: &Chess, uci: &str) -> Option<Move> {
    shakmaty::uci::UciMove::from_ascii(uci.trim().as_bytes())
        .ok()?
        .to_move(position)
        .ok()
}

fn role_char(role: Role) -> char {
    match role {
        Role::Pawn => 'p',
        Role::Knight => 'n',
        Role::Bishop => 'b',
        Role::Rook => 'r',
        Role::Queen => 'q',
        Role::King => 'k',
    }
}

/// The piece standing on a square, as (colour, role).
pub fn piece_at(board: &Board, square: Square) -> Option<(Color, Role)> {
    board.piece_at(square).map(|p| (p.color, p.role))
}

/// The eight-by-eight view the board widget iterates.
///
/// `flip` puts Black at the bottom. `index` is the square index in
/// shakmaty's layout (a1 = 0, h8 = 63), so no coordinate maths leaks into the
/// drawing code.
pub fn squares(flip: bool) -> [[Square; 8]; 8] {
    let mut grid = [[Square::A1; 8]; 8];
    for row in 0..8u32 {
        for col in 0..8u32 {
            let (file, rank) = if flip { (7 - col, row) } else { (col, 7 - row) };
            grid[row as usize][col as usize] =
                Square::from_coords(shakmaty::File::new(file), shakmaty::Rank::new(rank));
        }
    }
    grid
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perft(game: &mut Game, depth: u32) -> u64 {
        if depth == 0 {
            return 1;
        }
        let mut total = 0;
        for mv in game.legal_moves() {
            let mut next = game.clone();
            next.play(mv).expect("legal move plays");
            total += perft(&mut next, depth - 1);
        }
        total
    }

    #[test]
    fn legal_move_generation_matches_perft() {
        let mut game = Game::new();
        assert_eq!(game.legal_moves().len(), 20);
        assert_eq!(perft(&mut game, 2), 400);
        assert_eq!(perft(&mut game, 3), 8902);
    }

    #[test]
    fn castling_is_generated_and_played() {
        let mut game = Game::from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap();
        assert!(
            game.moves_from(Square::E1)
                .iter()
                .any(|m| matches!(m, Move::Castle { .. }))
        );
        game.play_uci("e1g1").unwrap();
        assert_eq!(game.entries()[0].san, "O-O");
        assert_eq!(
            piece_at(game.board(), Square::G1),
            Some((Color::White, Role::King))
        );
        assert_eq!(
            piece_at(game.board(), Square::F1),
            Some((Color::White, Role::Rook))
        );
    }

    #[test]
    fn en_passant_captures_the_pawn_behind() {
        let mut game = Game::new();
        for mv in ["e2e4", "a7a6", "e4e5", "d7d5"] {
            game.play_uci(mv).unwrap();
        }
        game.play_uci("e5d6").unwrap();
        assert_eq!(piece_at(game.board(), Square::D5), None);
        assert_eq!(
            piece_at(game.board(), Square::D6),
            Some((Color::White, Role::Pawn))
        );
    }

    #[test]
    fn promotion_requires_a_role_and_lands_it() {
        let mut game = Game::from_fen("8/P7/8/8/8/8/8/K6k w - - 0 1").unwrap();
        assert!(game.requires_promotion(Square::A7, Square::A8));
        // Four promotions share this from/to pair, so the caller must choose.
        assert_eq!(
            promotion_role(game.find_move(Square::A7, Square::A8, None).unwrap()),
            Some(Role::Queen)
        );
        let mv = game
            .find_move(Square::A7, Square::A8, Some(Role::Knight))
            .expect("knight promotion exists");
        game.play(mv).unwrap();
        assert_eq!(
            piece_at(game.board(), Square::A8),
            Some((Color::White, Role::Knight))
        );
        assert_eq!(game.entries()[0].san, "a8=N");
    }

    #[test]
    fn checkmate_is_reported_with_the_winner() {
        let game = Game::from_fen("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1").unwrap();
        assert_eq!(
            game.end(),
            Some(GameEnd::Checkmate {
                winner: Color::White
            })
        );
        assert_eq!(game.result_token(), "1-0");
    }

    #[test]
    fn stalemate_and_insufficient_material_are_draws() {
        // Black king h8, white queen f7, white king g6: no legal move, no check.
        let stalemate = Game::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
        assert!(!stalemate.is_check());
        assert_eq!(stalemate.end(), Some(GameEnd::Stalemate));

        let bare = Game::from_fen("8/8/8/4k3/8/8/8/4K3 w - - 0 1").unwrap();
        assert_eq!(bare.end(), Some(GameEnd::InsufficientMaterial));
    }

    #[test]
    fn threefold_repetition_is_detected() {
        let mut game = Game::new();
        for mv in ["g1f3", "g8f6", "f3g1", "f6g8"] {
            game.play_uci(mv).unwrap();
        }
        assert_eq!(game.repetition_count(), 2);
        for mv in ["g1f3", "g8f6", "f3g1", "f6g8"] {
            game.play_uci(mv).unwrap();
        }
        assert_eq!(game.repetition_count(), 3);
        assert_eq!(game.end(), Some(GameEnd::ThreefoldRepetition));
    }

    #[test]
    fn zobrist_hash_is_stable_and_transposition_aware() {
        let mut a = Game::new();
        let mut b = Game::new();
        // Same four knights, opposite order: a true transposition.
        for mv in ["g1f3", "g8f6", "b1c3", "b8c6"] {
            a.play_uci(mv).unwrap();
        }
        for mv in ["b1c3", "b8c6", "g1f3", "g8f6"] {
            b.play_uci(mv).unwrap();
        }
        assert_eq!(a.fen(), b.fen());
        assert_eq!(a.hash(), b.hash());
        let start = Game::new();
        assert_ne!(a.hash(), start.hash());
    }

    #[test]
    fn fifty_move_rule_uses_the_halfmove_clock() {
        let game = Game::from_fen("8/8/8/4k3/8/8/8/4K1R1 w - - 100 80").unwrap();
        assert!(game.is_fifty_move());
        assert_eq!(game.end(), Some(GameEnd::FiftyMoveRule));
    }

    #[test]
    fn undo_restores_the_previous_position() {
        let mut game = Game::new();
        let fen = game.fen();
        game.play_uci("e2e4").unwrap();
        game.play_uci("e7e5").unwrap();
        assert_eq!(game.take_back(2), 2);
        assert_eq!(game.fen(), fen);
        assert_eq!(game.ply(), 0);
    }

    #[test]
    fn pgn_round_trips_through_the_writer_and_reader() {
        let mut game = Game::new();
        for mv in ["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"] {
            game.play_uci(mv).unwrap();
        }
        let pgn = game.to_pgn(&PgnTags::with_players("Player", "Stockfish 19"));
        let parsed = parse_pgn(&pgn).expect("parses its own output");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].sans, vec!["e4", "e5", "Nf3", "Nc6", "Bb5"]);
        let (rebuilt, skipped) = game_from_parsed(&parsed[0]).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(rebuilt.uci_history(), game.uci_history());
        assert_eq!(rebuilt.fen(), game.fen());
    }

    #[test]
    fn pgn_import_from_another_source() {
        let pgn = r#"[Event "Test"]
[Site "Test"]
[White "Alekhine"]
[Black "Consultants"]
[Result "1-0"]

1. e4 e5 2. Nf3 d6 3. d4 Bg4 4. dxe5 Bxf3 5. Qxf3 dxe5 6. Bc4 Nf6 7. Qb3 Qe7 8. Nc3 c6
9. Bg5 b5 10. Nxb5 cxb5 11. Bxb5+ Nbd7 12. O-O-O Rd8 13. Rxd7 Rxd7 14. Rd1 Qe6
15. Bxd7+ Nxd7 16. Qb8+ Nxb8 17. Rd8# 1-0
"#;
        let parsed = parse_pgn(pgn).unwrap();
        let (game, skipped) = game_from_parsed(&parsed[0]).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(game.ply(), 33);
        assert_eq!(
            game.end(),
            Some(GameEnd::Checkmate {
                winner: Color::White
            })
        );
        assert_eq!(game.result_token(), "1-0");
    }

    #[test]
    fn stored_headers_keep_the_names_a_game_was_archived_under() {
        let pgn = r#"[Event "Chess Trainer · Club band"]
[Site "Chess Trainer"]
[Date "2026.12.14"]
[Round "-"]
[White "Player"]
[Black "Pawn Sprout"]
[Result "1-0"]
[TimeControl "300+2"]
[Termination "normal"]

1. e4 e5 1-0
"#;
        let parsed = parse_pgn(pgn).unwrap();
        let tags = PgnTags::from_map(&parsed[0].tags);
        assert_eq!(tags.white, "Player");
        assert_eq!(tags.black, "Pawn Sprout");
        assert_eq!(tags.date, "2026.12.14");
        assert_eq!(tags.time_control, "300+2");
        assert_eq!(tags.result.as_deref(), Some("1-0"));
        assert_eq!(tags.event, "Chess Trainer · Club band");

        // A PGN missing headers still yields a complete set rather than blanks
        // that would be written as empty tags.
        let bare: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
        let fallback = PgnTags::from_map(&bare);
        assert_eq!(fallback.white, PgnTags::default().white);
        assert_eq!(fallback.result, None);
    }

    #[test]
    fn square_grid_maps_correctly_for_both_orientations() {
        let normal = squares(false);
        assert_eq!(normal[7][0], Square::A1);
        assert_eq!(normal[0][7], Square::H8);
        let flipped = squares(true);
        assert_eq!(flipped[0][7], Square::A1);
        assert_eq!(flipped[7][0], Square::H8);
    }

    #[test]
    fn a_candidate_position_can_be_inspected_without_playing_it() {
        let game = Game::new();
        let after = game.fen_after_uci("e2e4").expect("e4 is legal");
        assert_eq!(
            after,
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
        );
        // The game itself is untouched.
        assert_eq!(game.ply(), 0);
        assert!(game.fen_after_uci("e2e5").is_none());
        assert!(game.fen_after_uci("e7e5").is_none(), "not White's turn");
    }

    #[test]
    fn mate_in_one_is_detected_from_a_position() {
        // Back-rank mate: the queen reaches b8 and the pawns trap the king.
        assert!(has_mate_in_one("6k1/5ppp/8/8/8/8/8/1Q4K1 w - - 0 1"));
        // Rook on the eighth rank with the king boxed by its own pawns.
        assert!(has_mate_in_one("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1"));
        assert!(!has_mate_in_one(
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        ));
        // Stalemate: no legal move, and nothing mates.
        assert!(!has_mate_in_one("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1"));
        assert!(!has_mate_in_one("not a fen"));
    }

    #[test]
    fn pgn_dates_are_formatted_from_unix_time() {
        // 2024-02-29 00:00:00 UTC
        assert_eq!(pgn_date_from_unix(1_709_164_800), "2024.02.29");
        assert_eq!(pgn_date_from_unix(0), "1970.01.01");
    }

    #[test]
    fn typed_moves_accept_uci_and_san() {
        let game = Game::new();
        let uci = game.parse_move_input("e2e4").unwrap();
        assert_eq!(move_to_uci(uci), "e2e4");
        let san = game.parse_move_input("Nf3").unwrap();
        assert_eq!(move_to_uci(san), "g1f3");
        assert!(game.parse_move_input("not-a-move").is_none());
    }
}
