//! F44 middle-game curriculum.
//!
//! Fifteen original lessons cover nine pawn structures and six strategic
//! plans. Each lesson body lives in `content/middlegame/` and is compiled into
//! a Step 10 [`Course`]. Read lessons show an annotated model line; Find the
//! plan lessons ask the learner to pick a plan, show the model continuation
//! and let the Lesson Player score the resulting position with the engine.
//! Each lesson also links to a matching puzzle theme and opening line.

use crate::chess_core::Game;
use crate::data::Db;
use crate::learn::course::{Course, Lesson, LessonKind, LessonMove, QuizItem};

/// Stable course id for the bundled middle-game curriculum.
pub const MIDDLEGAME_COURSE_ID: &str = "chesstle-middlegame";
/// Word limit for a lesson explanation.
#[cfg(test)]
pub const LESSON_WORD_LIMIT: usize = 200;

/// One lesson definition. Move lists are SAN from the standard start (Read)
/// or from the position after `prefix` (Find the plan).
pub struct MiddlegameSpec {
    pub slug: &'static str,
    pub title: &'static str,
    pub kind: LessonKind,
    pub prefix: &'static [&'static str],
    pub moves: &'static [(&'static str, &'static str)],
    pub choices: &'static [&'static str],
    pub answer: usize,
    pub hint: &'static str,
    pub opening: &'static str,
    pub puzzle_theme: &'static str,
}

/// The shipped content bodies, keyed by lesson slug.
pub const LESSON_FILES: [(&str, &str); 15] = [
    (
        "pawn-structure-basics",
        include_str!("../../content/middlegame/pawn-structure-basics.md"),
    ),
    (
        "isolated-queens-pawn",
        include_str!("../../content/middlegame/isolated-queens-pawn.md"),
    ),
    (
        "carlsbad",
        include_str!("../../content/middlegame/carlsbad.md"),
    ),
    (
        "maroczy-bind",
        include_str!("../../content/middlegame/maroczy-bind.md"),
    ),
    (
        "hedgehog",
        include_str!("../../content/middlegame/hedgehog.md"),
    ),
    (
        "french-chain",
        include_str!("../../content/middlegame/french-chain.md"),
    ),
    (
        "caro-kann-structure",
        include_str!("../../content/middlegame/caro-kann-structure.md"),
    ),
    (
        "sicilian-structures",
        include_str!("../../content/middlegame/sicilian-structures.md"),
    ),
    (
        "kings-indian-structures",
        include_str!("../../content/middlegame/kings-indian-structures.md"),
    ),
    (
        "stonewall",
        include_str!("../../content/middlegame/stonewall.md"),
    ),
    (
        "choosing-a-plan",
        include_str!("../../content/middlegame/choosing-a-plan.md"),
    ),
    (
        "piece-activity",
        include_str!("../../content/middlegame/piece-activity.md"),
    ),
    (
        "king-safety",
        include_str!("../../content/middlegame/king-safety.md"),
    ),
    (
        "prophylaxis",
        include_str!("../../content/middlegame/prophylaxis.md"),
    ),
    (
        "pawn-breaks",
        include_str!("../../content/middlegame/pawn-breaks.md"),
    ),
];

