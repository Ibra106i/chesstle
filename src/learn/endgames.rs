//! Endgame drill definitions and move grading (F34, F45).
//!
//! Pure data and pure functions: no database, no screen, no network and no
//! file access. The shipped theory positions live here, the verification tool
//! (`tools/verify_endgames.rs`) checks every stated result against a tablebase
//! and fails when one does not hold, and the drill screen grades moves with
//! [`judge_move`].
//!
//! This module only depends on `shakmaty` so the standalone verification tool
//! can include it directly with `#[path]`.

use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, EnPassantMode, Position};

/// Which side of the endgame the learner plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrillMode {
    /// The learner has a win and the opponent defends with the tablebase best
    /// defence. A move that stops winning is a mistake.
    ConvertWin,
    /// The learner has a draw and the opponent plays for the win. A move that
    /// turns the draw into a loss is a mistake; a move that keeps the draw is
    /// never marked as one.
    DefendDraw,
}

impl DrillMode {
    pub const ALL: [DrillMode; 2] = [Self::ConvertWin, Self::DefendDraw];

    pub fn label(self) -> &'static str {
        match self {
            Self::ConvertWin => "Convert the win",
            Self::DefendDraw => "Defend the draw",
        }
    }

    pub fn goal(self) -> &'static str {
        match self {
            Self::ConvertWin => "Win against perfect defence.",
            Self::DefendDraw => "Hold the draw against the opponent's best tries.",
        }
    }
}

/// One shipped theory position with its stated result and the moves the
/// verification tool checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrillDef {
    pub id: &'static str,
    pub title: &'static str,
    pub theme: &'static str,
    pub fen: &'static str,
    pub mode: DrillMode,
    pub intro: &'static str,
    /// Outcome for the side to move as 1 win, 0 draw, -1 loss.
    pub expected_wdl: i8,
    /// A move that keeps the stated result, as UCI.
    pub right_move: Option<&'static str>,
    /// A move that changes the stated result, as UCI.
    pub wrong_move: Option<&'static str>,
    /// Bundled course lesson key for this drill.
    pub lesson_key: &'static str,
}

