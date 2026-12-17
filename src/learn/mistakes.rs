//! F54 personalised mistake puzzles.
//!
//! Reviewed games already store every graded move, the engine's best move and
//! up to three MultiPV alternatives with their expected win share. This module
//! turns losing player moves into puzzle drafts: the position before the
//! mistake, the best move as the solution, and any alternative within three
//! win percent as also accepted. Pure so the filters and dedupe are testable
//! without a database or engine.

use std::collections::HashSet;

use crate::chess_core::{Game, parse_uci};
use crate::data::ReviewAlternative;
use crate::data::analytics::{AnalyticsData, AnalyticsGame};
use crate::review::commentary::Theme;
use crate::review::expectation;
use shakmaty::Color;

/// A mistake must cost at least this share of the expected score (20 win%).
pub const MIN_WIN_LOSS: f64 = 0.20;
/// Positions where the mover was already lost are skipped.
pub const DECIDED_LOW: f64 = 0.10;
/// Positions where the mover was already winning are skipped.
pub const DECIDED_HIGH: f64 = 0.90;
/// Alternatives within this much expected score of the best move are accepted.
pub const ACCEPT_WIN_MARGIN: f64 = 0.03;

/// One generated puzzle before it is stored.
#[derive(Clone, Debug, PartialEq)]
pub struct MistakeDraft {
    pub source_game_id: i64,
    pub source_ply: usize,
    pub source_date: Option<i64>,
    pub move_number: u32,
    pub opponent: String,
    pub played_san: String,
    pub played_move: String,
    pub win_loss: f64,
    pub win_before: f64,
    pub fen: String,
    pub solution_move: String,
    pub accepted: Vec<String>,
    pub themes: Vec<String>,
    pub position_hash: String,
}

/// Why candidate moves were left out, so the screen can explain the session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MistakeFilters {
    pub not_player: usize,
    pub below_threshold: usize,
    pub decided: usize,
    pub single_legal: usize,
    pub no_solution: usize,
    pub duplicate: usize,
}

/// The drafts in review order plus the filter counts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MistakeBuild {
    pub drafts: Vec<MistakeDraft>,
    pub filters: MistakeFilters,
}

/// Map a stored review theme to its Lichess puzzle theme name.
pub fn lichess_theme_key(theme: Theme) -> &'static str {
    match theme {
        Theme::HangingPiece => "hangingPiece",
        Theme::Fork => "fork",
        Theme::Pin => "pin",
        Theme::Skewer => "skewer",
        Theme::DiscoveredAttack => "discoveredAttack",
        Theme::BackRank => "backRankMate",
        Theme::MateThreat | Theme::MissedMate => "mate",
        Theme::TrappedPiece => "trappedPiece",
        Theme::WeakKing | Theme::KingSafety => "kingsideAttack",
        Theme::DoubledPawns | Theme::IsolatedPawn | Theme::PassedPawn | Theme::PawnStructure => {
            "pawnEndgame"
        }
        Theme::BadBishop => "bishopEndgame",
        Theme::OpenFile => "rookEndgame",
        Theme::DevelopmentLead => "opening",
        Theme::TimeTrouble | Theme::PieceActivity => "advantage",
    }
}