/// The lesson definitions in display order.
pub const SPECS: [MiddlegameSpec; 15] = [
    MiddlegameSpec {
        slug: "pawn-structure-basics",
        title: "Reading a pawn structure",
        kind: LessonKind::Read,
        prefix: &[],
        moves: &[
            ("d4", "White occupies the centre."),
            ("d5", "Black mirrors to keep the structure balanced."),
            ("c4", "White challenges the d5 pawn."),
            ("e6", "Black supports d5 and keeps a solid chain."),
            ("Nc3", "White develops toward the centre."),
            ("Nf6", "Black develops and attacks e4."),
            ("cxd5", "White exchanges to fix the pawn structure."),
            ("exd5", "Black recaptures with a pawn on d5."),
            ("Bg5", "White pressures the knight and the d5 pawn."),
            ("Be7", "Black breaks the pin and prepares to castle."),
        ],
        choices: &[],
        answer: 0,
        hint: "",
        opening: "Queen's Pawn Game",
        puzzle_theme: "quiet_move",
    },
    MiddlegameSpec {
        slug: "isolated-queens-pawn",
        title: "Isolated queen's pawn",
        kind: LessonKind::Read,
        prefix: &[],
        moves: &[
            ("d4", "White takes the centre."),
            ("d5", "Black answers symmetrically."),
            ("c4", "White offers the Queen's Gambit."),
            ("dxc4", "Black accepts and releases the centre."),
            ("e3", "White prepares to regain the pawn with activity."),
            ("e6", "Black builds a solid setup."),
            ("Bxc4", "White recaptures and eyes f7."),
            ("Nf6", "Black develops with tempo on e4."),
            ("Nf3", "White protects e5 and prepares to castle."),
            ("c5", "Black challenges the centre."),
            ("O-O", "White gets the king safe before opening lines."),
            ("a6", "Black prevents intrusions on b5."),
            ("Qe2", "White places the queen on a flexible square."),
            ("cxd4", "Black exchanges to leave an isolated pawn on d4."),
            ("exd4", "White accepts the isolated pawn and active pieces."),
        ],
        choices: &[],
        answer: 0,
        hint: "",
        opening: "Queen's Gambit Accepted",
        puzzle_theme: "sacrifice",
    },
    MiddlegameSpec {
        slug: "carlsbad",
        title: "The Carlsbad structure",
        kind: LessonKind::Read,
        prefix: &[],
        moves: &[
            ("d4", "White occupies the centre."),
            ("d5", "Black stakes a claim in the centre."),
            ("c4", "The Queen's Gambit begins."),
            ("e6", "Black supports the centre."),
            ("Nc3", "White develops the knight."),
            ("Nf6", "Black develops and attacks e4."),
            (
                "cxd5",
                "White releases the tension and fixes the structure.",
            ),
            ("exd5", "Black recaptures, creating the Carlsbad pawns."),
            ("Bg5", "White develops with pressure on d5."),
            ("Be7", "Black breaks the pin and prepares to castle."),
            ("e3", "White supports d4 and opens the bishop."),
            ("O-O", "Black gets the king safe."),
            ("Bd3", "White aims at h7 and prepares the minority attack."),
            ("Nbd7", "Black develops the queenside knight."),
            ("Nf3", "White completes development."),
            (
                "c6",
                "Black creates a target on c6 for the minority attack.",
            ),
            ("O-O", "White castles and prepares b4."),
            ("Re8", "Black places the rook on the e-file."),
            ("Qc2", "White connects the rooks and prepares Rab1."),
        ],
        choices: &[],
        answer: 0,
        hint: "",
        opening: "Queen's Gambit Declined",
        puzzle_theme: "pin",
    },
    MiddlegameSpec {
        slug: "maroczy-bind",
        title: "The Maroczy bind",
        kind: LessonKind::FindPlan,
        prefix: &[
            "e4", "c5", "Nf3", "Nc6", "d4", "cxd4", "Nxd4", "g6", "c4", "Bg7", "Be3", "Nf6", "Nc3",
            "O-O", "Be2", "d6", "O-O",
        ],
        moves: &[
            (
                "Bd7",
                "Black develops the bishop and keeps the breaks flexible.",
            ),
            ("Qd2", "White improves the queen and connects the rooks."),
            ("Nxd4", "Black trades a pair of knights to ease the cramp."),
            ("Bxd4", "White recaptures and keeps the bind."),
            (
                "Bc6",
                "Black places the bishop on the long diagonal to pressure e4.",
            ),
        ],
        choices: &[
            "Expand on the queenside with b4 and b5 while improving every piece",
            "Push d4 at once to open the centre",
            "Launch h4 and g4 before finishing development",
        ],
        answer: 0,
        hint: "You have more space, so improve first and only then expand.",
        opening: "Sicilian Defense",
        puzzle_theme: "quiet_move",
    },
    MiddlegameSpec {
        slug: "hedgehog",
        title: "The hedgehog setup",
        kind: LessonKind::FindPlan,
        prefix: &[
            "e4", "c5", "Nf3", "e6", "d4", "cxd4", "Nxd4", "a6", "Nc3", "Qc7", "Be2", "b6", "O-O",
            "Bb7", "Be3", "d6", "f4", "Nf6", "Bf3", "Be7",
        ],
        moves: &[
            (
                "Qd2",
                "White improves the queen without weakening the position.",
            ),
            ("Nbd7", "Black finishes development in the hedgehog spirit."),
            ("Rad1", "White doubles the rooks and waits."),
            ("O-O", "Black gets the king safe before choosing a break."),
        ],
        choices: &[
            "Keep the flexible setup, develop every piece and wait for a good pawn break",
            "Push d5 immediately to free the position",
            "Trade queens with Qd8 and accept a passive ending at once",
        ],
        answer: 0,
        hint: "Space is useful only when the pieces are coordinated.",
        opening: "Sicilian Defense",
        puzzle_theme: "trapped_piece",
    },
    MiddlegameSpec {
        slug: "french-chain",
        title: "The French Advance chain",
        kind: LessonKind::Read,
        prefix: &[],
        moves: &[
            ("e4", "White takes the centre."),
            ("e6", "Black prepares a solid chain."),
            ("d4", "White builds a broad centre."),
            ("d5", "Black challenges the base."),
            ("e5", "White fixes the pawn chain."),
            ("c5", "Black attacks the base of the chain on d4."),
            ("c3", "White supports d4 and keeps the chain intact."),
            ("Nc6", "Black develops and adds pressure to d4."),
            ("Nf3", "White defends d4 with a piece."),
            ("Qb6", "Black takes aim at b2 and d4."),
            ("Bd3", "White protects the kingside and prepares to castle."),
            ("cxd4", "Black exchanges to relieve the space deficit."),
            ("cxd4", "White recaptures and keeps the chain."),
            ("Bd7", "Black develops the bishop before castling."),
            ("O-O", "White gets the king safe and prepares f4."),
        ],
        choices: &[],
        answer: 0,
        hint: "",
        opening: "French Defense: Advance Variation",
        puzzle_theme: "sacrifice",
    },
    MiddlegameSpec {
        slug: "caro-kann-structure",
        title: "The Caro-Kann Advance structure",
        kind: LessonKind::Read,
        prefix: &[],
        moves: &[
            ("e4", "White takes the centre."),
            ("c6", "Black prepares d5 with solid support."),
            ("d4", "White builds a broad centre."),
            ("d5", "Black challenges the centre."),
            ("e5", "White fixes the chain and gains space."),
            ("Bf5", "Black develops the light bishop outside the chain."),
            ("Nf3", "White develops and supports e5."),
            ("e6", "Black supports d5 and prepares to develop."),
            ("c3", "White reinforces the centre."),
            ("Ne7", "Black develops the knight toward f5 or c6."),
            ("Be2", "White prepares to castle and covers the centre."),
            ("h6", "Black gives the bishop a retreat square on h7."),
            ("O-O", "White gets the king safe."),
            (
                "Nd7",
                "Black completes development before choosing a break.",
            ),
        ],
        choices: &[],
        answer: 0,
        hint: "",
        opening: "Caro-Kann Defense: Advance Variation",
        puzzle_theme: "skewer",
    },
    MiddlegameSpec {
        slug: "sicilian-structures",
        title: "Najdorf English Attack structures",
        kind: LessonKind::FindPlan,
        prefix: &[
            "e4", "c5", "Nf3", "d6", "d4", "cxd4", "Nxd4", "Nf6", "Nc3", "a6", "Be3", "e5", "Nb3",
            "Be6",
        ],
        moves: &[
            ("f3", "White prepares a broad centre and a kingside storm."),
            ("Be7", "Black develops and prepares to castle."),
            ("Qd2", "White connects the rooks and eyes Bh6."),
            ("O-O", "Black gets the king safe before the pawns move."),
        ],
        choices: &[
            "Finish development with f3 and Qd2, then attack with g4 and O-O-O",
            "Trade queens early with Qf3 and simplify into an endgame",
            "Lock the queenside with c5 before moving the kingside pawns",
        ],
        answer: 0,
        hint: "The centre is closed enough for a kingside pawn storm.",
        opening: "Sicilian Defense: Najdorf Variation",
        puzzle_theme: "discovered_attack",
    },
    MiddlegameSpec {
        slug: "kings-indian-structures",
        title: "King's Indian structures",
        kind: LessonKind::FindPlan,
        prefix: &[
            "d4", "Nf6", "c4", "g6", "Nc3", "Bg7", "e4", "d6", "Nf3", "O-O", "Be2", "e5", "O-O",
        ],
        moves: &[
            ("Nc6", "Black develops and pressures the centre."),
            ("d5", "White closes the centre and gains queenside space."),
            ("Ne7", "Black reroutes the knight and prepares f5."),
        ],
        choices: &[
            "Play Nc6 and Ne7, then strike with f5 on the kingside",
            "Trade on d4 and accept a passive position without play",
            "Push c6 immediately to open the c-file for the rook",
        ],
        answer: 0,
        hint: "When the centre is closed, attack on the side where you have more space.",
        opening: "King's Indian Defense",
        puzzle_theme: "hanging_piece",
    },
    MiddlegameSpec {
        slug: "stonewall",
        title: "The Stonewall Dutch",
        kind: LessonKind::Read,
        prefix: &[],
        moves: &[
            ("d4", "White occupies the centre."),
            ("f5", "Black commits to the Dutch setup."),
            ("g3", "White prepares a fianchetto to meet the Dutch."),
            ("Nf6", "Black develops and eyes e4."),
            ("Bg2", "White places the bishop on the long diagonal."),
            ("e6", "Black builds the Stonewall wall."),
            ("Nf3", "White develops and supports the centre."),
            ("d5", "Black fixes the central pawn."),
            ("O-O", "White gets the king safe."),
            ("Bd6", "Black aims the bishop at h2."),
            ("c4", "White challenges the d5 pawn."),
            ("c6", "Black supports d5 and keeps the wall."),
            ("Nc3", "White develops the last minor piece."),
            ("O-O", "Black castles, ready for Ne4 or b5."),
            ("Qc2", "White connects the rooks and prepares the centre."),
        ],
        choices: &[],
        answer: 0,
        hint: "",
        opening: "Dutch Defense",
        puzzle_theme: "pin",
    },
    MiddlegameSpec {
        slug: "choosing-a-plan",
        title: "Choosing a plan in a quiet position",
        kind: LessonKind::FindPlan,
        prefix: &[
            "e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5", "c3", "Nf6", "d3", "d6", "O-O", "O-O",
        ],
        moves: &[
            (
                "Nbd2",
                "White improves the worst piece and keeps options open.",
            ),
            ("a6", "Black stops intrusions on b5."),
            ("Re1", "White places the rook on a central file."),
            ("Ba7", "Black preserves the bishop on the long diagonal."),
        ],
        choices: &[
            "Build slowly with Nbd2, Re1 and a later kingside plan",
            "Sacrifice on f7 at once before the pieces are ready",
            "Push d4 in one move and open the centre immediately",
        ],
        answer: 0,
        hint: "In a quiet position, improve the pieces before opening lines.",
        opening: "Giuoco Piano",
        puzzle_theme: "quiet_move",
    },
    MiddlegameSpec {
        slug: "piece-activity",
        title: "Improving piece activity",
        kind: LessonKind::FindPlan,
        prefix: &[
            "e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Ba4", "Nf6", "O-O", "Be7", "Re1", "b5", "Bb3",
            "d6", "c3", "O-O",
        ],
        moves: &[
            ("h3", "White gives the bishop a square and limits ...Ng4."),
            ("Na5", "Black challenges the bishop and frees the c-pawn."),
            ("Bc2", "White keeps the bishop pair and the tension."),
            ("c5", "Black gains queenside space and attacks the bishop."),
            (
                "d4",
                "White finally opens the centre with every piece ready.",
            ),
        ],
        choices: &[
            "Improve the pieces with h3 and Bc2, keeping the central tension",
            "Trade the bishop for the knight at once with Bxc6",
            "Push f4 before developing the queenside pieces",
        ],
        answer: 0,
        hint: "Increase activity first; avoid giving up the bishop pair for nothing.",
        opening: "Ruy Lopez",
        puzzle_theme: "x_ray_attack",
    },
    MiddlegameSpec {
        slug: "king-safety",
        title: "Castle before the centre opens",
        kind: LessonKind::FindPlan,
        prefix: &[
            "d4", "Nf6", "c4", "e6", "Nc3", "Bb4", "e3", "c5", "Bd3", "d5", "Nf3", "O-O",
        ],
        moves: &[
            (
                "O-O",
                "White gets the king out of the centre before the tension breaks.",
            ),
            ("cxd4", "Black challenges the d4 pawn."),
            ("exd4", "White recaptures and keeps a sound centre."),
            ("dxc4", "Black grabs the c4 pawn and opens lines."),
            (
                "Bxc4",
                "White recaptures with an active bishop on a safe king.",
            ),
        ],
        choices: &[
            "Castle kingside now and meet the central tension with exd4",
            "Grab the bishop on b4 with a3 before castling",
            "Push g4 and attack the castled king before castling",
        ],
        answer: 0,
        hint: "Your king is still in the centre while your opponent has castled.",
        opening: "Indian Game",
        puzzle_theme: "back_rank_mate",
    },
    MiddlegameSpec {
        slug: "prophylaxis",
        title: "Prophylaxis against the knight",
        kind: LessonKind::FindPlan,
        prefix: &[
            "d4", "d5", "c4", "e6", "Nc3", "Nf6", "Nf3", "Be7", "Bg5", "O-O", "e3", "Nbd7", "Rc1",
            "c6", "Bd3", "dxc4", "Bxc4", "Nd5", "Bxe7", "Qxe7",
        ],
        moves: &[
            (
                "O-O",
                "White castles and protects the king before anything else.",
            ),
            ("Nxc3", "Black trades the active knight."),
            ("Rxc3", "White recaptures and keeps a healthy structure."),
            ("e5", "Black frees the bishop and challenges the centre."),
            (
                "Qc2",
                "White overprotects the centre and keeps the b1-h7 diagonal open.",
            ),
        ],
        choices: &[
            "Castle, recapture on c3 with the rook and keep the structure free of weaknesses",
            "Push e4 at once to gain space",
            "Trade queens with Qb3 and simplify on every file",
        ],
        answer: 0,
        hint: "Stop the opponent's idea and improve your own position at the same time.",
        opening: "Queen's Gambit Declined",
        puzzle_theme: "quiet_move",
    },
    MiddlegameSpec {
        slug: "pawn-breaks",
        title: "The minority attack",
        kind: LessonKind::FindPlan,
        prefix: &[
            "d4", "d5", "c4", "e6", "Nc3", "Nf6", "cxd5", "exd5", "Bg5", "Be7", "e3", "O-O", "Bd3",
            "Nbd7", "Nf3", "c6", "O-O", "Re8", "Qc2", "Nf8",
        ],
        moves: &[
            (
                "Rab1",
                "White brings the rook to the b-file for the minority attack.",
            ),
            ("Ne6", "Black centralises the knight."),
            ("Bxf6", "White trades to weaken the queenside defenders."),
            ("Bxf6", "Black recaptures and keeps the wall."),
            (
                "b4",
                "White starts the minority attack with b4 and b5 next.",
            ),
        ],
        choices: &[
            "Start the minority attack with Rab1 and b4-b5 to target c6",
            "Launch a kingside attack with g4 and h4",
            "Trade all the rooks immediately and head for a drawish endgame",
        ],
        answer: 0,
        hint: "The c6 pawn is the target and the b-file is your route.",
        opening: "Queen's Gambit Declined",
        puzzle_theme: "deflection",
    },
];