/// The complete shipped curriculum. Every entry is checked by
/// `tools/verify_endgames.rs` before release.
pub const DRILLS: &[DrillDef] = &[
    DrillDef {
        id: "kqk",
        title: "Queen against king",
        theme: "Basic mates",
        fen: "7k/8/5KQ1/8/8/8/8/8 w - - 0 1",
        mode: DrillMode::ConvertWin,
        intro: "Queen against king. Bring the king close and mate on the edge.",
        expected_wdl: 1,
        right_move: Some("g6g7"),
        wrong_move: None,
        lesson_key: "drill-kqk",
    },
    DrillDef {
        id: "krk",
        title: "Rook against king",
        theme: "Basic mates",
        fen: "7k/8/5KR1/8/8/8/8/8 w - - 0 1",
        mode: DrillMode::ConvertWin,
        intro: "Rook against king. Cut the king off and walk your own king up.",
        expected_wdl: 1,
        right_move: Some("g6h6"),
        wrong_move: None,
        lesson_key: "drill-krk",
    },
    DrillDef {
        id: "kbbk",
        title: "Two bishops against king",
        theme: "Basic mates",
        fen: "7k/8/5K2/8/8/8/2B5/2B5 w - - 0 1",
        mode: DrillMode::ConvertWin,
        intro: "Two bishops against king. Drive the king to a corner with the bishops and the king.",
        expected_wdl: 1,
        right_move: Some("c1h6"),
        wrong_move: None,
        lesson_key: "drill-kbbk",
    },
    DrillDef {
        id: "kbnk",
        title: "Bishop and knight against king",
        theme: "Basic mates",
        fen: "7k/8/5K2/8/8/8/4N3/4B3 w - - 0 1",
        mode: DrillMode::ConvertWin,
        intro: "Bishop and knight against king. Drive the king to a corner the bishop controls.",
        expected_wdl: 1,
        right_move: Some("e2g3"),
        wrong_move: None,
        lesson_key: "drill-kbnk",
    },
    DrillDef {
        id: "kpk-opposition",
        title: "King and pawn opposition",
        theme: "King and pawn",
        fen: "4k3/8/4K3/4P3/8/8/8/8 w - - 0 1",
        mode: DrillMode::ConvertWin,
        intro: "King and pawn. Step in front of the pawn to take the opposition; stepping aside lets the defending king draw.",
        expected_wdl: 1,
        right_move: Some("e6d6"),
        wrong_move: Some("e6d5"),
        lesson_key: "drill-kpk-opposition",
    },
    DrillDef {
        id: "lucena",
        title: "Lucena position",
        theme: "Rook and pawn",
        fen: "1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1",
        mode: DrillMode::ConvertWin,
        intro: "Rook and pawn on the seventh against a rook. Build the bridge and promote.",
        expected_wdl: 1,
        right_move: Some("c1c4"),
        wrong_move: Some("c1a1"),
        lesson_key: "drill-lucena",
    },
    DrillDef {
        id: "philidor",
        title: "Philidor position",
        theme: "Rook and pawn",
        fen: "1r3k2/R7/8/5PK1/8/8/8/8 b - - 0 1",
        mode: DrillMode::DefendDraw,
        intro: "Defend rook and pawn against rook. Keep the rook active and check from the sixth rank.",
        expected_wdl: 0,
        right_move: Some("b8b1"),
        wrong_move: Some("f8e8"),
        lesson_key: "drill-philidor",
    },
    DrillDef {
        id: "vancura",
        title: "Vancura position",
        theme: "Rook and pawn",
        fen: "R7/6k1/P4r2/1K6/8/8/8/8 b - - 0 1",
        mode: DrillMode::DefendDraw,
        intro: "Defend against a rook and an a-pawn. Attack the pawn from the side and check the king away.",
        expected_wdl: 0,
        right_move: Some("f6f5"),
        wrong_move: Some("f6f1"),
        lesson_key: "drill-vancura",
    },
    DrillDef {
        id: "rook-vs-pawn",
        title: "Rook against a pawn on the seventh",
        theme: "Rook and pawn",
        fen: "8/8/8/8/8/k7/p7/1K1R4 w - - 0 1",
        mode: DrillMode::ConvertWin,
        intro: "Rook against a pawn on the seventh. Stop the pawn without blocking your own rook.",
        expected_wdl: 1,
        right_move: Some("b1a1"),
        wrong_move: Some("b1c1"),
        lesson_key: "drill-rook-vs-pawn",
    },
    DrillDef {
        id: "bishop-pawn",
        title: "Bishop and pawn against king",
        theme: "Minor pieces",
        fen: "7k/8/8/8/8/8/1P6/2BK4 w - - 0 1",
        mode: DrillMode::ConvertWin,
        intro: "Bishop and pawn against king. Push the pawn through to promotion.",
        expected_wdl: 1,
        right_move: Some("b2b4"),
        wrong_move: None,
        lesson_key: "drill-bishop-pawn",
    },
    DrillDef {
        id: "queen-vs-pawn-seventh",
        title: "Queen against a pawn on the seventh",
        theme: "Queen against pawn",
        fen: "8/8/8/8/8/5KQ1/1p6/k7 w - - 0 1",
        mode: DrillMode::ConvertWin,
        intro: "Queen against a pawn on the seventh. Stop the pawn and win without stalemate or a skewer.",
        expected_wdl: 1,
        right_move: Some("g3e5"),
        wrong_move: Some("g3e1"),
        lesson_key: "drill-queen-vs-pawn-seventh",
    },
];

/// Find a drill definition by id.
pub fn drill(id: &str) -> Option<&'static DrillDef> {
    DRILLS.iter().find(|d| d.id == id)
}