/// Build mistake puzzle drafts from every reviewed game for one profile.
///
/// Games are visited in load order (oldest first) and review moves by ply, so
/// the output is deterministic. Duplicate positions keep the first draft.
pub fn build_mistake_puzzles(data: &AnalyticsData) -> MistakeBuild {
    let mut out = MistakeBuild::default();
    let mut seen: HashSet<String> = HashSet::new();
    for game in &data.games {
        let Some(review) = game.review.as_ref() else {
            continue;
        };
        let Some(colour) = game.player_colour else {
            out.filters.not_player += review.moves.len();
            continue;
        };
        let Ok(parsed) = crate::chess_core::parse_pgn(&game.pgn) else {
            continue;
        };
        let Some(first) = parsed.first() else {
            continue;
        };
        let Ok((model, _)) = crate::chess_core::game_from_parsed(first) else {
            continue;
        };
        let ucis = model.uci_history();
        let mut walk = match &first.start_fen {
            Some(fen) => match Game::from_fen(fen) {
                Ok(g) => g,
                Err(_) => continue,
            },
            None => Game::new(),
        };
        for (ply, uci) in ucis.iter().enumerate() {
            let Some(mv) = review.moves.iter().find(|m| m.ply == ply) else {
                if walk.play_uci(uci).is_err() {
                    break;
                }
                continue;
            };
            if !is_player_ply(ply, colour) {
                out.filters.not_player += 1;
                if walk.play_uci(uci).is_err() {
                    break;
                }
                continue;
            }
            match draft_from_move(game, ply, uci, mv, &walk, colour) {
                DraftOutcome::Draft(draft) => {
                    if seen.insert(draft.position_hash.clone()) {
                        out.drafts.push(*draft);
                    } else {
                        out.filters.duplicate += 1;
                    }
                }
                DraftOutcome::Skip(reason) => match reason {
                    Skip::Below => out.filters.below_threshold += 1,
                    Skip::Decided => out.filters.decided += 1,
                    Skip::SingleLegal => out.filters.single_legal += 1,
                    Skip::NoSolution => out.filters.no_solution += 1,
                },
            }
            if walk.play_uci(uci).is_err() {
                break;
            }
        }
    }
    out
}

enum Skip {
    Below,
    Decided,
    SingleLegal,
    NoSolution,
}

enum DraftOutcome {
    Draft(Box<MistakeDraft>),
    Skip(Skip),
}

fn is_player_ply(ply: usize, colour: Color) -> bool {
    ply.is_multiple_of(2) == (colour == Color::White)
}

fn draft_from_move(
    game: &AnalyticsGame,
    ply: usize,
    uci: &str,
    mv: &crate::data::StoredReviewMove,
    walk: &Game,
    colour: Color,
) -> DraftOutcome {
    let Some(win_loss) = mv.win_loss else {
        return DraftOutcome::Skip(Skip::Below);
    };
    if win_loss.is_nan() || win_loss < MIN_WIN_LOSS {
        return DraftOutcome::Skip(Skip::Below);
    }
    let Some(cp_before) = mv.cp_before else {
        return DraftOutcome::Skip(Skip::NoSolution);
    };
    let win_before = expectation(cp_before);
    if win_before.is_nan() || win_before < DECIDED_LOW || win_before > DECIDED_HIGH {
        return DraftOutcome::Skip(Skip::Decided);
    }
    if walk.legal_moves().len() <= 1 {
        return DraftOutcome::Skip(Skip::SingleLegal);
    }
    let Some(best) = mv
        .best_move
        .as_deref()
        .map(|m| m.trim().to_ascii_lowercase())
        .filter(|m| !m.is_empty())
    else {
        return DraftOutcome::Skip(Skip::NoSolution);
    };
    if parse_uci(walk.position(), &best).is_none() {
        return DraftOutcome::Skip(Skip::NoSolution);
    }
    let accepted = accepted_moves(walk, &best, &mv.alternatives);
    let mut themes: Vec<String> = Vec::new();
    for theme in &mv.themes {
        let key = lichess_theme_key(*theme).to_string();
        if !themes.contains(&key) {
            themes.push(key);
        }
    }
    if themes.is_empty() {
        themes.push("advantage".into());
    }
    let opponent = game.opponent_for(colour);
    let hash = walk.hash();
    DraftOutcome::Draft(Box::new(MistakeDraft {
        source_game_id: game.id,
        source_ply: ply,
        source_date: game.played_at.or(Some(game.imported_at)),
        move_number: (ply / 2 + 1) as u32,
        opponent,
        played_san: mv.san.clone(),
        played_move: uci.to_ascii_lowercase(),
        win_loss,
        win_before,
        fen: walk.fen(),
        solution_move: best.clone(),
        accepted,
        themes,
        position_hash: format!("{hash:016x}"),
    }))
}