fn body_for(slug: &str) -> String {
    LESSON_FILES
        .iter()
        .find(|(s, _)| *s == slug)
        .map(|(_, body)| body.trim().to_string())
        .unwrap_or_default()
}

fn replay_san(mut game: Game, moves: &[&str]) -> Result<Game, String> {
    for san in moves {
        let mv = game
            .parse_move_input(san)
            .ok_or_else(|| format!("illegal move {san}"))?;
        game.play(mv)
            .map_err(|e| format!("could not play {san}: {e}"))?;
    }
    Ok(game)
}

fn build_lesson(spec: &MiddlegameSpec, index: usize) -> Result<Lesson, String> {
    let body = body_for(spec.slug);
    if body.is_empty() {
        return Err(format!("lesson {} has no content body", spec.slug));
    }
    let moves: Vec<LessonMove> = spec
        .moves
        .iter()
        .map(|(san, comment)| LessonMove {
            san: (*san).to_string(),
            comment: (*comment).to_string(),
            ..LessonMove::default()
        })
        .collect();
    let mut lesson = Lesson {
        key: lesson_key(spec.slug),
        order: index as u32,
        kind: spec.kind,
        title: spec.title.to_string(),
        explanation: Some(body.clone()),
        moves,
        opening: Some(spec.opening.to_string()),
        puzzle_theme: Some(spec.puzzle_theme.to_string()),
        ..Lesson::default()
    };
    match spec.kind {
        LessonKind::FindPlan => {
            let game = replay_san(Game::new(), spec.prefix)?;
            lesson.fen = Some(game.fen());
            lesson.intro = "Choose the plan that fits this position. The model continuation then plays out on the board and the coach engine scores the result.".into();
            lesson.hint = (!spec.hint.is_empty()).then(|| spec.hint.to_string());
            lesson.quiz = vec![QuizItem {
                id: "plan".into(),
                prompt: "Which plan fits this position?".into(),
                choices: spec.choices.iter().map(|c| (*c).to_string()).collect(),
                answers: vec![spec.answer],
                explanation: body,
            }];
        }
        _ => {
            lesson.fen = None;
            lesson.intro = body;
            lesson.explanation = None;
        }
    }
    Ok(lesson)
}

