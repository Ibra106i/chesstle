//! Opening recognition from a shipped ECO table, and the offline explorer.
//!
//! Recognition is exact-prefix matching: a name is claimed only when the
//! moves played are a complete line in the table. A game that leaves the table
//! keeps the deepest line it did follow, and a game that never enters it is
//! reported as unidentified rather than guessed.
//!
//! The explorer reports what the player's own stored games did in a position:
//! real frequencies and real results, scoped to the active profile. It never
//! presents an invented masters database.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::chess_core::Game;

/// One named line: a move order in UCI, with its ECO code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opening {
    pub eco: &'static str,
    pub name: &'static str,
    pub ucis: &'static [&'static str],
}

/// The shipped table. Codes and names follow the standard ECO classification;
/// each entry is the move order the name actually belongs to, not a family
/// approximation.
pub const OPENINGS: &[Opening] = &[
    // King's pawn openings.
    Opening {
        eco: "B00",
        name: "King's Pawn Opening",
        ucis: &["e2e4"],
    },
    Opening {
        eco: "C20",
        name: "King's Pawn Game",
        ucis: &["e2e4", "e7e5"],
    },
    Opening {
        eco: "C44",
        name: "King's Knight Opening",
        ucis: &["e2e4", "e7e5", "g1f3"],
    },
    Opening {
        eco: "C21",
        name: "Center Game",
        ucis: &["e2e4", "e7e5", "d2d4"],
    },
    Opening {
        eco: "C30",
        name: "King's Gambit",
        ucis: &["e2e4", "e7e5", "f2f4"],
    },
    Opening {
        eco: "C33",
        name: "King's Gambit Accepted",
        ucis: &["e2e4", "e7e5", "f2f4", "e5f4"],
    },
    Opening {
        eco: "C50",
        name: "Italian Game",
        ucis: &["e2e4", "e7e5", "g1f3", "b8c6", "f1c4"],
    },
    Opening {
        eco: "C50",
        name: "Giuoco Piano",
        ucis: &["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5"],
    },
    Opening {
        eco: "C50",
        name: "Italian Game: Two Knights Defense",
        ucis: &["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6"],
    },
    Opening {
        eco: "C60",
        name: "Ruy Lopez",
        ucis: &["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"],
    },
    Opening {
        eco: "C65",
        name: "Ruy Lopez: Berlin Defense",
        ucis: &["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "g8f6"],
    },
    Opening {
        eco: "C68",
        name: "Ruy Lopez: Exchange Variation",
        ucis: &[
            "e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6", "b5c6", "d7c6",
        ],
    },
    Opening {
        eco: "C42",
        name: "Petrov Defense",
        ucis: &["e2e4", "e7e5", "g1f3", "g8f6"],
    },
    Opening {
        eco: "C25",
        name: "Vienna Game",
        ucis: &["e2e4", "e7e5", "b1c3"],
    },
    Opening {
        eco: "C23",
        name: "Bishop's Opening",
        ucis: &["e2e4", "e7e5", "f1c4"],
    },
    // Sicilian.
    Opening {
        eco: "B20",
        name: "Sicilian Defense",
        ucis: &["e2e4", "c7c5"],
    },
    Opening {
        eco: "B22",
        name: "Sicilian Defense: Alapin Variation",
        ucis: &["e2e4", "c7c5", "c2c3"],
    },
    Opening {
        eco: "B23",
        name: "Sicilian Defense: Closed",
        ucis: &["e2e4", "c7c5", "b1c3"],
    },
    Opening {
        eco: "B27",
        name: "Sicilian Defense: Open",
        ucis: &["e2e4", "c7c5", "g1f3"],
    },
    Opening {
        eco: "B50",
        name: "Sicilian Defense: Modern Variations",
        ucis: &["e2e4", "c7c5", "g1f3", "d7d6"],
    },
    Opening {
        eco: "B33",
        name: "Sicilian Defense: Sveshnikov Variation",
        ucis: &[
            "e2e4", "c7c5", "g1f3", "b8c6", "d2d4", "c5d4", "f3d4", "g8f6", "b1c3", "e7e5",
        ],
    },
    Opening {
        eco: "B90",
        name: "Sicilian Defense: Najdorf Variation",
        ucis: &[
            "e2e4", "c7c5", "g1f3", "d7d6", "d2d4", "c5d4", "f3d4", "g8f6", "b1c3", "a7a6",
        ],
    },
    Opening {
        eco: "B31",
        name: "Sicilian Defense: Rossolimo Variation",
        ucis: &["e2e4", "c7c5", "g1f3", "b8c6", "f1b5"],
    },
    // French, Caro-Kann and the other semi-open games.
    Opening {
        eco: "C00",
        name: "French Defense",
        ucis: &["e2e4", "e7e6"],
    },
    Opening {
        eco: "C02",
        name: "French Defense: Advance Variation",
        ucis: &["e2e4", "e7e6", "d2d4", "d7d5", "e4e5"],
    },
    Opening {
        eco: "C11",
        name: "French Defense: Classical Variation",
        ucis: &["e2e4", "e7e6", "d2d4", "d7d5", "b1c3", "g8f6"],
    },
    Opening {
        eco: "C10",
        name: "French Defense: Paulsen Variation",
        ucis: &["e2e4", "e7e6", "d2d4", "d7d5", "b1c3"],
    },
    Opening {
        eco: "B10",
        name: "Caro-Kann Defense",
        ucis: &["e2e4", "c7c6"],
    },
    Opening {
        eco: "B12",
        name: "Caro-Kann Defense: Advance Variation",
        ucis: &["e2e4", "c7c6", "d2d4", "d7d5", "e4e5"],
    },
    Opening {
        eco: "B18",
        name: "Caro-Kann Defense: Classical Variation",
        ucis: &[
            "e2e4", "c7c6", "d2d4", "d7d5", "b1c3", "d5e4", "c3e4", "c8f5",
        ],
    },
    Opening {
        eco: "B01",
        name: "Scandinavian Defense",
        ucis: &["e2e4", "d7d5"],
    },
    Opening {
        eco: "B02",
        name: "Alekhine Defense",
        ucis: &["e2e4", "g8f6"],
    },
    Opening {
        eco: "B07",
        name: "Pirc Defense",
        ucis: &["e2e4", "d7d6", "d2d4", "g8f6", "b1c3"],
    },
    Opening {
        eco: "B06",
        name: "Modern Defense",
        ucis: &["e2e4", "g7g6"],
    },
    // Queen's pawn and Indian games.
    Opening {
        eco: "D00",
        name: "Queen's Pawn Game",
        ucis: &["d2d4", "d7d5"],
    },
    Opening {
        eco: "A45",
        name: "Indian Game",
        ucis: &["d2d4", "g8f6"],
    },
    Opening {
        eco: "D06",
        name: "Queen's Gambit",
        ucis: &["d2d4", "d7d5", "c2c4"],
    },
    Opening {
        eco: "D20",
        name: "Queen's Gambit Accepted",
        ucis: &["d2d4", "d7d5", "c2c4", "d5c4"],
    },
    Opening {
        eco: "D30",
        name: "Queen's Gambit Declined",
        ucis: &["d2d4", "d7d5", "c2c4", "e7e6"],
    },
    Opening {
        eco: "D02",
        name: "London System",
        ucis: &["d2d4", "d7d5", "g1f3", "g8f6", "c1f4"],
    },
    Opening {
        eco: "E60",
        name: "King's Indian Defense",
        ucis: &["d2d4", "g8f6", "c2c4", "g7g6"],
    },
    Opening {
        eco: "A80",
        name: "Dutch Defense",
        ucis: &["d2d4", "f7f5"],
    },
    Opening {
        eco: "A57",
        name: "Benko Gambit",
        ucis: &["d2d4", "g8f6", "c2c4", "c7c5", "d4d5", "b7b5"],
    },
    // Flank openings.
    Opening {
        eco: "A10",
        name: "English Opening",
        ucis: &["c2c4"],
    },
    Opening {
        eco: "A20",
        name: "English Opening: Reversed Sicilian",
        ucis: &["c2c4", "e7e5"],
    },
    Opening {
        eco: "A30",
        name: "English Opening: Symmetrical Variation",
        ucis: &["c2c4", "c7c5"],
    },
    Opening {
        eco: "A04",
        name: "Reti Opening",
        ucis: &["g1f3"],
    },
    Opening {
        eco: "A05",
        name: "Reti Opening: King's Indian Attack",
        ucis: &["g1f3", "g8f6"],
    },
    Opening {
        eco: "A00",
        name: "Polish Opening",
        ucis: &["b2b4"],
    },
];

/// The opening a move sequence belongs to: the longest table line that the
/// sequence fully contains.
///
/// `ucis` is the game from its start position. A line matches only when every
/// one of its moves appears, in order, from the first ply.
pub fn identify(ucis: &[String]) -> Option<&'static Opening> {
    let mut best: Option<&'static Opening> = None;
    let mut best_len = 0;
    for opening in OPENINGS {
        if opening.ucis.len() > ucis.len() {
            continue;
        }
        let matches = opening
            .ucis
            .iter()
            .zip(ucis.iter())
            .all(|(want, played)| want.eq_ignore_ascii_case(played));
        if matches {
            let len = opening.ucis.len();
            // Deeper lines win; equal depth keeps the first, which is the
            // broader name, so "Giuoco Piano" does not replace "Italian Game"
            // with the same move count by accident.
            if len > best_len {
                best = Some(opening);
                best_len = len;
            }
        }
    }
    best
}