/// The accepted first moves: the engine's best move first, then every stored
/// MultiPV alternative within [`ACCEPT_WIN_MARGIN`] of the best expected score.
pub fn accepted_moves(walk: &Game, best: &str, alternatives: &[ReviewAlternative]) -> Vec<String> {
    let mut moves = vec![best.to_string()];
    let best_win = alternatives
        .iter()
        .find(|a| a.uci.eq_ignore_ascii_case(best))
        .or_else(|| alternatives.first())
        .map(|a| a.win);
    let Some(best_win) = best_win else {
        return moves;
    };
    for alt in alternatives {
        let uci = alt.uci.trim().to_ascii_lowercase();
        if uci.is_empty() || moves.iter().any(|m| m == &uci) {
            continue;
        }
        if alt.win + ACCEPT_WIN_MARGIN < best_win {
            continue;
        }
        if parse_uci(walk.position(), &uci).is_none() {
            continue;
        }
        moves.push(uci);
    }
    moves
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::ReviewAlternative;
    use crate::data::StoredReviewMove;
    use crate::data::analytics::{AnalyticsGame, GameReview, GameSource};

    const PGN: &str = "[Event \"Test\"]\n[White \"Me\"]\n[Black \"Them\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bc4 Nf6 4. Ng5 d5 5. exd5 Nxd5 6. Nxf7 Kxf7 7. Qf3+ Ke6 8. Nc3 Ncb4 9. a3 Nxc2+ 10. Kd1 Nxa1 11. Qf7+ Kd6 12. Qd5# 1-0";

    fn game_with(moves: Vec<StoredReviewMove>) -> AnalyticsData {
        AnalyticsData {
            profile_id: 1,
            games: vec![AnalyticsGame {
                id: 7,
                source: GameSource::ChessCom,
                white: "Me".into(),
                black: "Them".into(),
                player_colour: Some(Color::White),
                result: "1-0".into(),
                time_control: None,
                time_class: None,
                opening: "Italian Game".into(),
                eco: None,
                played_at: Some(1_700_000_000),
                imported_at: 1_700_000_100,
                termination: None,
                rated: true,
                pgn: PGN.into(),
                review: Some(GameReview {
                    id: 3,
                    accuracy_white: Some(90.0),
                    accuracy_black: Some(70.0),
                    depth: Some(16),
                    created_at: 1_700_000_200,
                    moves,
                }),
                replay: None,
            }],
            ratings: Vec::new(),
        }
    }

    fn mv(ply: usize, win_loss: f64, cp_before: i32) -> StoredReviewMove {
        StoredReviewMove {
            ply,
            san: "Nf3".into(),
            classification: Some("mistake".into()),
            cp_before: Some(cp_before),
            cp_after: Some(-300),
            win_loss: Some(win_loss),
            accuracy: Some(50.0),
            best_move: Some("f1c4".into()),
            comment: None,
            themes: vec![Theme::Fork],
            alternatives: vec![
                ReviewAlternative {
                    uci: "f1c4".into(),
                    win: 0.55,
                },
                ReviewAlternative {
                    uci: "b1c3".into(),
                    win: 0.53,
                },
                ReviewAlternative {
                    uci: "d2d4".into(),
                    win: 0.40,
                },
            ],
        }
    }

    #[test]
    fn losing_moves_become_drafts_with_best_and_close_alternatives_accepted() {
        // Ply 2 is White's second move (Nf3); position has many legal moves.
        let build = build_mistake_puzzles(&game_with(vec![mv(2, 0.25, 20)]));
        assert_eq!(build.drafts.len(), 1, "{:?}", build.filters);
        let draft = &build.drafts[0];
        assert_eq!(draft.source_game_id, 7);
        assert_eq!(draft.source_ply, 2);
        assert_eq!(draft.move_number, 2);
        assert_eq!(draft.opponent, "Them");
        assert_eq!(draft.solution_move, "f1c4");
        assert_eq!(draft.accepted, vec!["f1c4", "b1c3"]);
        assert!(!draft.accepted.contains(&"d2d4".to_string()));
        assert!(draft.themes.contains(&"fork".to_string()));
        assert!(!draft.fen.is_empty());
        assert_eq!(draft.position_hash.len(), 16);
    }

    #[test]
    fn filters_drop_small_losses_decided_positions_single_moves_and_duplicates() {
        // Not the player's move.
        let build = build_mistake_puzzles(&game_with(vec![mv(1, 0.5, 20)]));
        assert!(build.drafts.is_empty());
        assert_eq!(build.filters.not_player, 1);

        // Under 20 win%.
        let build = build_mistake_puzzles(&game_with(vec![mv(2, 0.19, 20)]));
        assert!(build.drafts.is_empty());
        assert_eq!(build.filters.below_threshold, 1);

        // Already decided: cp 900 is over 90 win percent, cp -900 under 10.
        let build = build_mistake_puzzles(&game_with(vec![mv(2, 0.3, 900)]));
        assert!(build.drafts.is_empty());
        assert_eq!(build.filters.decided, 1);
        let build = build_mistake_puzzles(&game_with(vec![mv(2, 0.3, -900)]));
        assert!(build.drafts.is_empty());
        assert_eq!(build.filters.decided, 1);

        // Duplicate position: the same position reviewed in two games.
        let mut two = game_with(vec![mv(2, 0.3, 20)]);
        let mut copy = two.games[0].clone();
        copy.id = 8;
        two.games.push(copy);
        let build = build_mistake_puzzles(&two);
        assert_eq!(build.drafts.len(), 1);
        assert_eq!(build.filters.duplicate, 1);

        // Missing best move.
        let mut no_best = mv(2, 0.3, 20);
        no_best.best_move = None;
        let build = build_mistake_puzzles(&game_with(vec![no_best]));
        assert!(build.drafts.is_empty());
        assert_eq!(build.filters.no_solution, 1);
    }

    #[test]
    fn single_legal_move_positions_are_skipped() {
        // A check position with one legal reply: after 1. e4 e5 2. Qh5 Nc6
        // 3. Qxf7+ the black king has one move (Ke6? no: Kxf7 is one legal
        // move, but the review row below is White's). Instead use the FEN of
        // a position with a single legal move by replaying a custom short game.
        let pgn = "[Event \"T\"]\n[White \"Me\"]\n[Black \"Them\"]\n[Result \"*\"]\n\n1. f3 e5 2. g4 Qh4# 0-1";
        let mut data = game_with(vec![StoredReviewMove {
            ply: 2,
            san: "g4".into(),
            classification: Some("blunder".into()),
            cp_before: Some(20),
            cp_after: Some(-10000),
            win_loss: Some(0.5),
            accuracy: Some(0.0),
            best_move: Some("e2e4".into()),
            comment: None,
            themes: vec![Theme::BackRank],
            alternatives: vec![ReviewAlternative {
                uci: "e2e4".into(),
                win: 0.5,
            }],
        }]);
        data.games[0].pgn = pgn.into();
        // White's 2. g4 is ply 2; the position before it has many legal moves.
        let build = build_mistake_puzzles(&data);
        assert_eq!(build.drafts.len(), 1);
        // A position with a single legal reply: White is in check on h1 and
        // can only capture the queen on g2.
        let mut single = mv(0, 0.4, 0);
        single.best_move = Some("h1g2".into());
        single.alternatives = vec![ReviewAlternative {
            uci: "h1g2".into(),
            win: 0.6,
        }];
        let one = AnalyticsData {
            profile_id: 1,
            games: vec![AnalyticsGame {
                pgn: "[Event \"T\"]\n[White \"Me\"]\n[Black \"Them\"]\n[FEN \"4k3/8/8/8/8/8/6q1/7K w - - 0 1\"]\n[SetUp \"1\"]\n[Result \"*\"]\n\n1. Kxg2 0-1".into(),
                ..data.games[0].clone()
            }],
            ratings: Vec::new(),
        };
        let mut one = one;
        one.games[0].review.as_mut().unwrap().moves = vec![single];
        let parsed = crate::chess_core::parse_pgn(&one.games[0].pgn);
        eprintln!(
            "parsed ok={} err={:?}",
            parsed.is_ok(),
            parsed.as_ref().err()
        );
        if let Ok(p) = &parsed {
            eprintln!(
                "first={:?}",
                p.first().map(|f| (f.start_fen.clone(), f.sans.clone()))
            );
            let g = crate::chess_core::game_from_parsed(p.first().unwrap());
            eprintln!("game={:?}", g.as_ref().map(|(g, _)| g.legal_moves().len()));
        }
        let build = build_mistake_puzzles(&one);
        eprintln!("build={:?}", build);
        assert!(build.drafts.is_empty());
        assert_eq!(build.filters.single_legal, 1);
    }
}
