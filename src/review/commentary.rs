//! Rule-based coach commentary.
//!
//! Every sentence here is derived from the position and the engine's own
//! analysis, never from a language model and never from invented data. The
//! detectors look at the board before and after a move with shakmaty, while
//! the win-probability arithmetic and the category come from `review::mod`.
//!
//! A note always states five things: what was played, the theme that makes it
//! matter, the move Stockfish preferred, how far the evaluation moved, and
//! what that leaves on the board. When no detector fires, the note still says
//! what happened and what the engine preferred, so a problem move is never
//! left unexplained.

use shakmaty::attacks::{bishop_attacks, rook_attacks};
use shakmaty::{Bitboard, Board, Chess, Color, Move, Position, Role, Square};

use super::{Classification, Judgement, Score, colour_name, is_sacrifice};

/// The tactical and positional themes the coach recognises.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Theme {
    HangingPiece,
    Fork,
    Pin,
    Skewer,
    DiscoveredAttack,
    BackRank,
    MateThreat,
    MissedMate,
    TrappedPiece,
    WeakKing,
    DoubledPawns,
    IsolatedPawn,
    PassedPawn,
    BadBishop,
    OpenFile,
    DevelopmentLead,
    TimeTrouble,
    PawnStructure,
    KingSafety,
    PieceActivity,
}

impl Theme {
    /// Every theme the coach can name, ordered as documented in the bundle.
    pub const ALL: [Theme; 20] = [
        Theme::HangingPiece,
        Theme::Fork,
        Theme::Pin,
        Theme::Skewer,
        Theme::DiscoveredAttack,
        Theme::BackRank,
        Theme::MateThreat,
        Theme::MissedMate,
        Theme::TrappedPiece,
        Theme::WeakKing,
        Theme::DoubledPawns,
        Theme::IsolatedPawn,
        Theme::PassedPawn,
        Theme::BadBishop,
        Theme::OpenFile,
        Theme::DevelopmentLead,
        Theme::TimeTrouble,
        Theme::PawnStructure,
        Theme::KingSafety,
        Theme::PieceActivity,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Theme::HangingPiece => "Hanging piece",
            Theme::Fork => "Fork",
            Theme::Pin => "Pin",
            Theme::Skewer => "Skewer",
            Theme::DiscoveredAttack => "Discovered attack",
            Theme::BackRank => "Back-rank weakness",
            Theme::MateThreat => "Mate threat",
            Theme::MissedMate => "Missed mate",
            Theme::TrappedPiece => "Trapped piece",
            Theme::WeakKing => "Weak king",
            Theme::DoubledPawns => "Doubled pawns",
            Theme::IsolatedPawn => "Isolated pawn",
            Theme::PassedPawn => "Passed pawn",
            Theme::BadBishop => "Bad bishop",
            Theme::OpenFile => "Open file",
            Theme::DevelopmentLead => "Development lead",
            Theme::TimeTrouble => "Time trouble",
            Theme::PawnStructure => "Pawn structure",
            Theme::KingSafety => "King safety",
            Theme::PieceActivity => "Piece activity",
        }
    }

    /// A stable storage key, used by the stored review's `themes` column.
    pub fn key(self) -> &'static str {
        match self {
            Theme::HangingPiece => "hanging_piece",
            Theme::Fork => "fork",
            Theme::Pin => "pin",
            Theme::Skewer => "skewer",
            Theme::DiscoveredAttack => "discovered_attack",
            Theme::BackRank => "back_rank",
            Theme::MateThreat => "mate_threat",
            Theme::MissedMate => "missed_mate",
            Theme::TrappedPiece => "trapped_piece",
            Theme::WeakKing => "weak_king",
            Theme::DoubledPawns => "doubled_pawns",
            Theme::IsolatedPawn => "isolated_pawn",
            Theme::PassedPawn => "passed_pawn",
            Theme::BadBishop => "bad_bishop",
            Theme::OpenFile => "open_file",
            Theme::DevelopmentLead => "development_lead",
            Theme::TimeTrouble => "time_trouble",
            Theme::PawnStructure => "pawn_structure",
            Theme::KingSafety => "king_safety",
            Theme::PieceActivity => "piece_activity",
        }
    }

    /// Parse a stored key back into a theme; unknown keys are ignored.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == key.trim())
    }

    fn priority(self) -> u8 {
        match self {
            Theme::MissedMate => 0,
            Theme::MateThreat => 1,
            Theme::HangingPiece => 2,
            Theme::Fork => 3,
            Theme::Pin => 4,
            Theme::Skewer => 5,
            Theme::DiscoveredAttack => 6,
            Theme::BackRank => 7,
            Theme::TrappedPiece => 8,
            Theme::WeakKing => 9,
            Theme::PassedPawn => 10,
            Theme::DoubledPawns => 11,
            Theme::IsolatedPawn => 12,
            Theme::BadBishop => 13,
            Theme::OpenFile => 14,
            Theme::DevelopmentLead => 15,
            Theme::TimeTrouble => 16,
            Theme::PawnStructure => 17,
            Theme::KingSafety => 18,
            Theme::PieceActivity => 19,
        }
    }
}

/// One detector's finding, in plain words.
#[derive(Clone, Debug, PartialEq)]
pub struct Observation {
    pub theme: Theme,
    pub detail: String,
}

/// A complete coach note for one played move.
#[derive(Clone, Debug)]
pub struct Note {
    /// The most urgent theme that actually fired, if any did.
    pub primary: Option<Theme>,
    pub observations: Vec<Observation>,
    pub classification: Classification,
    /// What was played and why the primary theme matters.
    pub what: String,
    /// Stockfish's own choice, in SAN.
    pub engine: Option<String>,
    /// The evaluation before and after, from the mover's side.
    pub swing: String,
    /// What the move leaves behind.
    pub consequence: &'static str,
    /// Share of the expected score the move cost, as a percentage.
    pub loss_pct: f64,
}