/// True when the position after this move order is still inside a shipped line.
///
/// This is what makes a reviewed move "Book": the move led to a position the
/// table actually knows, so no engine judgement is being dressed up as theory.
pub fn is_theory(ucis: &[String]) -> bool {
    if ucis.is_empty() {
        return false;
    }
    OPENINGS.iter().any(|opening| {
        opening.ucis.len() >= ucis.len()
            && opening
                .ucis
                .iter()
                .zip(ucis.iter())
                .all(|(want, played)| want.eq_ignore_ascii_case(played))
    })
}

/// How many plies of the game are explained by shipped theory.
pub fn theory_depth(ucis: &[String]) -> usize {
    let mut deepest = 0;
    for opening in OPENINGS {
        if opening.ucis.len() > ucis.len() {
            continue;
        }
        if opening
            .ucis
            .iter()
            .zip(ucis.iter())
            .all(|(want, played)| want.eq_ignore_ascii_case(played))
        {
            deepest = deepest.max(opening.ucis.len());
        }
    }
    deepest
}

/// One move as the explorer reports it: what the player's own games did here.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplorerMove {
    pub uci: String,
    pub san: String,
    /// Games in the sample that played this move.
    pub games: u32,
    pub white_wins: u32,
    pub black_wins: u32,
    pub draws: u32,
}