/// Lesson key for one content slug.
pub fn lesson_key(slug: &str) -> String {
    format!("middlegame-{slug}")
}

/// Map a pathway positional label slug to a shipped middle-game lesson key.
/// Unknown structure labels fall back to the general pawn-structure lesson.
pub fn lesson_key_for_structure(slug: &str) -> String {
    let mapped = match slug {
        "isolated-pawn" | "isolated-queens-pawn" | "isolated-queen-s-pawn" | "iqp" => {
            "isolated-queens-pawn"
        }
        "carlsbad" | "carlsbad-structure" => "carlsbad",
        "maroczy" | "maroczy-bind" => "maroczy-bind",
        "hedgehog" | "hedgehog-setup" => "hedgehog",
        "french" | "french-chain" | "french-advance" | "french-defense" => "french-chain",
        "caro-kann" | "caro-kann-structure" => "caro-kann-structure",
        "sicilian" | "sicilian-structures" | "sicilian-dragon" | "sicilian-najdorf" => {
            "sicilian-structures"
        }
        "king-s-indian" | "kings-indian" | "kings-indian-structures" | "king-indian" => {
            "kings-indian-structures"
        }
        "stonewall" | "dutch-stonewall" | "stonewall-dutch" => "stonewall",
        _ => "pawn-structure-basics",
    };
    lesson_key(mapped)
}