impl Note {
    /// The paragraphs the Coach tab renders, in reading order.
    pub fn paragraphs(&self) -> Vec<String> {
        let mut out = vec![self.what.clone()];
        if let Some(engine) = &self.engine {
            out.push(engine.clone());
        }
        out.push(self.swing.clone());
        out.push(self.consequence.to_string());
        out
    }
}

/// Every theme detector that fires for this move, most urgent first.
///
/// `before` is the position in which the move was played; `mv` is that move.
pub fn detect(
    before: &Chess,
    mv: Move,
    j: &Judgement,
    class: Option<Classification>,
) -> Vec<Observation> {
    let Ok(after) = before.clone().play(mv) else {
        return Vec::new();
    };
    let mover = before.turn();
    let mut found: Vec<Observation> = Vec::new();

    if j.missed_mate()
        && let Some(Score::Mate(n)) = j.before
    {
        found.push(Observation {
            theme: Theme::MissedMate,
            detail: format!(
                "A forced mate in {n} was on the board before {} was played.",
                colour_name(mover)
            ),
        });
    }

    if let Some(detail) = mate_threat(&after) {
        found.push(Observation {
            theme: Theme::MateThreat,
            detail,
        });
    }

    if let Some(detail) = hanging_piece(&after, mv, mover) {
        found.push(Observation {
            theme: Theme::HangingPiece,
            detail,
        });
    }

    if let Some(detail) = fork(&after, mv, mover) {
        found.push(Observation {
            theme: Theme::Fork,
            detail,
        });
    }

    if let Some(detail) = pin(&after, mover) {
        found.push(Observation {
            theme: Theme::Pin,
            detail,
        });
    }

    if let Some(detail) = skewer(&after, mover) {
        found.push(Observation {
            theme: Theme::Skewer,
            detail,
        });
    }

    if let Some(detail) = discovered_attack(before, &after, mv, mover) {
        found.push(Observation {
            theme: Theme::DiscoveredAttack,
            detail,
        });
    }

    if let Some(detail) = back_rank(&after, mover) {
        found.push(Observation {
            theme: Theme::BackRank,
            detail,
        });
    }

    if let Some(detail) = trapped_piece(&after, mover) {
        found.push(Observation {
            theme: Theme::TrappedPiece,
            detail,
        });
    }

    if let Some(detail) = weak_king(&after, mover) {
        found.push(Observation {
            theme: Theme::WeakKing,
            detail,
        });
    }

    if let Some(detail) = pawn_structure(&after, mover) {
        found.push(detail);
    }

    if let Some(detail) = bad_bishop(&after, mover, j.ply) {
        found.push(Observation {
            theme: Theme::BadBishop,
            detail,
        });
    }

    if let Some(detail) = open_file(&after, mover) {
        found.push(Observation {
            theme: Theme::OpenFile,
            detail,
        });
    }

    if let Some(detail) = development_lead(&after, mover, j) {
        found.push(Observation {
            theme: Theme::DevelopmentLead,
            detail,
        });
    }

    if let Some(detail) = pawn_structure_label(&after, mover) {
        found.push(Observation {
            theme: Theme::PawnStructure,
            detail,
        });
    }

    if let Some(detail) = king_safety_note(&after, mover) {
        found.push(Observation {
            theme: Theme::KingSafety,
            detail,
        });
    }

    if let Some(detail) = piece_activity_note(&after, mover) {
        found.push(Observation {
            theme: Theme::PieceActivity,
            detail,
        });
    }

    if j.time_pressure && class.is_some_and(Classification::is_problem) {
        found.push(Observation {
            theme: Theme::TimeTrouble,
            detail: format!(
                "{} played this move with less than thirty seconds on the clock.",
                colour_name(mover)
            ),
        });
    }

    found.sort_by_key(|o| o.theme.priority());
    found
}

/// Build the complete note. `None` only when the move has no classification
/// at all, which means the position was never evaluated twice.
pub fn note(before: &Chess, mv: Move, j: &Judgement, class: Classification) -> Option<Note> {
    let loss = j.loss()?;
    let observations = detect(before, mv, j, Some(class));
    let primary = observations.first().map(|o| o.theme);
    let san = san_of(before, mv);
    let mover = before.turn();

    // With no detector fired the note still names the move and says plainly
    // what the category means, rather than inventing a theme.
    let detail = match observations.first() {
        Some(observation) => observation.detail.clone(),
        None => fallback_detail(class),
    };
    let what = format!("{} played {san}. {detail}", colour_name(mover));

    let engine_move = j
        .best_uci
        .as_deref()
        .and_then(|uci| crate::chess_core::parse_uci(before, uci));
    let engine_san = engine_move.map(|m| san_of(before, m));
    let engine = engine_san.map(|best_san| {
        if best_san == san {
            format!(
                "Stockfish's choice was {best_san} itself, the move played ({}).",
                describe_score(j.before, mover)
            )
        } else {
            format!(
                "Stockfish preferred {best_san} ({}).",
                describe_score(j.before, mover)
            )
        }
    });

    let before_text = describe_score(j.before, mover);
    let after_text = j
        .after
        .map(|s| describe_score(Some(flip_score(s)), mover))
        .unwrap_or_else(|| "unknown".into());
    let swing = format!(
        "The evaluation went from {before_text} to {after_text} for {}, a loss of {:.0}% of the expected score.",
        colour_name(mover),
        (loss * 100.0).max(0.0)
    );

    let sacrifice_note = if is_sacrifice(before, mv) && loss <= super::EXCELLENT_MAX {
        Some("The move leaves material en prise on purpose.")
    } else {
        None
    };
    let consequence = match sacrifice_note {
        Some(text) if class == Classification::Brilliant => text,
        _ => class.consequence(),
    };

    Some(Note {
        primary,
        observations,
        classification: class,
        what,
        engine,
        swing,
        consequence,
        loss_pct: (loss * 100.0).max(0.0),
    })
}