impl ExplorerMove {
    /// Score for White, 0.0–1.0, over the games that played this move.
    pub fn white_score(&self) -> f64 {
        let total = self.white_wins + self.black_wins + self.draws;
        if total == 0 {
            return 0.5;
        }
        (self.white_wins as f64 + self.draws as f64 / 2.0) / total as f64
    }

    pub fn share(&self, of: u32) -> f64 {
        if of == 0 {
            return 0.0;
        }
        self.games as f64 / of as f64
    }
}

/// Result of the local explorer for one position.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExplorerReport {
    pub moves: Vec<ExplorerMove>,
    /// Games in the sample that reached this position.
    pub games: u32,
}

impl ExplorerReport {
    /// Games in the sample that played any move from this position.
    #[allow(dead_code)] // public summary with the explorer model; not called by screens.
    pub fn total(&self) -> u32 {
        self.moves.iter().map(|m| m.games).sum()
    }

    /// Sorted by frequency, the way an explorer lists continuations.
    pub fn sorted(&mut self) {
        self.moves
            .sort_by(|a, b| b.games.cmp(&a.games).then_with(|| a.san.cmp(&b.san)));
    }
}

/// Every sampled game mined once into a position index.
///
/// Parsing and replaying the sample PGNs is the expensive part of the explorer,
/// and a review screen asks about a new position on every arrow step. Building
/// the index once off the UI thread makes each position lookup a hash-map hit
/// instead of a full re-walk of hundreds of games.
#[derive(Default, Clone)]
pub struct ExplorerIndex {
    positions: HashMap<u64, ExplorerEntry>,
}

#[derive(Default, Clone)]
struct ExplorerEntry {
    reached: u32,
    moves: BTreeMap<String, ExplorerMove>,
}

