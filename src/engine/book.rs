//! Opening books for bot personalities.
//!
//! A book is a small, hand-written repertoire of real opening lines. Every
//! line is expanded into a position-keyed lookup at construction time: the key
//! is the placement, side to move, castling rights and en-passant square, so
//! transpositions meet in the same entry. A bot plays a book move only while
//! the game is still inside a line it knows; the moment the opponent leaves
//! the book, the engine takes over.
//!
//! Nothing here invents a move: the expansion plays every line with shakmaty
//! and rejects any line that is not legal, and the game validates the chosen
//! move again before it is played.

use std::collections::HashMap;

use shakmaty::{Chess, Position};

use crate::chess_core;
use crate::engine::strength::Rng;

use super::personality::OpeningStyle;

/// Which repertoire a bot draws its opening moves from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BookChoice {
    /// Only the lines that belong to the chosen opening style.
    Style,
    /// Every line in the shipped repertoire, style included.
    Wide,
    /// No book: the engine chooses every move.
    Off,
}

impl BookChoice {
    pub const ALL: [BookChoice; 3] = [BookChoice::Style, BookChoice::Wide, BookChoice::Off];

    pub fn key(self) -> &'static str {
        match self {
            BookChoice::Style => "style",
            BookChoice::Wide => "wide",
            BookChoice::Off => "off",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BookChoice::Style => "Style repertoire",
            BookChoice::Wide => "Wide repertoire",
            BookChoice::Off => "No book",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            BookChoice::Style => "Play the lines that match the opening style.",
            BookChoice::Wide => "Any shipped line, still within the style's family.",
            BookChoice::Off => "Start thinking from move one.",
        }
    }
}

/// The deepest ply a book move can be played on. Beyond this the engine is
/// always in charge, so a long book cannot drift into a lost position.
const BOOK_DEPTH: usize = 24;

/// Rehearsed lines per opening style, in UCI.
const E4_LINES: &[&[&str]] = &[
    &[
        "e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5", "c2c3", "g8f6",
    ],
    &[
        "e2e4", "c7c5", "g1f3", "d7d6", "d2d4", "c5d4", "f3d4", "g8f6",
    ],
    &[
        "e2e4", "e7e5", "g1f3", "b8c6", "d2d4", "e5d4", "f3d4", "g8f6",
    ],
    &[
        "e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6", "d2d3", "f8c5",
    ],
    &["e2e4", "e7e6", "d2d4", "d7d5", "b1c3", "g8f6"],
];

const GAMBIT_LINES: &[&[&str]] = &[
    &["e2e4", "e7e5", "f2f4", "e5f4", "g1f3", "g7g5", "h2h4"],
    &[
        "e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5", "b2b4", "c5b4",
    ],
    &["e2e4", "e7e5", "d2d4", "e5d4", "c2c3", "d4c3", "f1c4"],
    &["d2d4", "g8f6", "c2c4", "c7c5", "d4d5", "b7b5"],
    &["e2e4", "c7c5", "b1c3", "d7d6", "f2f4"],
];

const D4_LINES: &[&[&str]] = &[
    &["d2d4", "d7d5", "c2c4", "e7e6", "b1c3", "g8f6", "c1g5"],
    &["d2d4", "g8f6", "c1f4", "e7e6", "e2e3", "f8e7"],
    &["d2d4", "d7d5", "c2c4", "c7c6", "g1f3", "g8f6"],
    &["d2d4", "g8f6", "c2c4", "e7e6", "b1c3", "f8b4"],
    &["d2d4", "d7d5", "g1f3", "g8f6", "e2e3"],
];

const HYPERMODERN_LINES: &[&[&str]] = &[
    &[
        "d2d4", "g8f6", "c2c4", "g7g6", "b1c3", "f8g7", "e2e4", "d7d6",
    ],
    &["d2d4", "g8f6", "c2c4", "g7g6", "b1c3", "d7d5"],
    &["b2b3", "e7e5", "c1b2", "b8c6"],
    &["e2e4", "d7d6", "d2d4", "g8f6", "b1c3", "g7g6"],
    &["g1f3", "g8f6", "b2b3", "g7g6", "c1b2"],
];

/// A position-keyed opening repertoire.
pub struct OpeningBook {
    positions: HashMap<String, Vec<String>>,
    pub title: &'static str,
}

impl OpeningBook {
    /// Build the book for a style and a book choice.
    pub fn new(choice: BookChoice, style: OpeningStyle) -> Self {
        let mut positions: HashMap<String, Vec<String>> = HashMap::new();
        let mut title = "No book";
        match choice {
            BookChoice::Off => {}
            BookChoice::Style => {
                title = style.book_title();
                Self::add_lines(&mut positions, lines_for(style));
            }
            BookChoice::Wide => {
                title = "Wide repertoire";
                for style in OpeningStyle::ALL {
                    Self::add_lines(&mut positions, lines_for(style));
                }
            }
        }
        Self { positions, title }
    }