fn fallback_detail(class: Classification) -> String {
    match class {
        Classification::Brilliant => "The move gives up material for a decisive attack.".into(),
        Classification::Great => "Only this move kept the position from collapsing.".into(),
        Classification::Best => "The engine agrees this was the strongest move.".into(),
        Classification::Excellent => "The move keeps the position under control.".into(),
        Classification::Good => "The move is sound, though a stronger one existed.".into(),
        Classification::Book => "The move follows established opening theory.".into(),
        Classification::Inaccuracy => "The move lets a little of the advantage slip.".into(),
        Classification::Mistake => {
            "The move changes the character of the position for the worse.".into()
        }
        Classification::Miss => "A winning continuation was available and was not played.".into(),
        Classification::Blunder => "The move gives the opponent a decisive advantage.".into(),
    }
}

// ---- detectors -----------------------------------------------------------

fn mate_threat(after: &Chess) -> Option<String> {
    if after.is_checkmate() || after.is_stalemate() {
        return None;
    }
    let defender = after.turn();
    for mv in after.legal_moves() {
        let Ok(next) = after.clone().play(mv) else {
            continue;
        };
        if next.is_checkmate() {
            let san = san_of(after, mv);
            return Some(format!(
                "{} threatens {san}, which is mate.",
                colour_name(defender)
            ));
        }
    }
    None
}

fn hanging_piece(after: &Chess, mv: Move, mover: Color) -> Option<String> {
    let board = after.board();
    let occupied = board.occupied();
    let opp = !mover;
    let enemy_map = attack_map(board, opp);
    let mut candidates: Vec<(Square, Role)> = Vec::new();
    for sq in Square::ALL {
        let Some(piece) = board.piece_at(sq) else {
            continue;
        };
        if piece.color != mover || super::value(piece.role) < 3 {
            continue;
        }
        let defended =
            !(board.attacks_to(sq, mover, occupied) & !Bitboard::from_square(sq)).is_empty();
        if enemy_map.contains(sq) && !defended {
            candidates.push((sq, piece.role));
        }
    }
    if candidates.is_empty() {
        return None;
    }
    // The moved piece is the most relevant if it is one of them.
    let to = mv.to();
    candidates.sort_by_key(|(sq, _)| if *sq == to { 0 } else { 1 });
    let (sq, role) = candidates[0];
    let attacker = first_attacker(board, sq, opp);
    Some(match attacker {
        Some((asq, arole)) => format!(
            "{}'s {} on {sq} is attacked by the {} on {asq} and has no defender.",
            colour_name(mover),
            piece_name(role),
            piece_name(arole)
        ),
        None => format!(
            "{}'s {} on {sq} is under attack and has no defender.",
            colour_name(mover),
            piece_name(role)
        ),
    })
}

fn fork(after: &Chess, mv: Move, mover: Color) -> Option<String> {
    let board = after.board();
    let from_sq = mv.to();
    let piece = board.piece_at(from_sq)?;
    if piece.color != mover || super::value(piece.role) < 1 {
        return None;
    }
    let targets: Vec<(Square, Role)> = Square::ALL
        .into_iter()
        .filter_map(|sq| {
            let p = board.piece_at(sq)?;
            if p.color == mover {
                return None;
            }
            if p.role != Role::King && super::value(p.role) < 3 {
                return None;
            }
            board
                .attacks_from(from_sq)
                .contains(sq)
                .then_some((sq, p.role))
        })
        .collect();
    if targets.len() < 2 {
        return None;
    }
    let listed = targets
        .iter()
        .take(3)
        .map(|(sq, role)| format!("the {} on {sq}", piece_name(*role)))
        .collect::<Vec<_>>()
        .join(" and ");
    Some(format!(
        "{}'s {} on {from_sq} forks {listed}.",
        colour_name(mover),
        piece_name(piece.role)
    ))
}

fn pin(after: &Chess, mover: Color) -> Option<String> {
    let board = after.board();
    let occupied = board.occupied();
    for slider_sq in Square::ALL {
        let Some(slider) = board.piece_at(slider_sq) else {
            continue;
        };
        if slider.color != mover || !matches!(slider.role, Role::Bishop | Role::Rook | Role::Queen)
        {
            continue;
        }
        let rays = slider_rays(slider_sq, slider.role, occupied);
        for target in Square::ALL {
            if !rays.contains(target) {
                continue;
            }
            let Some(piece) = board.piece_at(target) else {
                continue;
            };
            if piece.color == mover || piece.role == Role::King {
                continue;
            }
            let without = occupied ^ Bitboard::from_square(target);
            let beyond = slider_rays(slider_sq, slider.role, without);
            for royal in Square::ALL {
                let Some(back) = board.piece_at(royal) else {
                    continue;
                };
                if back.color == mover || !beyond.contains(royal) {
                    continue;
                }
                if matches!(back.role, Role::King | Role::Queen) {
                    return Some(format!(
                        "The {} on {slider_sq} pins the {} on {target} to the {} on {royal}.",
                        piece_name(slider.role),
                        piece_name(piece.role),
                        piece_name(back.role)
                    ));
                }
            }
        }
    }
    None
}

