//! Gameplay session state: clocks, session results, handicap starts.
//!
//! Everything here is about *playing* a game rather than about the rules of
//! chess. `chess_core` decides what is legal; this module decides how long a
//! player has to think, what happens when the flag falls, and how an agreed
//! result is recorded. Resignation, agreed draws and time forfeits are session
//! events by design; the rules of chess have no concept of them.

use std::time::Instant;

use shakmaty::Color;

/// A base time plus a per-move increment. `base_ms == 0` means untimed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TimeControl {
    pub base_ms: u64,
    pub increment_ms: u64,
}

/// Untimed play: no clock runs and no flag can fall.
pub const UNTIMED: TimeControl = TimeControl {
    base_ms: 0,
    increment_ms: 0,
};

impl TimeControl {
    /// The presets offered in the game setup, cheapest first.
    pub const PRESETS: [(&'static str, TimeControl); 6] = [
        ("Untimed", UNTIMED),
        (
            "1 + 0",
            TimeControl {
                base_ms: 60_000,
                increment_ms: 0,
            },
        ),
        (
            "3 + 2",
            TimeControl {
                base_ms: 180_000,
                increment_ms: 2_000,
            },
        ),
        (
            "5 + 0",
            TimeControl {
                base_ms: 300_000,
                increment_ms: 0,
            },
        ),
        (
            "10 + 0",
            TimeControl {
                base_ms: 600_000,
                increment_ms: 0,
            },
        ),
        (
            "15 + 10",
            TimeControl {
                base_ms: 900_000,
                increment_ms: 10_000,
            },
        ),
    ];

    pub fn is_untimed(&self) -> bool {
        self.base_ms == 0
    }

    /// "10 + 0", or "Untimed".
    pub fn label(&self) -> String {
        if self.is_untimed() {
            "Untimed".to_string()
        } else {
            format!("{} + {}", self.base_ms / 60_000, self.increment_ms / 1_000)
        }
    }

    /// The PGN `TimeControl` value, in seconds: `600+10`, or `-` untimed.
    pub fn pgn(&self) -> String {
        if self.is_untimed() {
            "-".to_string()
        } else {
            format!("{}+{}", self.base_ms / 1_000, self.increment_ms / 1_000)
        }
    }

    /// Which preset this control is, for reopening the setup sheet.
    pub fn preset_index(&self) -> usize {
        Self::PRESETS
            .iter()
            .position(|(_, c)| c == self)
            .unwrap_or(0)
    }

    /// A stable settings value, e.g. `600000+0`.
    pub fn key(&self) -> String {
        format!("{}+{}", self.base_ms, self.increment_ms)
    }

    pub fn from_key(key: &str) -> Option<Self> {
        let (base, inc) = key.split_once('+')?;
        let base_ms = base.parse::<u64>().ok()?;
        let increment_ms = inc.parse::<u64>().ok()?;
        // Guard against a corrupt row: a clock with no increment may be any
        // length, but sub-second base times cannot be played.
        if base_ms != 0 && base_ms < 10_000 {
            return None;
        }
        Some(Self {
            base_ms,
            increment_ms: increment_ms.min(180_000),
        })
    }
}

/// One side's remaining time, measured against the wall clock.
#[derive(Clone, Debug)]
pub struct Clock {
    pub control: TimeControl,
    white_ms: i64,
    black_ms: i64,
    /// The side whose clock is running, and the moment it started.
    ticking: Option<(Color, Instant)>,
}

#[cfg(feature = "capture-tool")]
fn clock_now() -> Instant {
    crate::capture::fixed_instant().unwrap_or_else(Instant::now)
}

#[cfg(not(feature = "capture-tool"))]
fn clock_now() -> Instant {
    Instant::now()
}

#[cfg(feature = "capture-tool")]
fn clock_elapsed(since: Instant) -> std::time::Duration {
    if let Some(now) = crate::capture::fixed_instant() {
        return now.saturating_duration_since(since);
    }
    since.elapsed()
}

#[cfg(not(feature = "capture-tool"))]
fn clock_elapsed(since: Instant) -> std::time::Duration {
    since.elapsed()
}

impl Clock {
    pub fn new(control: TimeControl) -> Self {
        Self {
            control,
            white_ms: control.base_ms as i64,
            black_ms: control.base_ms as i64,
            ticking: None,
        }
    }

    pub fn is_untimed(&self) -> bool {
        self.control.is_untimed()
    }