/// Drills for one mode, in the order they are listed.
pub fn drills_for(mode: DrillMode) -> Vec<&'static DrillDef> {
    DRILLS.iter().filter(|d| d.mode == mode).collect()
}

/// The side to move in a FEN: true for White.
pub fn white_to_move(fen: &str) -> bool {
    fen.split_whitespace().nth(1).unwrap_or("w") == "w"
}

/// The learner's colour keyword for a drill: `"white"` or `"black"`.
pub fn learner_colour(fen: &str) -> &'static str {
    if white_to_move(fen) { "white" } else { "black" }
}

/// The minimum tablebase values needed to judge one move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WdlDtz {
    /// WDL50 from the side to move, -2 to 2.
    pub wdl: i32,
    /// DTZ in plies from the side to move.
    pub dtz: i32,
}

/// Convert a WDL value to the stable win/draw/loss bucket for the side to
/// move: 1 win, 0 draw, -1 loss. Cursed wins count as wins and blessed losses
/// as losses because drills play without the fifty-move clock.
pub fn wdl_outcome(wdl: i32) -> i8 {
    match wdl {
        w if w > 0 => 1,
        w if w < 0 => -1,
        _ => 0,
    }
}

/// The result of judging one move in a drill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveGrade {
    /// True only when the move changes the WDL result for the worse.
    pub mistake: bool,
    /// Outcome before the move for the mover: 1 win, 0 draw, -1 loss.
    pub outcome_before: i8,
    /// Outcome after the move for the mover.
    pub outcome_after: i8,
    /// For positions that were won before the move and are still won, the
    /// extra plies compared with the best DTZ line (0 for the best move).
    pub extra_plies: Option<i32>,
    /// True when the move keeps the result at the best DTZ.
    pub best: bool,
    /// Short plain explanation for the learner.
    pub note: String,
}

/// Judge the mover's move from the probe before the move (mover's point of
/// view) and after the move (opponent's point of view).
///
/// A move is a mistake only when the WDL bucket drops for the mover. A move
/// that keeps a draw is never a mistake, and a win that is slower than the
/// best line reports the extra moves without being marked as one.
pub fn judge_move(before: &WdlDtz, after: &WdlDtz) -> MoveGrade {
    let outcome_before = wdl_outcome(before.wdl);
    let outcome_after = wdl_outcome(-after.wdl);
    let mistake = outcome_after < outcome_before;

    let extra_plies = if !mistake && outcome_before == 1 && outcome_after == 1 {
        // The opponent's DTZ is negative while the mover is winning. Plies
        // from the position before the move: 1 (the move just played) plus
        // the opponent-to-move DTZ negated.
        let total = 1 - after.dtz;
        let best = before.dtz.max(1);
        Some((total - best).max(0))
    } else {
        None
    };

    let best = !mistake && extra_plies.unwrap_or(0) == 0;
    let note = if mistake {
        match (outcome_before, outcome_after) {
            (1, 0) => "Mistake: this throws away the win and allows a draw.".to_string(),
            (1, -1) => "Mistake: this turns a win into a loss.".to_string(),
            (0, -1) => "Mistake: this lets the opponent win.".to_string(),
            _ => "Mistake: this changes the result.".to_string(),
        }
    } else if let Some(extra) = extra_plies
        && extra > 0
    {
        format!(
            "Still winning, but this loses {} against the best line.",
            extra_move_text(extra)
        )
    } else if outcome_after == 0 {
        "Correct: this keeps the draw.".to_string()
    } else {
        "Correct: this keeps the win.".to_string()
    };

    MoveGrade {
        mistake,
        outcome_before,
        outcome_after,
        extra_plies,
        best,
        note,
    }
}

/// Plain text for a number of extra plies: "half a move", "1 move", "1.5
/// moves".
pub fn extra_move_text(plies: i32) -> String {
    match plies {
        p if p <= 0 => "no moves".to_string(),
        1 => "half a move".to_string(),
        p if p % 2 == 0 => format!("{} moves", p / 2),
        p => format!("{}.5 moves", p / 2),
    }
}