fn skewer(after: &Chess, mover: Color) -> Option<String> {
    let board = after.board();
    let occupied = board.occupied();
    for slider_sq in Square::ALL {
        let Some(slider) = board.piece_at(slider_sq) else {
            continue;
        };
        if slider.color != mover || !matches!(slider.role, Role::Bishop | Role::Rook | Role::Queen)
        {
            continue;
        }
        let rays = slider_rays(slider_sq, slider.role, occupied);
        for royal in Square::ALL {
            if !rays.contains(royal) {
                continue;
            }
            let Some(front) = board.piece_at(royal) else {
                continue;
            };
            if front.color == mover || !matches!(front.role, Role::King | Role::Queen) {
                continue;
            }
            let beyond = slider_rays(
                slider_sq,
                slider.role,
                occupied ^ Bitboard::from_square(royal),
            );
            for back_sq in Square::ALL {
                if back_sq == royal || !beyond.contains(back_sq) {
                    continue;
                }
                let Some(back) = board.piece_at(back_sq) else {
                    continue;
                };
                if back.color != mover && super::value(back.role) >= 3 {
                    return Some(format!(
                        "The {} on {slider_sq} skewers the {} on {royal} and the {} behind it on {back_sq}.",
                        piece_name(slider.role),
                        piece_name(front.role),
                        piece_name(back.role)
                    ));
                }
            }
        }
    }
    None
}

fn discovered_attack(before: &Chess, after: &Chess, mv: Move, mover: Color) -> Option<String> {
    let board = after.board();
    let old = before.board();
    let occupied = board.occupied();
    let vacated = mv.from();
    for target in Square::ALL {
        let Some(piece) = board.piece_at(target) else {
            continue;
        };
        if piece.color == mover {
            continue;
        }
        if piece.role != Role::King && super::value(piece.role) < 3 {
            continue;
        }
        let now = board.attacks_to(target, mover, occupied);
        let then = old.attacks_to(target, mover, old.occupied());
        let mut fresh = now & !then;
        if let Some(sq) = vacated {
            fresh &= !Bitboard::from_square(sq);
        }
        if fresh.is_empty() {
            continue;
        }
        // Name the uncovered attacker, not the piece that moved.
        for sq in Square::ALL {
            if !fresh.contains(sq) {
                continue;
            }
            let Some(attacker) = board.piece_at(sq) else {
                continue;
            };
            if attacker.color == mover && sq != mv.to() {
                return Some(format!(
                    "Moving the {} uncovered the {} on {sq}, which now attacks the {} on {target}.",
                    piece_name(mv.role()),
                    piece_name(attacker.role),
                    piece_name(piece.role)
                ));
            }
        }
    }
    None
}

fn back_rank(after: &Chess, mover: Color) -> Option<String> {
    let board = after.board();
    let king_sq = board.king_of(mover)?;
    let home = match mover {
        Color::White => 0,
        Color::Black => 7,
    };
    if king_sq.rank() as u8 != home {
        return None;
    }
    let front = match mover {
        Color::White => 1,
        Color::Black => 6,
    };
    let file = king_sq.file() as i32;
    let mut pawns = 0;
    for delta in [-1, 0, 1] {
        let f = file + delta;
        if !(0..8).contains(&f) {
            continue;
        }
        let sq = Square::new((front as u32) * 8 + f as u32);
        if board
            .piece_at(sq)
            .is_some_and(|p| p.color == mover && p.role == Role::Pawn)
        {
            pawns += 1;
        }
    }
    if pawns < 3 {
        return None;
    }
    let enemy_slider = Square::ALL.into_iter().any(|sq| {
        board.piece_at(sq).is_some_and(|p| {
            p.color != mover
                && matches!(p.role, Role::Rook | Role::Queen)
                && !(rook_attacks(sq, board.occupied()) & Bitboard::from_square(king_sq)).is_empty()
        })
    });
    if !enemy_slider {
        return None;
    }
    Some(format!(
        "{}'s king on {king_sq} has no escape on the back rank: all three shelter pawns are still in front of it.",
        colour_name(mover)
    ))
}

fn trapped_piece(after: &Chess, mover: Color) -> Option<String> {
    let board = after.board();
    let enemy_map = attack_map(board, !mover);
    let occupied = board.occupied();
    for sq in Square::ALL {
        let Some(piece) = board.piece_at(sq) else {
            continue;
        };
        if piece.color != mover || super::value(piece.role) < 3 {
            continue;
        }
        let attacked = enemy_map.contains(sq);
        if !attacked {
            continue;
        }
        let mut safe = board.attacks_from(sq) & !board.by_color(mover) & !enemy_map;
        // Sliding attacks stop at the first blocker; anything beyond is not
        // reachable right now, so it is not a safe square either.
        safe &= ray_reach(sq, piece.role, occupied);
        if safe.is_empty() {
            return Some(format!(
                "{}'s {} on {sq} is attacked and has no safe square.",
                colour_name(mover),
                piece_name(piece.role)
            ));
        }
    }
    None
}