    /// Time left for `colour` right now, including the elapsed part of a
    /// running clock. Negative means the flag has fallen.
    pub fn remaining(&self, colour: Color) -> i64 {
        self.remaining_at(colour, clock_now())
    }

    /// Deterministic form of [`Clock::remaining`], for tests.
    pub fn remaining_at(&self, colour: Color, now: Instant) -> i64 {
        let base = match colour {
            Color::White => self.white_ms,
            Color::Black => self.black_ms,
        };
        match self.ticking {
            Some((side, since)) if side == colour => {
                base - now.saturating_duration_since(since).as_millis() as i64
            }
            _ => base,
        }
    }

    /// Settled values, for a takeback snapshot.
    pub fn snapshot(&self) -> (i64, i64) {
        (self.settled(Color::White), self.settled(Color::Black))
    }

    fn settled(&self, colour: Color) -> i64 {
        match self.ticking {
            Some((side, since)) if side == colour => {
                let base = match colour {
                    Color::White => self.white_ms,
                    Color::Black => self.black_ms,
                };
                base - clock_elapsed(since).as_millis() as i64
            }
            _ => match colour {
                Color::White => self.white_ms,
                Color::Black => self.black_ms,
            },
        }
    }

    /// Store the elapsed part of the running clock and stop it.
    fn settle(&mut self) {
        if let Some((side, since)) = self.ticking.take() {
            let elapsed = clock_elapsed(since).as_millis() as i64;
            match side {
                Color::White => self.white_ms -= elapsed,
                Color::Black => self.black_ms -= elapsed,
            }
        }
    }

    /// The side to move starts thinking.
    pub fn start(&mut self, colour: Color) {
        if self.is_untimed() {
            return;
        }
        self.settle();
        self.ticking = Some((colour, clock_now()));
    }

    /// The move is complete: stop the mover's clock and add its increment.
    pub fn complete_move(&mut self, mover: Color) {
        if self.is_untimed() {
            return;
        }
        self.settle();
        let increment = self.control.increment_ms as i64;
        match mover {
            Color::White => self.white_ms += increment,
            Color::Black => self.black_ms += increment,
        }
    }

    /// Put the clock back to a snapshot, stopping it.
    pub fn restore(&mut self, snapshot: (i64, i64)) {
        self.ticking = None;
        self.white_ms = snapshot.0;
        self.black_ms = snapshot.1;
    }

    /// Stop the clock without changing either side's time.
    pub fn stop(&mut self) {
        self.settle();
    }

    /// The side to move has run out of time, if any.
    pub fn flagged(&self, to_move: Color) -> Option<Color> {
        if self.is_untimed() {
            return None;
        }
        if self.remaining(to_move) <= 0 {
            Some(to_move)
        } else {
            None
        }
    }

    /// `12:04`, or `1:02:09` for long games. Sub-ten-second times get a
    /// decimal so a reader can see the flag approaching.
    pub fn display(&self, colour: Color) -> String {
        if self.is_untimed() {
            return "-".to_string();
        }
        let ms = self.remaining(colour).max(0);
        let total = ms / 1000;
        let hours = total / 3600;
        let minutes = (total % 3600) / 60;
        let seconds = total % 60;
        if total < 10 {
            format!("0:0{seconds}.{}", (ms % 1000) / 100)
        } else if hours > 0 {
            format!("{hours}:{minutes:02}:{seconds:02}")
        } else {
            format!("{minutes}:{seconds:02}")
        }
    }
}

/// A result that the rules of chess cannot express.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEnd {
    /// The named side resigned.
    Resigned(Color),
    /// The named side ran out of time.
    Timeout(Color),
    /// Both sides agreed to a draw.
    DrawAgreed,
}

impl SessionEnd {
    /// PGN result token for this session result.
    pub fn result(self) -> &'static str {
        match self {
            SessionEnd::Resigned(Color::White) | SessionEnd::Timeout(Color::White) => "0-1",
            SessionEnd::Resigned(Color::Black) | SessionEnd::Timeout(Color::Black) => "1-0",
            SessionEnd::DrawAgreed => "1/2-1/2",
        }
    }

    pub fn label(self) -> String {
        match self {
            SessionEnd::Resigned(colour) => format!("{} resigned", colour_name(colour)),
            SessionEnd::Timeout(colour) => {
                format!("{} lost on time", colour_name(colour))
            }
            SessionEnd::DrawAgreed => "Draw agreed".to_string(),
        }
    }
}