/// Extra moves lost as a short label for the report line, or `None` when the
/// position was not won before the move.
pub fn extra_moves_lost(grade: &MoveGrade) -> Option<String> {
    grade.extra_plies.map(|plies| {
        if plies == 0 {
            "Best DTZ line.".to_string()
        } else {
            format!("Extra moves lost: {}.", extra_move_text(plies))
        }
    })
}

#[allow(dead_code)]
fn parse_position(fen: &str) -> Result<Chess, String> {
    let parsed =
        Fen::from_ascii(fen.trim().as_bytes()).map_err(|e| format!("Invalid FEN {fen}: {e}"))?;
    parsed
        .into_position(CastlingMode::Standard)
        .map_err(|e| format!("Invalid position {fen}: {e}"))
}

/// FEN after playing a UCI move from `fen`.
#[allow(dead_code)]
pub fn fen_after_move(fen: &str, uci: &str) -> Result<String, String> {
    let pos = parse_position(fen)?;
    let mv = UciMove::from_ascii(uci.trim().as_bytes())
        .map_err(|e| format!("Invalid UCI {uci}: {e}"))?
        .to_move(&pos)
        .map_err(|e| format!("Illegal move {uci} in {fen}: {e}"))?;
    let next = pos
        .play(mv)
        .map_err(|e| format!("Could not play {uci}: {e}"))?;
    Ok(Fen::from_position(&next, EnPassantMode::Legal).to_string())
}

/// Check every shipped drill against a tablebase probe. `probe_fen` returns
/// the WDL and DTZ for the side to move. Returns the number of drills checked
/// or the full list of failures. The verification tool passes real tablebase
/// probes; tests pass a stub, including a deliberately wrong definition.
#[allow(dead_code)]
pub fn verify_definitions<F>(probe_fen: &mut F) -> Result<usize, Vec<String>>
where
    F: FnMut(&str) -> Result<WdlDtz, String>,
{
    verify_definitions_with(DRILLS, probe_fen)
}

/// Same check over an arbitrary definition list, so a test can pass a
/// deliberately wrong position.
#[allow(dead_code)]
pub fn verify_definitions_with<F>(
    drills: &[DrillDef],
    probe_fen: &mut F,
) -> Result<usize, Vec<String>>
where
    F: FnMut(&str) -> Result<WdlDtz, String>,
{
    let mut errors = Vec::new();
    for drill in drills {
        match probe_fen(drill.fen) {
            Ok(probe) => {
                let outcome = wdl_outcome(probe.wdl);
                if outcome != drill.expected_wdl {
                    errors.push(format!(
                        "{}: stated result is {}, tablebase says {}.",
                        drill.id,
                        outcome_label(drill.expected_wdl),
                        outcome_label(outcome)
                    ));
                }
                match drill.mode {
                    DrillMode::ConvertWin if drill.expected_wdl != 1 => errors.push(format!(
                        "{}: Convert the win drill does not start from a win.",
                        drill.id
                    )),
                    DrillMode::DefendDraw if drill.expected_wdl != 0 => errors.push(format!(
                        "{}: Defend the draw drill does not start from a draw.",
                        drill.id
                    )),
                    _ => {}
                }
            }
            Err(e) => {
                errors.push(format!(
                    "{}: could not probe the start position: {e}",
                    drill.id
                ));
                continue;
            }
        }
        if let Some(uci) = drill.right_move {
            match fen_after_move(drill.fen, uci).and_then(|fen| probe_fen(&fen)) {
                Ok(after) => {
                    let outcome = wdl_outcome(-after.wdl);
                    if outcome != drill.expected_wdl {
                        errors.push(format!(
                            "{}: move {uci} was expected to keep {}, tablebase says {}.",
                            drill.id,
                            outcome_label(drill.expected_wdl),
                            outcome_label(outcome)
                        ));
                    }
                }
                Err(e) => errors.push(format!(
                    "{}: right move {uci} could not be checked: {e}",
                    drill.id
                )),
            }
        }
        if let Some(uci) = drill.wrong_move {
            match fen_after_move(drill.fen, uci).and_then(|fen| probe_fen(&fen)) {
                Ok(after) => {
                    let outcome = wdl_outcome(-after.wdl);
                    if outcome == drill.expected_wdl {
                        errors.push(format!(
                            "{}: move {uci} was expected to change the result, but it still {}.",
                            drill.id,
                            outcome_label(outcome)
                        ));
                    }
                }
                Err(e) => errors.push(format!(
                    "{}: wrong move {uci} could not be checked: {e}",
                    drill.id
                )),
            }
        }
    }
    if errors.is_empty() {
        Ok(drills.len())
    } else {
        Err(errors)
    }
}