impl ExplorerIndex {
    pub fn build(games: &[String]) -> Self {
        let mut positions: HashMap<u64, ExplorerEntry> = HashMap::new();
        for pgn in games {
            let Ok(parsed) = crate::chess_core::parse_pgn(pgn) else {
                continue;
            };
            let Some(first) = parsed.first() else {
                continue;
            };
            let Ok((game, _)) = crate::chess_core::game_from_parsed(first) else {
                continue;
            };
            let result = first.result.as_deref().unwrap_or("*");
            let mut board = match &first.start_fen {
                Some(fen) => match Game::from_fen(fen) {
                    Ok(g) => g,
                    Err(_) => continue,
                },
                None => Game::new(),
            };
            // A game that transposes back into a position is counted once at
            // its first visit, matching `explore`'s per-target behaviour.
            let mut seen: HashSet<u64> = HashSet::new();
            for entry in game.entries() {
                let hash = board.hash();
                if seen.insert(hash) {
                    let slot = positions.entry(hash).or_default();
                    slot.reached += 1;
                    slot.moves
                        .entry(entry.uci.clone())
                        .and_modify(|m| {
                            m.games += 1;
                            match result {
                                "1-0" => m.white_wins += 1,
                                "0-1" => m.black_wins += 1,
                                _ => m.draws += 1,
                            }
                        })
                        .or_insert_with(|| ExplorerMove {
                            uci: entry.uci.clone(),
                            san: entry.san.clone(),
                            games: 1,
                            white_wins: u32::from(result == "1-0"),
                            black_wins: u32::from(result == "0-1"),
                            draws: u32::from(!matches!(result, "1-0" | "0-1")),
                        });
                }
                let _ = board.play(entry.mv);
            }
            // The final position has no continuation, but still counts as
            // reached when the game ends there for the first time.
            let final_hash = board.hash();
            if seen.insert(final_hash) {
                positions.entry(final_hash).or_default().reached += 1;
            }
        }
        Self { positions }
    }

    pub fn report(&self, target: u64) -> ExplorerReport {
        let Some(entry) = self.positions.get(&target) else {
            return ExplorerReport::default();
        };
        let mut report = ExplorerReport {
            moves: entry.moves.values().cloned().collect(),
            games: entry.reached,
        };
        report.sorted();
        report
    }
}