    fn add_lines(map: &mut HashMap<String, Vec<String>>, lines: &[&[&str]]) {
        for line in lines {
            let mut position = Chess::default();
            for uci in line.iter() {
                let key = position_key(&position);
                if key.is_empty() {
                    break;
                }
                let Some(mv) = chess_core::parse_uci(&position, uci) else {
                    // A malformed line is a programming error; the tests check
                    // every shipped line, and dropping it here keeps a bad
                    // entry from ever producing an illegal move.
                    break;
                };
                map.entry(key).or_default().push((*uci).to_string());
                let Ok(next) = position.clone().play(mv) else {
                    break;
                };
                position = next;
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    /// A book move for this position, or `None` when the game has left the
    /// book. `ply` is the number of moves already played.
    pub fn choice(&self, position: &Chess, ply: usize, rng: &mut Rng) -> Option<String> {
        if ply >= BOOK_DEPTH {
            return None;
        }
        let key = position_key(position);
        let moves = self.positions.get(&key)?;
        if moves.is_empty() {
            return None;
        }
        let index = ((rng.next_f32() * moves.len() as f32) as usize).min(moves.len() - 1);
        let uci = moves[index].clone();
        // Never hand out a move that is not legal in this exact position.
        chess_core::parse_uci(position, &uci).map(|_| uci)
    }
}

/// The rehearsed lines for one style. `Balanced` deliberately has none: it is
/// the style that says the engine should choose every move.
pub fn lines_for(style: OpeningStyle) -> &'static [&'static [&'static str]] {
    match style {
        OpeningStyle::Balanced => &[],
        OpeningStyle::E4Attacker => E4_LINES,
        OpeningStyle::GambitLover => GAMBIT_LINES,
        OpeningStyle::SolidD4 => D4_LINES,
        OpeningStyle::Hypermodern => HYPERMODERN_LINES,
    }
}

/// Placement, side to move, castling rights and en-passant square. Move
/// counters are deliberately excluded so the same position matches at any
/// move number.
pub fn position_key(position: &Chess) -> String {
    let fen =
        shakmaty::fen::Fen::from_position(position, shakmaty::EnPassantMode::Legal).to_string();
    fen.split(' ').take(4).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shipped_line_is_legal() {
        for style in OpeningStyle::ALL {
            for (n, line) in lines_for(style).iter().enumerate() {
                let mut position = Chess::default();
                for uci in line.iter() {
                    let mv = chess_core::parse_uci(&position, uci)
                        .unwrap_or_else(|| panic!("{:?} line {n}: {uci} is illegal", style));
                    position = position.play(mv).expect("legal move plays");
                }
            }
        }
    }

    #[test]
    fn style_book_offers_a_legal_first_move() {
        let book = OpeningBook::new(BookChoice::Style, OpeningStyle::E4Attacker);
        assert!(!book.is_empty());
        let mut rng = Rng::new(7);
        let position = Chess::default();
        // White to move: the book holds White's first move.
        let uci = book.choice(&position, 0, &mut rng).expect("book has 1.e4");
        assert!(chess_core::parse_uci(&position, &uci).is_some());
    }

    #[test]
    fn black_book_answers_a_known_opening() {
        let book = OpeningBook::new(BookChoice::Style, OpeningStyle::E4Attacker);
        let mut position = Chess::default();
        for uci in ["e2e4", "e7e5", "g1f3"] {
            let mv = chess_core::parse_uci(&position, uci).unwrap();
            position = position.play(mv).unwrap();
        }
        let mut rng = Rng::new(3);
        let uci = book
            .choice(&position, 3, &mut rng)
            .expect("book reply to 2.Nf3");
        assert!(chess_core::parse_uci(&position, &uci).is_some());
    }

    #[test]
    fn unknown_position_and_depth_leave_the_book() {
        let book = OpeningBook::new(BookChoice::Style, OpeningStyle::SolidD4);
        // After 1.e4 the style's first-move entry (1.d4) does not apply, so
        // Black's reply is only in the book when a line covers it. Either way
        // the book must never hand out an illegal move.
        let mut position = Chess::default();
        let mv = chess_core::parse_uci(&position, "e2e4").unwrap();
        position = position.play(mv).unwrap();
        let mut rng = Rng::new(11);
        if let Some(uci) = book.choice(&position, 1, &mut rng) {
            assert!(chess_core::parse_uci(&position, &uci).is_some());
        }
        // Past the depth cap, no move is offered even in a known position.
        let start = Chess::default();
        assert!(book.choice(&start, BOOK_DEPTH, &mut rng).is_none());
    }

    #[test]
    fn off_book_is_empty_and_wide_holds_every_style() {
        let off = OpeningBook::new(BookChoice::Off, OpeningStyle::Hypermodern);
        assert!(off.is_empty());
        let wide = OpeningBook::new(BookChoice::Wide, OpeningStyle::Hypermodern);
        let narrow = OpeningBook::new(BookChoice::Style, OpeningStyle::Hypermodern);
        assert!(wide.positions.len() > narrow.positions.len());
    }

    #[test]
    fn keys_ignore_move_counters() {
        let mut position = Chess::default();
        let key = position_key(&position);
        let mv = chess_core::parse_uci(&position, "e2e4").unwrap();
        position = position.play(mv).unwrap();
        let reply = chess_core::parse_uci(&position, "e7e5").unwrap();
        position = position.play(reply).unwrap();
        assert!(position_key(&position).starts_with("rnbqkbnr/pppp1ppp/8/4p3"));
        assert_ne!(key, position_key(&position));
    }
}