fn weak_king(after: &Chess, mover: Color) -> Option<String> {
    let board = after.board();
    let king_sq = board.king_of(mover)?;
    let enemies = Square::ALL
        .into_iter()
        .filter(|sq| {
            board
                .piece_at(*sq)
                .is_some_and(|p| p.color != mover && matches!(p.role, Role::Queen | Role::Rook))
        })
        .count();
    if enemies == 0 {
        return None;
    }
    let direction: i32 = match mover {
        Color::White => 1,
        Color::Black => -1,
    };
    let file = king_sq.file() as i32;
    let rank = king_sq.rank() as i32;
    let mut shield = 0;
    for delta in [-1, 0, 1] {
        let f = file + delta;
        let r = rank + direction;
        if !(0..8).contains(&f) || !(0..8).contains(&r) {
            continue;
        }
        let sq = Square::new((r as u32) * 8 + f as u32);
        if board
            .piece_at(sq)
            .is_some_and(|p| p.color == mover && p.role == Role::Pawn)
        {
            shield += 1;
        }
    }
    if shield >= 2 {
        return None;
    }
    Some(format!(
        "{}'s king on {king_sq} has only {shield} pawn(s) shielding it while {} still has heavy pieces.",
        colour_name(mover),
        colour_name(!mover)
    ))
}

fn pawn_structure(after: &Chess, mover: Color) -> Option<Observation> {
    let board = after.board();
    let own_pawns: Vec<Square> = Square::ALL
        .into_iter()
        .filter(|sq| {
            board
                .piece_at(*sq)
                .is_some_and(|p| p.color == mover && p.role == Role::Pawn)
        })
        .collect();
    if own_pawns.is_empty() {
        return None;
    }
    let mut files = [0u8; 8];
    for sq in &own_pawns {
        files[sq.file() as usize] += 1;
    }
    for (file, count) in files.iter().enumerate() {
        if *count >= 2 {
            let name = (b'a' + file as u8) as char;
            return Some(Observation {
                theme: Theme::DoubledPawns,
                detail: format!(
                    "{} has doubled pawns on the {name}-file, which cannot defend each other.",
                    colour_name(mover)
                ),
            });
        }
    }
    for sq in &own_pawns {
        let file = sq.file() as i32;
        let isolated = !own_pawns.iter().any(|other| {
            let f = other.file() as i32;
            f != file && (f - file).abs() == 1
        });
        if isolated {
            return Some(Observation {
                theme: Theme::IsolatedPawn,
                detail: format!(
                    "{}'s pawn on {sq} is isolated: no friendly pawn can ever defend it.",
                    colour_name(mover)
                ),
            });
        }
    }
    let passed = own_pawns.iter().find(|sq| is_passed(board, mover, **sq));
    if let Some(sq) = passed {
        return Some(Observation {
            theme: Theme::PassedPawn,
            detail: format!(
                "{}'s pawn on {sq} is passed: no enemy pawn stands in front of it on its file or the files beside it.",
                colour_name(mover)
            ),
        });
    }
    None
}

/// A bishop whose own pawns stand on the squares it needs.
///
/// Only judged once the pawn structure has settled: in the opening every
/// bishop has four of its own pawns on its colour, which says nothing.
fn bad_bishop(after: &Chess, mover: Color, ply: usize) -> Option<String> {
    if ply < 16 {
        return None;
    }
    let board = after.board();
    for sq in Square::ALL {
        let Some(piece) = board.piece_at(sq) else {
            continue;
        };
        if piece.color != mover || piece.role != Role::Bishop {
            continue;
        }
        let square_colour = (sq.file() as u8 + sq.rank() as u8) % 2;
        let blocked = board
            .by_role(Role::Pawn)
            .into_iter()
            .filter(|p| {
                board.piece_at(*p).is_some_and(|pp| pp.color == mover)
                    && (p.file() as u8 + p.rank() as u8) % 2 == square_colour
            })
            .count();
        if blocked >= 4 {
            return Some(format!(
                "{}'s bishop on {sq} is bad: {blocked} of its own pawns stand on the squares it controls.",
                colour_name(mover)
            ));
        }
    }
    None
}

fn open_file(after: &Chess, mover: Color) -> Option<String> {
    let board = after.board();
    for sq in Square::ALL {
        let Some(piece) = board.piece_at(sq) else {
            continue;
        };
        if piece.color != mover || !matches!(piece.role, Role::Rook | Role::Queen) {
            continue;
        }
        let file = sq.file();
        let blocked = Square::ALL.into_iter().any(|other| {
            board
                .piece_at(other)
                .is_some_and(|p| p.role == Role::Pawn && other.file() == file)
        });
        if !blocked {
            return Some(format!(
                "{}'s {} on {sq} controls an open file.",
                colour_name(mover),
                piece_name(piece.role)
            ));
        }
    }
    None
}

fn development_lead(after: &Chess, mover: Color, j: &Judgement) -> Option<String> {
    // Development only means something while theory is still being played.
    if j.ply >= super::THEORY_MAX_PLY {
        return None;
    }
    let board = after.board();
    let home_rank = |c: Color| match c {
        Color::White => 0u8,
        Color::Black => 7u8,
    };
    let developed = |c: Color| {
        let home = home_rank(c);
        Square::ALL
            .into_iter()
            .filter(|sq| {
                board.piece_at(*sq).is_some_and(|p| {
                    p.color == c
                        && matches!(p.role, Role::Knight | Role::Bishop)
                        && sq.rank() as u8 != home
                })
            })
            .count()
    };
    let ours = developed(mover);
    let theirs = developed(!mover);
    if ours < theirs + 2 {
        return None;
    }
    Some(format!(
        "{} has developed {ours} minor pieces to {}'s {theirs}, a lead in the opening.",
        colour_name(mover),
        colour_name(!mover)
    ))
}