pub fn colour_name(colour: Color) -> &'static str {
    match colour {
        Color::White => "White",
        Color::Black => "Black",
    }
}

/// Which colour the player takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ColourChoice {
    White,
    Black,
    Random,
}

impl ColourChoice {
    pub const ALL: [ColourChoice; 3] = [
        ColourChoice::White,
        ColourChoice::Black,
        ColourChoice::Random,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ColourChoice::White => "White",
            ColourChoice::Black => "Black",
            ColourChoice::Random => "Random",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ColourChoice::White => "white",
            ColourChoice::Black => "black",
            ColourChoice::Random => "random",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }

    /// The colour the player gets for this game.
    pub fn resolve(self, roll: f32) -> Color {
        match self {
            ColourChoice::White => Color::White,
            ColourChoice::Black => Color::Black,
            ColourChoice::Random => {
                if roll < 0.5 {
                    Color::White
                } else {
                    Color::Black
                }
            }
        }
    }
}

/// Optional handicaps, expressed as pieces removed from one side's back rank.
///
/// A handicap is a real starting position: the FEN is built here, validated by
/// `shakmaty` when the game starts, and both the board and the engine play
/// from it. Removing a rook also drops that side's castling right, because the
/// resulting position would otherwise be impossible.
/// A side stored as `white` / `black` / `none`, so a saved handicap reads the
/// same in the database and in a config file.
mod colour_serde {
    use serde::{Deserialize, Deserializer, Serializer};
    use shakmaty::Color;