/// Build the bundled middle-game course.
pub fn middlegame_course() -> Course {
    let lessons = SPECS
        .iter()
        .enumerate()
        .map(|(i, spec)| build_lesson(spec, i).unwrap_or_else(|e| panic!("{e}")))
        .collect();
    Course {
        id: MIDDLEGAME_COURSE_ID.into(),
        title: "Middle-game plans and pawn structures".into(),
        author: "Chesstle".into(),
        version: "1.0".into(),
        language: "en".into(),
        licence: "CC-BY-4.0".into(),
        created: "2026-12-18".into(),
        description: "Original lessons on pawn structures, plans, piece activity, king safety and prophylaxis with model lines and plan-choice exercises.".into(),
        lessons,
        assets: Default::default(),
    }
}

/// Seed the middle-game course into a profile once. Runs inside a db job.
pub fn ensure_middlegame_curriculum(db: &Db, profile_id: i64) -> Result<bool, String> {
    let courses = db
        .list_courses(profile_id)
        .map_err(|e| format!("Could not list courses: {e}"))?;
    if courses.iter().any(|c| c.slug == MIDDLEGAME_COURSE_ID) {
        return Ok(false);
    }
    db.import_course(profile_id, &middlegame_course())
        .map_err(|e| format!("Could not install the middle-game course: {e}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn course_validates_and_covers_structures_and_plans() {
        let course = middlegame_course();
        assert!(course.validate().is_empty(), "{:?}", course.validate());
        assert_eq!(course.lessons.len(), 15);
        let reads = course
            .lessons
            .iter()
            .filter(|l| l.kind == LessonKind::Read)
            .count();
        let plans = course
            .lessons
            .iter()
            .filter(|l| l.kind == LessonKind::FindPlan)
            .count();
        assert!(reads >= 5, "reads {reads}");
        assert!(plans >= 6, "plans {plans}");
        for required in [
            "middlegame-isolated-queens-pawn",
            "middlegame-carlsbad",
            "middlegame-maroczy-bind",
            "middlegame-hedgehog",
            "middlegame-french-chain",
            "middlegame-caro-kann-structure",
            "middlegame-sicilian-structures",
            "middlegame-kings-indian-structures",
            "middlegame-stonewall",
            "middlegame-choosing-a-plan",
            "middlegame-piece-activity",
            "middlegame-king-safety",
            "middlegame-prophylaxis",
        ] {
            assert!(
                course.lessons.iter().any(|l| l.key == required),
                "missing {required}"
            );
        }
        for (i, lesson) in course.lessons.iter().enumerate() {
            assert_eq!(lesson.order as usize, i);
            assert!(
                lesson
                    .puzzle_theme
                    .as_deref()
                    .is_some_and(|t| crate::learn::tactics::theme_for_lichess(t).is_some()),
                "{} has no valid puzzle theme",
                lesson.key
            );
            assert!(
                crate::learn::options::OPENINGS
                    .iter()
                    .any(|o| Some(o.name) == lesson.opening.as_deref()),
                "{} opening {:?} is not in OPENINGS",
                lesson.key,
                lesson.opening
            );
        }
    }

    #[test]
    fn every_explanation_is_under_the_word_limit_and_ascii() {
        assert_eq!(LESSON_FILES.len(), SPECS.len());
        for (slug, body) in LESSON_FILES {
            let words = body.split_whitespace().count();
            assert!(
                (30..LESSON_WORD_LIMIT).contains(&words),
                "{slug} has {words} words"
            );
            assert!(!body.contains('\u{2014}'), "em dash in {slug}");
            assert!(body.is_ascii(), "non-ASCII in {slug}");
        }
        for lesson in middlegame_course().lessons {
            if let Some(expl) = lesson.explanation.as_deref() {
                assert!(expl.split_whitespace().count() < LESSON_WORD_LIMIT);
            }
            if lesson.kind == LessonKind::FindPlan {
                let item = &lesson.quiz[0];
                assert!(item.explanation.split_whitespace().count() < LESSON_WORD_LIMIT);
                assert!(item.answers.iter().all(|a| *a < item.choices.len()));
            }
        }
    }

    #[test]
    fn find_plan_lessons_have_legal_fen_and_model_lines() {
        let course = middlegame_course();
        for lesson in course
            .lessons
            .iter()
            .filter(|l| l.kind == LessonKind::FindPlan)
        {
            assume_fen_legal(lesson);
            assert!(!lesson.moves.is_empty(), "{}", lesson.key);
            let mut session = crate::learn::player::Session::open(lesson.clone(), 0, false);
            assert!(session.select_plan(0).is_some());
            assert!(session.step > 0);
        }
    }

    fn assume_fen_legal(lesson: &Lesson) {
        let fen = lesson.fen.as_deref().expect("fen");
        Game::from_fen(fen).unwrap_or_else(|e| panic!("{}: {e}", lesson.key));
        lesson
            .replay()
            .unwrap_or_else(|e| panic!("{}: {e}", lesson.key));
    }

    #[test]
    fn structure_labels_map_to_real_lessons() {
        assert_eq!(
            lesson_key_for_structure("isolated-pawn"),
            "middlegame-isolated-queens-pawn"
        );
        assert_eq!(lesson_key_for_structure("carlsbad"), "middlegame-carlsbad");
        assert_eq!(
            lesson_key_for_structure("king-s-indian"),
            "middlegame-kings-indian-structures"
        );
        let course = middlegame_course();
        for slug in [
            "isolated-pawn",
            "carlsbad",
            "maroczy-bind",
            "hedgehog",
            "french-chain",
            "caro-kann",
            "sicilian",
            "kings-indian",
            "stonewall",
            "something-else",
        ] {
            let key = lesson_key_for_structure(slug);
            assert!(
                course.lessons.iter().any(|l| l.key == key),
                "{slug} -> {key}"
            );
        }
    }

    #[test]
    fn export_import_round_trip_preserves_plan_choices_and_links() {
        let course = middlegame_course();
        let bytes = course.export().unwrap();
        let back = Course::import(&bytes).unwrap();
        assert_eq!(back.id, MIDDLEGAME_COURSE_ID);
        assert_eq!(back.lessons.len(), course.lessons.len());
        let plan = back
            .lessons
            .iter()
            .find(|l| l.kind == LessonKind::FindPlan)
            .expect("plan lesson");
        assert!(!plan.quiz.is_empty());
        assert!(plan.quiz[0].choices.len() >= 2);
        assert_eq!(plan.opening.as_deref(), Some("Sicilian Defense"));
        assert_eq!(plan.puzzle_theme.as_deref(), Some("quiet_move"));
        assert!(plan.moves.len() >= 3);
        assert_eq!(
            plan.fen,
            course
                .lessons
                .iter()
                .find(|l| l.key == plan.key)
                .unwrap()
                .fen
        );
    }

    #[test]
    fn ensure_seeds_once_and_keeps_progress() {
        let db = Db::open_in_memory().expect("db");
        let profile = db.create_profile("Learner", "").unwrap();
        assert!(ensure_middlegame_curriculum(&db, profile).unwrap());
        let courses = db.list_courses(profile).unwrap();
        assert_eq!(courses.len(), 1);
        assert_eq!(courses[0].slug, MIDDLEGAME_COURSE_ID);
        let lessons = db.course_lessons(profile, courses[0].id).unwrap();
        let first = &lessons[0];
        let card = crate::learn::srs::SrsCard::default();
        db.save_lesson_progress(profile, first.id, true, Some(100.0), Some(&card))
            .unwrap();
        assert!(!ensure_middlegame_curriculum(&db, profile).unwrap());
        let after = db.course_lessons(profile, courses[0].id).unwrap();
        assert!(after[0].completed);
    }
}