/// A plain label for the mover's pawn structure.
fn pawn_structure_label(after: &Chess, mover: Color) -> Option<String> {
    let board = after.board();
    let own: Vec<Square> = Square::ALL
        .into_iter()
        .filter(|sq| {
            board
                .piece_at(*sq)
                .is_some_and(|p| p.color == mover && p.role == Role::Pawn)
        })
        .collect();
    if own.is_empty() {
        return None;
    }
    let mut files = [0u8; 8];
    for sq in &own {
        files[sq.file() as usize] += 1;
    }
    let doubled = files.iter().filter(|c| **c >= 2).count();
    let isolated = own
        .iter()
        .filter(|sq| {
            let file = sq.file() as i32;
            !own.iter().any(|o| {
                let f = o.file() as i32;
                f != file && (f - file).abs() == 1
            })
        })
        .count();
    let passed = own
        .iter()
        .filter(|sq| is_passed(board, mover, **sq))
        .count();
    let label = if doubled > 0 {
        "doubled pawns"
    } else if isolated > 0 {
        "isolated pawns"
    } else if passed > 0 {
        "passed pawn"
    } else {
        "balanced pawns"
    };
    Some(format!(
        "Pawn structure: {label} for {}, with {} pawn(s) on the board.",
        colour_name(mover),
        own.len()
    ))
}

/// What protects the mover's king right now.
fn king_safety_note(after: &Chess, mover: Color) -> Option<String> {
    let board = after.board();
    let king_sq = board.king_of(mover)?;
    let direction: i32 = match mover {
        Color::White => 1,
        Color::Black => -1,
    };
    let file = king_sq.file() as i32;
    let rank = king_sq.rank() as i32;
    let mut shield = 0;
    for delta in [-1, 0, 1] {
        let f = file + delta;
        let r = rank + direction;
        if !(0..8).contains(&f) || !(0..8).contains(&r) {
            continue;
        }
        let sq = Square::new((r as u32) * 8 + f as u32);
        if board
            .piece_at(sq)
            .is_some_and(|p| p.color == mover && p.role == Role::Pawn)
        {
            shield += 1;
        }
    }
    let attackers = Square::ALL
        .into_iter()
        .filter(|sq| {
            board.piece_at(*sq).is_some_and(|p| {
                p.color != mover
                    && matches!(p.role, Role::Queen | Role::Rook | Role::Bishop)
                    && board.attacks_from(*sq).contains(king_sq)
            })
        })
        .count();
    let status = if attackers > 0 {
        format!("is attacked by {attackers} piece(s)")
    } else {
        "is not attacked".to_string()
    };
    Some(format!(
        "King safety: {}'s king on {king_sq} has {shield} pawn(s) in front of it and {status}.",
        colour_name(mover)
    ))
}

/// How many pieces the mover has out and how much they can move.
fn piece_activity_note(after: &Chess, mover: Color) -> Option<String> {
    let board = after.board();
    let home = match mover {
        Color::White => 0u8,
        Color::Black => 7u8,
    };
    let minors_out = Square::ALL
        .into_iter()
        .filter(|sq| {
            board.piece_at(*sq).is_some_and(|p| {
                p.color == mover
                    && matches!(p.role, Role::Knight | Role::Bishop)
                    && sq.rank() as u8 != home
            })
        })
        .count();
    let mobile: usize = Square::ALL
        .into_iter()
        .filter(|sq| {
            board
                .piece_at(*sq)
                .is_some_and(|p| p.color == mover && !matches!(p.role, Role::King | Role::Pawn))
        })
        .map(|sq| board.attacks_from(sq).count())
        .sum();
    let moves = after.legal_moves().len();
    Some(format!(
        "Piece activity: {} has {minors_out} minor piece(s) developed, {mobile} piece square(s) controlled and {moves} legal move(s).",
        colour_name(mover)
    ))
}

/// Win share a move must change before a generated note is written. The same
/// 15 percent boundary the spec uses for lesson and model game moves.
pub const NOTE_WIN_CHANGE: f64 = 0.15;

/// A short plain comment for a move whose evaluation drops by more than 15
/// percent of the expected score. It names the idea that went wrong and the
/// move the engine preferred, and returns `None` when the move was sound
/// enough not to need a note.
pub fn generated_comment(
    before: &Chess,
    mv: Move,
    j: &Judgement,
    class: Classification,
) -> Option<String> {
    let loss = j.loss()?;
    if loss <= NOTE_WIN_CHANGE {
        return None;
    }
    let full = note(before, mv, j, class)?;
    let san = san_of(before, mv);
    let best = j
        .best_uci
        .as_deref()
        .and_then(|uci| crate::chess_core::parse_uci(before, uci))
        .map(|m| san_of(before, m));
    let idea = full
        .observations
        .iter()
        .find(|o| {
            !matches!(
                o.theme,
                Theme::PawnStructure | Theme::KingSafety | Theme::PieceActivity
            )
        })
        .or_else(|| full.observations.first());
    let detail = idea
        .map(|o| o.detail.clone())
        .unwrap_or_else(|| fallback_detail(class));
    let best_line = match best {
        Some(best) if best != san => format!(" The engine preferred {best}."),
        _ => String::new(),
    };
    Some(format!("{san}: {detail}{best_line}"))
}

// ---- helpers -------------------------------------------------------------

fn attack_map(board: &Board, by: Color) -> Bitboard {
    let mut map = Bitboard(0);
    for sq in Square::ALL {
        if board.piece_at(sq).is_some_and(|p| p.color == by) {
            map |= board.attacks_from(sq);
        }
    }
    map
}

fn first_attacker(board: &Board, target: Square, by: Color) -> Option<(Square, Role)> {
    Square::ALL.into_iter().find_map(|sq| {
        if !board.attacks_to(target, by, board.occupied()).contains(sq) {
            return None;
        }
        board
            .piece_at(sq)
            .filter(|p| p.color == by)
            .map(|p| (sq, p.role))
    })
}