#[allow(dead_code)]
fn outcome_label(outcome: i8) -> &'static str {
    match outcome {
        1 => "a win",
        0 => "a draw",
        _ => "a loss",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(wdl: i32, dtz: i32) -> WdlDtz {
        WdlDtz { wdl, dtz }
    }

    #[test]
    fn drawing_move_is_never_a_mistake() {
        // Defending a draw: draw before, draw after (opponent to move sees a
        // draw too). Never marked as a mistake.
        let grade = judge_move(&probe(0, 0), &probe(0, 0));
        assert!(!grade.mistake);
        assert!(grade.best);
        assert_eq!(grade.note, "Correct: this keeps the draw.");
    }

    #[test]
    fn throwing_a_draw_is_a_mistake() {
        // Before: draw for the mover (wdl 0). After: opponent to move sees a
        // win for themselves (wdl 2), so the mover is losing.
        let grade = judge_move(&probe(0, 0), &probe(2, 5));
        assert!(grade.mistake);
        assert_eq!(grade.outcome_before, 0);
        assert_eq!(grade.outcome_after, -1);
        assert!(grade.note.contains("lets the opponent win"));
    }

    #[test]
    fn lucena_drawing_throw_is_a_mistake_and_best_line_is_not() {
        // Lucena position: White to move wins, dtz 15.
        // Best move Rc4: opponent to move losing (wdl -2, dtz -14).
        let before = probe(2, 15);
        let best = judge_move(&before, &probe(-2, -14));
        assert!(!best.mistake);
        assert_eq!(best.extra_plies, Some(0));
        assert!(best.best);
        // Ra1: opponent to move drawing (wdl 0, dtz 0).
        let draw = judge_move(&before, &probe(0, 0));
        assert!(draw.mistake);
        assert_eq!(draw.outcome_before, 1);
        assert_eq!(draw.outcome_after, 0);
        assert!(draw.note.contains("throws away the win"));
        // A slower winning move reports extra plies without a mistake.
        let slower = judge_move(&before, &probe(-2, -18));
        assert!(!slower.mistake);
        assert_eq!(slower.extra_plies, Some(4));
        assert!(!slower.best);
        assert_eq!(extra_move_text(4), "2 moves");
        assert_eq!(extra_move_text(1), "half a move");
        assert_eq!(extra_move_text(3), "1.5 moves");
    }

    #[test]
    fn definitions_cover_every_required_family() {
        for id in [
            "kqk",
            "krk",
            "kbbk",
            "kbnk",
            "kpk-opposition",
            "lucena",
            "philidor",
            "vancura",
            "rook-vs-pawn",
            "bishop-pawn",
            "queen-vs-pawn-seventh",
        ] {
            assert!(drill(id).is_some(), "missing drill {id}");
        }
        assert!(!drills_for(DrillMode::ConvertWin).is_empty());
        assert!(!drills_for(DrillMode::DefendDraw).is_empty());
        // Every drill has a unique lesson key and a legal start position.
        let mut keys = std::collections::BTreeSet::new();
        for d in DRILLS {
            assert!(
                keys.insert(d.lesson_key),
                "duplicate lesson key {}",
                d.lesson_key
            );
            assert!(parse_position(d.fen).is_ok(), "bad FEN in {}", d.id);
            assert_eq!(
                wdl_outcome(i32::from(d.expected_wdl)),
                d.expected_wdl,
                "expected_wdl must be -1, 0 or 1"
            );
            if d.mode == DrillMode::ConvertWin {
                assert_eq!(d.expected_wdl, 1, "{}", d.id);
            } else {
                assert_eq!(d.expected_wdl, 0, "{}", d.id);
            }
        }
    }

    #[test]
    fn fen_after_move_rejects_illegal_moves() {
        let fen = "7k/8/5KQ1/8/8/8/8/8 w - - 0 1";
        assert!(fen_after_move(fen, "g6g7").is_ok());
        assert!(fen_after_move(fen, "g6a6").is_err());
        assert!(fen_after_move(fen, "not-a-move").is_err());
    }

    #[test]
    fn verification_tool_fails_on_a_deliberately_wrong_position() {
        // Stub tablebase: the KQK FEN is a win and Qg7 is mate; everything
        // else draws. A wrong stated result must fail.
        let mut stub = |fen: &str| -> Result<WdlDtz, String> {
            if fen.starts_with("7k/8/5KQ1/") {
                Ok(probe(2, 1))
            } else if fen.contains("6Q") || fen == "6Q1" {
                Ok(probe(-2, -1))
            } else {
                Ok(probe(0, 0))
            }
        };
        let good = [DrillDef {
            id: "stub-good",
            title: "Stub",
            theme: "Stub",
            fen: "7k/8/5KQ1/8/8/8/8/8 w - - 0 1",
            mode: DrillMode::ConvertWin,
            intro: "",
            expected_wdl: 1,
            right_move: None,
            wrong_move: None,
            lesson_key: "stub",
        }];
        assert_eq!(verify_definitions_with(&good, &mut stub).unwrap(), 1);

        let bad = [DrillDef {
            id: "stub-wrong-result",
            title: "Wrong",
            theme: "Wrong",
            fen: "7k/8/5KQ1/8/8/8/8/8 w - - 0 1",
            mode: DrillMode::ConvertWin,
            intro: "",
            expected_wdl: 0,
            right_move: None,
            wrong_move: None,
            lesson_key: "wrong",
        }];
        let errors = verify_definitions_with(&bad, &mut stub).unwrap_err();
        assert!(errors.iter().any(|e| e.contains("stated result is a draw")));
        assert!(
            errors
                .iter()
                .any(|e| e.contains("does not start from a win"))
        );
    }

    #[test]
    fn verification_checks_right_and_wrong_moves() {
        // 7k/8/5KQ1: Qg7 is mate (after: loss for Black, dtz -1); Qg1 is a
        // slower win (after: loss too). A claimed wrong move that keeps the
        // result must be reported.
        let mut stub = |fen: &str| -> Result<WdlDtz, String> {
            if fen.starts_with("7k/8/5KQ1/") {
                Ok(probe(2, 1))
            } else if fen.starts_with("7k/6Q1/") {
                Ok(probe(-2, -1))
            } else if fen.starts_with("7k/8/5K2/") && fen.contains("6Q1") {
                Ok(probe(-2, -2))
            } else {
                Ok(probe(0, 0))
            }
        };
        let defs = [DrillDef {
            id: "stub-moves",
            title: "Moves",
            theme: "Moves",
            fen: "7k/8/5KQ1/8/8/8/8/8 w - - 0 1",
            mode: DrillMode::ConvertWin,
            intro: "",
            expected_wdl: 1,
            right_move: Some("g6g7"),
            wrong_move: Some("g6g1"),
            lesson_key: "stub-moves",
        }];
        let errors = verify_definitions_with(&defs, &mut stub).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("g6g1"));
        assert!(
            errors[0].contains("expected to change the result"),
            "{errors:?}"
        );
    }
}