/// Walk stored games and report the moves actually played in one position.
///
/// `target` is the Zobrist hash of the position. Each game is replayed from its
/// own start position, so games that begin from a FEN are handled too. The
/// result token of each game is credited to the side that won it.
#[allow(dead_code)] // reference implementation the indexed path is tested against.
pub fn explore(games: &[String], target: u64) -> ExplorerReport {
    let mut counts: BTreeMap<String, ExplorerMove> = BTreeMap::new();
    let mut reached = 0u32;

    for pgn in games {
        let Ok(parsed) = crate::chess_core::parse_pgn(pgn) else {
            continue;
        };
        let Some(first) = parsed.first() else {
            continue;
        };
        let Ok((game, _)) = crate::chess_core::game_from_parsed(first) else {
            continue;
        };
        let result = first.result.as_deref().unwrap_or("*");

        // Replay once more so each ply's position is available.
        let mut board = match &first.start_fen {
            Some(fen) => match Game::from_fen(fen) {
                Ok(g) => g,
                Err(_) => continue,
            },
            None => Game::new(),
        };
        // Walk the game and stop at the first visit to the target, so a game
        // that transposes back into the position is not counted twice.
        let mut hit = false;
        for entry in game.entries() {
            if board.hash() == target {
                hit = true;
                counts
                    .entry(entry.uci.clone())
                    .and_modify(|m| {
                        m.games += 1;
                        match result {
                            "1-0" => m.white_wins += 1,
                            "0-1" => m.black_wins += 1,
                            _ => m.draws += 1,
                        }
                    })
                    .or_insert_with(|| ExplorerMove {
                        uci: entry.uci.clone(),
                        san: entry.san.clone(),
                        games: 1,
                        white_wins: u32::from(result == "1-0"),
                        black_wins: u32::from(result == "0-1"),
                        draws: u32::from(!matches!(result, "1-0" | "0-1")),
                    });
                break;
            }
            let _ = board.play(entry.mv);
        }
        // The final position has no continuation, but it still counts as a
        // game that reached the position.
        if !hit && board.hash() == target {
            hit = true;
        }
        if hit {
            reached += 1;
        }
    }

    let mut report = ExplorerReport {
        moves: counts.into_values().collect(),
        games: reached,
    };
    report.sorted();
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ucis(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_named_line_is_identified() {
        let game = ucis(&["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5"]);
        let opening = identify(&game).expect("a named opening");
        assert_eq!(opening.name, "Giuoco Piano");
        assert_eq!(opening.eco, "C50");
    }

    #[test]
    fn the_deepest_matching_line_wins() {
        let ruy = ucis(&["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "g8f6"]);
        assert_eq!(identify(&ruy).unwrap().name, "Ruy Lopez: Berlin Defense");

        let sicilian = ucis(&[
            "e2e4", "c7c5", "g1f3", "d7d6", "d2d4", "c5d4", "f3d4", "g8f6", "b1c3", "a7a6",
        ]);
        assert_eq!(
            identify(&sicilian).unwrap().name,
            "Sicilian Defense: Najdorf Variation"
        );
    }

    #[test]
    fn a_game_that_leaves_the_table_keeps_the_last_named_line() {
        // A Najdorf move order that then leaves the table at ply 11.
        let game = ucis(&[
            "e2e4", "c7c5", "g1f3", "d7d6", "d2d4", "c5d4", "f3d4", "g8f6", "b1c3", "a7a6", "c1e3",
        ]);
        let opening = identify(&game).expect("the table line it did follow");
        assert_eq!(opening.name, "Sicilian Defense: Najdorf Variation");
        assert_eq!(opening.ucis.len(), 10);
    }

    #[test]
    fn an_unusual_first_move_has_no_name() {
        assert!(identify(&ucis(&["h2h4"])).is_none());
        assert!(identify(&[]).is_none());
    }

    #[test]
    fn a_transposition_off_the_table_is_not_claimed() {
        // 1.d4 Nf6 2.Nf3 d5 is a London move order only after 3.Bf4; the table
        // does not contain this shorter order, and must not guess.
        let game = ucis(&["d2d4", "g8f6", "g1f3", "d7d5"]);
        let opening = identify(&game).expect("Indian Game is inside the table");
        assert_eq!(opening.name, "Indian Game");
    }

    #[test]
    fn theory_is_a_prefix_not_a_shape() {
        assert!(is_theory(&ucis(&["e2e4", "e7e5", "g1f3"])));
        // Past the end of every line that starts this way.
        assert!(!is_theory(&ucis(&[
            "e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5", "c2c3"
        ])));
        // Three plies of the King's Knight Opening, and no deeper line
        // continues that exact order.
        assert_eq!(theory_depth(&ucis(&["e2e4", "e7e5", "g1f3"])), 3);
    }

    #[test]
    fn the_explorer_counts_moves_and_results_from_real_games() {
        let win = "[Event \"t\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n";
        let loss = "[Event \"t\"]\n[Result \"0-1\"]\n\n1. e4 c5 2. Nf3 d6 0-1\n";
        let draw = "[Event \"t\"]\n[Result \"1/2-1/2\"]\n\n1. d4 d5 1/2-1/2\n";

        let start = Game::new().hash();
        let report = explore(
            &[win.to_string(), loss.to_string(), draw.to_string()],
            start,
        );
        assert_eq!(report.moves.len(), 2, "e4 and d4 are two first moves");
        assert_eq!(report.games, 3, "all three games started here");

        let e4 = report
            .moves
            .iter()
            .find(|m| m.uci == "e2e4")
            .expect("e4 was played twice");
        assert_eq!(e4.games, 2);
        assert_eq!(e4.white_wins, 1);
        assert_eq!(e4.black_wins, 1);
        assert!((e4.white_score() - 0.5).abs() < 1e-9);
        assert!((e4.share(report.total()) - 2.0 / 3.0).abs() < 1e-9);

        let d4 = report
            .moves
            .iter()
            .find(|m| m.uci == "d2d4")
            .expect("d4 was played once");
        assert_eq!(d4.draws, 1);
        assert!((d4.white_score() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn the_explorer_finds_a_later_position() {
        let pgn = "[Event \"t\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n";
        let mut game = Game::new();
        for uci in ["e2e4", "e7e5", "g1f3"] {
            game.play_uci(uci).unwrap();
        }
        let report = explore(&[pgn.to_string()], game.hash());
        assert_eq!(report.moves.len(), 1);
        assert_eq!(report.moves[0].san, "Nc6");
        assert_eq!(report.moves[0].games, 1);
    }

    #[test]
    fn the_index_answers_every_position_like_the_direct_walk() {
        let win = "[Event \"t\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n";
        let loss = "[Event \"t\"]\n[Result \"0-1\"]\n\n1. e4 c5 2. Nf3 d6 0-1\n";
        let draw = "[Event \"t\"]\n[Result \"1/2-1/2\"]\n\n1. d4 d5 1/2-1/2\n";
        let sample = vec![win.to_string(), loss.to_string(), draw.to_string()];
        let index = ExplorerIndex::build(&sample);

        let mut positions = vec![Game::new().hash()];
        for ucis in [
            vec!["e2e4"],
            vec!["e2e4", "e7e5"],
            vec!["e2e4", "e7e5", "g1f3"],
            vec!["e2e4", "e7e5", "g1f3", "b8c6"],
            vec!["e2e4", "c7c5"],
            vec!["d2d4", "d7d5"],
            vec!["a2a3"],
        ] {
            let mut game = Game::new();
            for uci in ucis {
                game.play_uci(uci).unwrap();
            }
            positions.push(game.hash());
        }
        for hash in positions {
            assert_eq!(index.report(hash), explore(&sample, hash));
        }
    }
}