fn slider_rays(sq: Square, role: Role, occupied: Bitboard) -> Bitboard {
    match role {
        Role::Bishop => bishop_attacks(sq, occupied),
        Role::Rook => rook_attacks(sq, occupied),
        Role::Queen => bishop_attacks(sq, occupied) | rook_attacks(sq, occupied),
        _ => Bitboard(0),
    }
}

fn ray_reach(sq: Square, role: Role, occupied: Bitboard) -> Bitboard {
    match role {
        Role::Knight | Role::King => Bitboard(0),
        _ => slider_rays(sq, role, occupied),
    }
}

fn is_passed(board: &Board, colour: Color, sq: Square) -> bool {
    let file = sq.file() as i32;
    let rank = sq.rank() as i32;
    for other in Square::ALL {
        let Some(p) = board.piece_at(other) else {
            continue;
        };
        if p.role != Role::Pawn || p.color == colour {
            continue;
        }
        if (other.file() as i32 - file).abs() > 1 {
            continue;
        }
        let ahead = match colour {
            Color::White => other.rank() as i32 > rank,
            Color::Black => (other.rank() as i32) < rank,
        };
        if ahead {
            return false;
        }
    }
    true
}

fn piece_name(role: Role) -> &'static str {
    match role {
        Role::Pawn => "pawn",
        Role::Knight => "knight",
        Role::Bishop => "bishop",
        Role::Rook => "rook",
        Role::Queen => "queen",
        Role::King => "king",
    }
}

pub fn san_of(position: &Chess, mv: Move) -> String {
    shakmaty::san::San::from_move(position, mv).to_string()
}

/// Turn a score from the opponent's point of view into the mover's.
fn flip_score(score: Score) -> Score {
    match score {
        Score::Cp(cp) => Score::Cp(-cp),
        Score::Mate(n) => Score::Mate(-n),
    }
}