    pub fn serialize<S: Serializer>(side: &Option<Color>, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(match side {
            Some(Color::White) => "white",
            Some(Color::Black) => "black",
            None => "none",
        })
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Color>, D::Error> {
        let text = String::deserialize(d)?;
        Ok(match text.as_str() {
            "white" => Some(Color::White),
            "black" => Some(Color::Black),
            _ => None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub struct Handicap {
    /// Whose pieces are removed. `None` means no handicap.
    #[serde(with = "colour_serde")]
    pub side: Option<Color>,
    pub queen: bool,
    pub rooks: u8,
    pub bishops: u8,
    pub knights: u8,
}

impl Handicap {
    /// The one-click preset the bundle calls out by name.
    pub fn no_queen(side: Color) -> Self {
        Self {
            side: Some(side),
            queen: true,
            ..Self::default()
        }
    }

    pub fn is_none(&self) -> bool {
        self.side.is_none()
            || (!self.queen && self.rooks == 0 && self.bishops == 0 && self.knights == 0)
    }

    /// Clamp every count to what a back rank actually holds.
    pub fn normalise(&self) -> Self {
        let mut out = *self;
        if out.side.is_none() {
            return Self::default();
        }
        out.rooks = out.rooks.min(2);
        out.bishops = out.bishops.min(2);
        out.knights = out.knights.min(2);
        if out.is_none() {
            return Self::default();
        }
        out
    }

    /// The start position, with the removed pieces gone and castling rights
    /// trimmed to the rooks that are still there.
    pub fn fen(&self) -> String {
        let handicap = self.normalise();
        let mut grid = standard_grid();
        if let Some(side) = handicap.side {
            let back = match side {
                Color::White => 7usize,
                Color::Black => 0usize,
            };
            // File order: a b c d e f g h. Rooks go a-side first, then h-side,
            // so `rooks = 1` keeps the king's rook and drops the queen's.
            let mut remove: Vec<usize> = Vec::new();
            if handicap.queen {
                remove.push(3);
            }
            for (index, file) in [0usize, 7].into_iter().enumerate() {
                if (index as u8) < handicap.rooks {
                    remove.push(file);
                }
            }
            for (index, file) in [2usize, 5].into_iter().enumerate() {
                if (index as u8) < handicap.bishops {
                    remove.push(file);
                }
            }
            for (index, file) in [1usize, 6].into_iter().enumerate() {
                if (index as u8) < handicap.knights {
                    remove.push(file);
                }
            }
            for file in remove {
                grid[back][file] = None;
            }
        }

        // White always moves first, whatever the handicap.
        format!("{} w {} - 0 1", placement(&grid), castling_rights(&grid))
    }

    /// A short description for the setup sheet and the game header.
    pub fn summary(&self) -> String {
        let handicap = self.normalise();
        if handicap.is_none() {
            return "No handicap".to_string();
        }
        let side = handicap.side.map(colour_name).unwrap_or("White");
        let mut parts = Vec::new();
        if handicap.queen {
            parts.push("queen".to_string());
        }
        if handicap.rooks > 0 {
            parts.push(match handicap.rooks {
                1 => "one rook".into(),
                _ => "both rooks".into(),
            });
        }
        if handicap.bishops > 0 {
            parts.push(match handicap.bishops {
                1 => "one bishop".into(),
                _ => "both bishops".into(),
            });
        }
        if handicap.knights > 0 {
            parts.push(match handicap.knights {
                1 => "one knight".into(),
                _ => "both knights".into(),
            });
        }
        format!("{side} without {}", parts.join(", "))
    }
}

/// The eight-by-eight start position, rank 8 first. `Some` is a piece: the
/// letter is the FEN symbol, uppercase for White.
fn standard_grid() -> [[Option<char>; 8]; 8] {
    let back: [char; 8] = ['r', 'n', 'b', 'q', 'k', 'b', 'n', 'r'];
    let mut grid = [[None; 8]; 8];
    for file in 0..8 {
        grid[0][file] = Some(back[file]);
        grid[1][file] = Some('p');
        grid[6][file] = Some('P');
        grid[7][file] = Some(back[file].to_ascii_uppercase());
    }
    grid
}

fn placement(grid: &[[Option<char>; 8]; 8]) -> String {
    let mut out = String::new();
    for (rank, row) in grid.iter().enumerate() {
        let mut empty = 0;
        for cell in row {
            match cell {
                Some(piece) => {
                    if empty > 0 {
                        out.push_str(&empty.to_string());
                        empty = 0;
                    }
                    out.push(*piece);
                }
                None => empty += 1,
            }
        }
        if empty > 0 {
            out.push_str(&empty.to_string());
        }
        if rank < 7 {
            out.push('/');
        }
    }
    out
}

fn castling_rights(grid: &[[Option<char>; 8]; 8]) -> String {
    let mut rights = String::new();
    if grid[7][4] == Some('K') && grid[7][7] == Some('R') {
        rights.push('K');
    }
    if grid[7][4] == Some('K') && grid[7][0] == Some('R') {
        rights.push('Q');
    }
    if grid[0][4] == Some('k') && grid[0][7] == Some('r') {
        rights.push('k');
    }
    if grid[0][4] == Some('k') && grid[0][0] == Some('r') {
        rights.push('q');
    }
    if rights.is_empty() {
        rights.push('-');
    }
    rights
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_clock_counts_down_only_for_the_side_to_move() {
        let mut clock = Clock::new(TimeControl {
            base_ms: 60_000,
            increment_ms: 0,
        });
        assert_eq!(clock.remaining(Color::White), 60_000);
        clock.start(Color::White);
        let now = Instant::now();
        // Nothing has elapsed between the two calls.
        assert!(clock.remaining_at(Color::White, now) <= 60_000);
        assert_eq!(clock.remaining_at(Color::Black, now), 60_000);
        clock.complete_move(Color::White);
        assert_eq!(clock.remaining(Color::White), 60_000);
    }

    #[test]
    fn an_increment_is_added_after_the_move() {
        let mut clock = Clock::new(TimeControl {
            base_ms: 180_000,
            increment_ms: 2_000,
        });
        clock.start(Color::White);
        clock.complete_move(Color::White);
        assert_eq!(clock.remaining(Color::White), 182_000);
        clock.start(Color::Black);
        assert_eq!(clock.remaining(Color::Black), 180_000);
    }

    #[test]
    fn untimed_play_never_flags() {
        let mut clock = Clock::new(UNTIMED);
        clock.start(Color::White);
        clock.complete_move(Color::White);
        assert!(clock.flagged(Color::White).is_none());
        assert_eq!(clock.display(Color::White), "-");
        assert_eq!(clock.remaining(Color::White), 0);
    }

    #[test]
    fn a_snapshot_restores_both_sides_exactly() {
        let mut clock = Clock::new(TimeControl {
            base_ms: 300_000,
            increment_ms: 0,
        });
        let before = clock.snapshot();
        clock.start(Color::White);
        std::thread::sleep(Duration::from_millis(12));
        assert!(clock.snapshot().0 < before.0);
        clock.restore(before);
        assert_eq!(clock.remaining(Color::White), 300_000);
        assert_eq!(clock.remaining(Color::Black), 300_000);
    }

    #[test]
    fn a_flagged_clock_reports_the_side_that_ran_out() {
        let mut clock = Clock::new(TimeControl {
            base_ms: 10_000,
            increment_ms: 0,
        });
        clock.white_ms = 0;
        clock.ticking = None;
        assert_eq!(clock.flagged(Color::White), Some(Color::White));
        assert!(clock.flagged(Color::Black).is_none());
    }

    #[test]
    fn display_formats_minutes_and_seconds() {
        let mut clock = Clock::new(TimeControl {
            base_ms: 600_000,
            increment_ms: 0,
        });
        assert_eq!(clock.display(Color::White), "10:00");
        clock.white_ms = 65_000;
        assert_eq!(clock.display(Color::White), "1:05");
        clock.white_ms = 9_400;
        assert_eq!(clock.display(Color::White), "0:09.4");
        clock.white_ms = 3_723_000;
        assert_eq!(clock.display(Color::White), "1:02:03");
    }

    #[test]
    fn session_results_map_to_pgn_tokens() {
        assert_eq!(SessionEnd::Resigned(Color::White).result(), "0-1");
        assert_eq!(SessionEnd::Resigned(Color::Black).result(), "1-0");
        assert_eq!(SessionEnd::Timeout(Color::White).result(), "0-1");
        assert_eq!(SessionEnd::DrawAgreed.result(), "1/2-1/2");
        assert!(
            SessionEnd::Timeout(Color::Black)
                .label()
                .contains("lost on time")
        );
    }

    #[test]
    fn time_control_keys_round_trip() {
        for (_, control) in TimeControl::PRESETS {
            assert_eq!(TimeControl::from_key(&control.key()), Some(control));
        }
        assert_eq!(TimeControl::from_key("nonsense"), None);
        // A three-second base time is not a playable control.
        assert_eq!(TimeControl::from_key("3000+0"), None);
        assert_eq!(TimeControl::from_key("600000+0").unwrap().label(), "10 + 0");
    }

    #[test]
    fn a_no_queen_handicap_produces_a_legal_position() {
        let handicap = Handicap::no_queen(Color::Black);
        let fen = handicap.fen();
        assert!(fen.contains("rnb1kbnr"), "black queen removed: {fen}");
        assert!(fen.ends_with("w KQkq - 0 1"));
        let game = crate::chess_core::Game::from_fen(&fen).expect("legal start");
        assert_eq!(game.turn(), Color::White);
        assert!(handicap.summary().contains("Black without queen"));
    }

    #[test]
    fn removing_rooks_drops_the_matching_castling_rights() {
        let handicap = Handicap {
            side: Some(Color::White),
            rooks: 2,
            ..Handicap::default()
        };
        let fen = handicap.fen();
        let castling = fen.split(' ').nth(2).unwrap_or("");
        assert_eq!(castling, "kq", "white loses both rights, black keeps both");
        crate::chess_core::Game::from_fen(&fen).expect("legal start");
    }

    #[test]
    fn an_empty_handicap_is_the_standard_position() {
        let handicap = Handicap::default();
        assert!(handicap.is_none());
        let game = crate::chess_core::Game::from_fen(&handicap.fen()).unwrap();
        assert_eq!(game.start().fen, crate::chess_core::Game::new().start().fen);
        assert_eq!(handicap.summary(), "No handicap");
    }

    #[test]
    fn handicap_counts_are_clamped_to_a_back_rank() {
        let handicap = Handicap {
            side: Some(Color::Black),
            queen: true,
            rooks: 9,
            bishops: 5,
            knights: 3,
        };
        let normalised = handicap.normalise();
        assert_eq!(
            (normalised.rooks, normalised.bishops, normalised.knights),
            (2, 2, 2)
        );
        // King and eight pawns remain on the black side.
        let game = crate::chess_core::Game::from_fen(&handicap.fen()).unwrap();
        assert_eq!(game.board().occupied().count(), 32 - 7);
    }

    #[test]
    fn colour_choice_is_deterministic_for_a_given_roll() {
        assert_eq!(ColourChoice::White.resolve(0.9), Color::White);
        assert_eq!(ColourChoice::Black.resolve(0.1), Color::Black);
        assert_eq!(ColourChoice::Random.resolve(0.1), Color::White);
        assert_eq!(ColourChoice::Random.resolve(0.9), Color::Black);
        assert_eq!(ColourChoice::from_key("random"), Some(ColourChoice::Random));
    }
}