/// "advantage of +1.20" style text. The score must already be from `mover`'s
/// point of view; the caller converts the opponent-to-move score first.
fn describe_score(score: Option<Score>, mover: Color) -> String {
    let Some(score) = score else {
        return "an unknown evaluation".into();
    };
    match score {
        Score::Mate(n) if n > 0 => format!("a forced mate in {n} for {}", colour_name(mover)),
        Score::Mate(0) => format!("{} is checkmated", colour_name(mover)),
        Score::Mate(n) => format!("{} is mated in {}", colour_name(mover), n.unsigned_abs()),
        Score::Cp(cp) => {
            let pawns = cp as f64 / 100.0;
            format!("{pawns:+.2} for {}", colour_name(mover))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::{Line, expectation};

    fn chess(fen: &str) -> Chess {
        use shakmaty::fen::Fen;
        let fen: Fen = fen.parse().expect("valid test FEN");
        fen.into_position(shakmaty::CastlingMode::Standard)
            .expect("legal test position")
    }

    fn play(pos: &Chess, uci: &str) -> Move {
        crate::chess_core::parse_uci(pos, uci).expect("legal test move")
    }

    fn judgement(before: Chess, mv: Move) -> Judgement {
        let after = before.clone().play(mv).unwrap();
        let before_cp = 0;
        let _ = after;
        Judgement {
            played_uci: crate::chess_core::move_to_uci(mv),
            best_uci: Some(crate::chess_core::move_to_uci(mv)),
            alternatives: vec![
                Line {
                    uci: String::new(),
                    score: Score::Cp(before_cp),
                    pv: Vec::new(),
                },
                Line {
                    uci: String::new(),
                    score: Score::Cp(before_cp - 60),
                    pv: Vec::new(),
                },
            ],
            before: Some(Score::Cp(before_cp)),
            after: Some(Score::Cp(0)),
            in_book: false,
            sacrifice: false,
            legal_moves: 20,
            is_recapture: false,
            capture_excluded: crate::review::captures_equal_or_lesser(mv),
            prev_loss: None,
            time_pressure: false,
            ply: 8,
        }
    }

    #[test]
    fn every_theme_has_a_distinct_label() {
        let mut labels = std::collections::HashSet::new();
        for theme in Theme::ALL {
            assert!(labels.insert(theme.label()));
        }
    }

    #[test]
    fn a_fork_is_detected_after_a_knight_move() {
        // A knight from d5 to c7 forks the king on e8 and the rook on a8.
        let pos = chess("r3k3/8/8/3N4/8/8/8/4K3 w - - 0 1");
        let mv = play(&pos, "d5c7");
        let j = judgement(pos.clone(), mv);
        let obs = detect(&pos, mv, &j, Some(Classification::Best));
        assert!(
            obs.iter().any(|o| o.theme == Theme::Fork),
            "themes: {:?}",
            obs.iter().map(|o| o.theme).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_hanging_knight_is_reported() {
        // White plays Nf2, where the bishop on b6 takes it for free.
        let pos = chess("4k3/8/1b6/8/6N1/8/8/K7 w - - 0 1");
        let mv = play(&pos, "g4f2");
        let j = judgement(pos.clone(), mv);
        let obs = detect(&pos, mv, &j, Some(Classification::Mistake));
        assert!(
            obs.iter().any(|o| o.theme == Theme::HangingPiece),
            "themes: {:?}",
            obs.iter().map(|o| o.theme).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_note_states_move_theme_engine_swing_and_consequence() {
        let pos = chess("4k3/8/1b6/8/6N1/8/8/K7 w - - 0 1");
        let mv = play(&pos, "g4f2");
        let mut j = judgement(pos.clone(), mv);
        j.before = Some(Score::Cp(40));
        j.after = Some(Score::Cp(350));
        let note = note(&pos, mv, &j, Classification::Blunder).expect("note");
        assert!(note.what.contains("N"));
        assert!(note.engine.as_deref().unwrap_or("").contains("Stockfish"));
        assert!(note.swing.contains("+0.40"));
        assert!(!note.consequence.is_empty());
    }

    #[test]
    fn a_lost_position_is_described_from_the_movers_side() {
        // Black to move; a score of +200 for Black should read as Black's +2.
        assert!(describe_score(Some(Score::Cp(200)), Color::Black).contains("+2.00"));
        assert!(describe_score(Some(Score::Cp(-200)), Color::White).contains("-2.00"));
        assert!(describe_score(Some(Score::Mate(3)), Color::Black).contains("mate in 3"));
    }

    #[test]
    fn a_passed_pawn_is_recognised() {
        let pos = chess("4k3/8/8/8/8/8/3PP3/4K3 w - - 0 1");
        let mv = play(&pos, "e2e4");
        let j = judgement(pos.clone(), mv);
        let obs = detect(&pos, mv, &j, Some(Classification::Best));
        assert!(
            obs.iter().any(|o| o.theme == Theme::PassedPawn),
            "themes: {:?}",
            obs.iter().map(|o| o.theme).collect::<Vec<_>>()
        );
    }

    #[test]
    fn expectation_moves_used_by_the_swing_text_are_the_shared_ones() {
        // Guard against the commentary drifting from the shared maths.
        assert!((expectation(0) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn generated_note_fires_above_fifteen_percent_win_change() {
        // Position built by replaying SAN: 1. e4 e5 2. Nf3 Nc6 3. Bc4 Nd4,
        // then White takes the knight's offer wrongly with Nxe5?? allowing
        // the fork idea to show in the note.
        let mut game = crate::chess_core::Game::new();
        for san in ["e4", "e5", "Nf3", "Nc6", "Bc4", "Nd4"] {
            let parsed = shakmaty::san::SanPlus::from_ascii(san.as_bytes()).unwrap();
            let mv = parsed.san.to_move(game.position()).unwrap();
            game.play(mv).unwrap();
        }
        let before = game.position().clone();
        let parsed = shakmaty::san::SanPlus::from_ascii(b"Nxe5").unwrap();
        let mv = parsed.san.to_move(&before).unwrap();
        let mut j = judgement(before.clone(), mv);
        j.before = Some(Score::Cp(20));
        j.after = Some(Score::Cp(400));
        j.best_uci = Some("b1c3".into());
        let class = Classification::Blunder;
        // A quiet move with almost no loss produces no note.
        let mut small = j.clone();
        small.before = Some(Score::Cp(20));
        small.after = Some(Score::Cp(40));
        assert!(generated_comment(&before, mv, &small, Classification::Good).is_none());
        let text = generated_comment(&before, mv, &j, class).expect("note");
        assert!(text.contains("Nxe5"), "{text}");
        assert!(text.contains("preferred"), "{text}");
        assert!(text.ends_with('.'), "{text}");
    }

    #[test]
    fn pawn_structure_king_safety_and_activity_notes_fire_from_replayed_san() {
        // Replay 1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. d3 d6 5. O-O Nf6.
        let mut game = crate::chess_core::Game::new();
        for san in [
            "e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5", "d3", "d6", "O-O", "Nf6",
        ] {
            let parsed = shakmaty::san::SanPlus::from_ascii(san.as_bytes()).unwrap();
            let mv = parsed.san.to_move(game.position()).unwrap();
            game.play(mv).unwrap();
        }
        let before = game.position().clone();
        let parsed = shakmaty::san::SanPlus::from_ascii(b"Nc3").unwrap();
        let mv = parsed.san.to_move(&before).unwrap();
        let j = judgement(before.clone(), mv);
        let obs = detect(&before, mv, &j, Some(Classification::Best));
        let themes: Vec<Theme> = obs.iter().map(|o| o.theme).collect();
        assert!(themes.contains(&Theme::PawnStructure), "{themes:?}");
        assert!(themes.contains(&Theme::KingSafety), "{themes:?}");
        assert!(themes.contains(&Theme::PieceActivity), "{themes:?}");
        let pawn = obs
            .iter()
            .find(|o| o.theme == Theme::PawnStructure)
            .unwrap();
        assert!(
            pawn.detail.starts_with("Pawn structure:"),
            "{}",
            pawn.detail
        );
        let king = obs.iter().find(|o| o.theme == Theme::KingSafety).unwrap();
        assert!(king.detail.contains("pawn(s) in front"), "{}", king.detail);
        let activity = obs
            .iter()
            .find(|o| o.theme == Theme::PieceActivity)
            .unwrap();
        assert!(
            activity.detail.contains("minor piece(s) developed"),
            "{}",
            activity.detail
        );
    }

    #[test]
    fn theory_depth_constant_is_shared() {
        assert_eq!(crate::review::THEORY_MAX_PLY, 24);
    }

    #[test]
    fn every_theme_key_round_trips_and_unknown_keys_are_ignored() {
        let mut seen = std::collections::HashSet::new();
        for theme in Theme::ALL {
            let key = theme.key();
            assert!(seen.insert(key), "duplicate theme key {key}");
            assert_eq!(Theme::from_key(key), Some(theme));
        }
        assert_eq!(Theme::from_key("hanging_piece"), Some(Theme::HangingPiece));
        assert_eq!(Theme::from_key("not_a_theme"), None);
        assert_eq!(Theme::from_key(""), None);
    }
}
