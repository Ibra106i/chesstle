//! PGN with its annotations kept: comments, NAGs and variations.
//!
//! `parse_pgn` in the parent module reads the mainline only, which is all a
//! game needs to be reviewed. The analysis board needs the whole file back, so
//! this module reads and writes the move tree: a line of moves, each carrying
//! the comments and glyphs that were written after it, plus every variation
//! that offered an alternative to it.
//!
//! The writer emits standard PGN, so a file can go out and come back without
//! losing a branch or a note.

use std::collections::BTreeMap;
use std::ops::ControlFlow;

use pgn_reader::{Nag, RawComment, RawTag, Reader, SanPlus as PgnSanPlus, Skip, Visitor};

use super::CoreError;

/// One move of one line, with everything PGN allows around it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnnotatedMove {
    /// A comment written before the move inside its line, e.g. right after `(`.
    pub lead: String,
    pub san: String,
    /// Comments written after the move, joined in order.
    pub comment: String,
    /// Numeric annotation glyphs, as `$n`. The common ones are written back as
    /// their glyph form.
    pub nags: Vec<String>,
    /// Lines that offered an alternative to this move, in file order.
    pub variations: Vec<Vec<AnnotatedMove>>,
}

/// A game read with its annotations, ready to be written back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnnotatedGame {
    pub tags: BTreeMap<String, String>,
    pub start_fen: Option<String>,
    pub result: Option<String>,
    /// Comments written before the first move.
    pub comment: String,
    pub moves: Vec<AnnotatedMove>,
}

// The annotated-PGN model is kept for variation-aware callers; the screens
// read the analysis tree the parser builds from it.
#[allow(dead_code)] // annotated-PGN API surface not called by the current screens.
impl AnnotatedGame {
    /// The mainline SAN, in order.
    pub fn sans(&self) -> Vec<String> {
        self.moves.iter().map(|m| m.san.clone()).collect()
    }

    /// Every move in the file, mainline and variations alike.
    pub fn move_count(&self) -> usize {
        fn count(line: &[AnnotatedMove]) -> usize {
            line.iter()
                .map(|m| 1 + m.variations.iter().map(|v| count(v)).sum::<usize>())
                .sum()
        }
        count(&self.moves)
    }

    /// How many variations the file contains, at every depth.
    pub fn variation_count(&self) -> usize {
        fn count(line: &[AnnotatedMove]) -> usize {
            line.iter()
                .map(|m| m.variations.len() + m.variations.iter().map(|v| count(v)).sum::<usize>())
                .sum()
        }
        count(&self.moves)
    }

    /// Write the game as PGN, tags first, then the annotated movetext.
    pub fn to_pgn(&self) -> String {
        let mut out = String::new();
        for (name, value) in &self.tags {
            out.push_str(&format!("[{name} \"{}\"]\n", escape(value)));
        }
        if self.start_fen.is_some()
            && !self.tags.contains_key("FEN")
            && let Some(fen) = &self.start_fen
        {
            out.push_str(&format!("[FEN \"{}\"]\n[SetUp \"1\"]\n", escape(fen)));
        }
        out.push('\n');
        if !self.comment.is_empty() {
            out.push_str(&format!("{{{}}} ", self.comment));
        }
        write_line(&mut out, &self.moves, 0, false);
        if out.ends_with(' ') {
            out.pop();
        }
        let result = self
            .result
            .clone()
            .or_else(|| self.tags.get("Result").cloned())
            .unwrap_or_else(|| "*".into());
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&result);
        out.push('\n');
        out
    }

    /// Replay the mainline into a playable game, reporting moves that did not
    /// fit. Variations are not replayed here; the analysis tree handles them.
    pub fn to_game(&self) -> Result<(super::Game, Vec<String>), CoreError> {
        let parsed = super::ParsedGame {
            tags: self.tags.clone(),
            start_fen: self.start_fen.clone(),
            sans: self.sans(),
            result: self.result.clone(),
        };
        super::game_from_parsed(&parsed)
    }
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The glyph that means the same as a numeric NAG, when there is one.
fn nag_glyph(nag: &str) -> Option<&'static str> {
    Some(match nag {
        "$1" => "!",
        "$2" => "?",
        "$3" => "!!",
        "$4" => "??",
        "$5" => "!?",
        "$6" => "?!",
        _ => return None,
    })
}

fn write_line(out: &mut String, moves: &[AnnotatedMove], start_ply: usize, variation: bool) {
    for (i, mv) in moves.iter().enumerate() {
        let ply = start_ply + i;
        if ply.is_multiple_of(2) {
            out.push_str(&format!("{}. ", ply / 2 + 1));
        } else if variation && i == 0 {
            out.push_str(&format!("{}... ", ply / 2 + 1));
        }
        if !mv.lead.is_empty() {
            out.push_str(&format!("{{{}}} ", mv.lead.trim()));
        }
        out.push_str(&mv.san);
        if let Some(glyph) = mv.nags.iter().find_map(|nag| nag_glyph(nag)) {
            // A glyph belongs to the move it annotates: `e4!`, not `e4 !`.
            out.push_str(glyph);
        }
        out.push(' ');
        if !mv.comment.is_empty() {
            out.push_str(&format!("{{{}}} ", mv.comment.trim()));
        }
        for nag in mv.nags.iter().filter(|nag| nag_glyph(nag).is_none()) {
            out.push_str(nag.as_str());
            out.push(' ');
        }
        for var in &mv.variations {
            out.push('(');
            write_line(out, var, ply, true);
            if out.ends_with(' ') {
                out.pop();
            }
            out.push_str(") ");
        }
    }
}

/// Read every game in a PGN file with its comments, NAGs and variations.
pub fn parse_annotated(pgn: &str) -> Result<Vec<AnnotatedGame>, CoreError> {
    crate::ui_thread_guard!("parse_annotated (PGN parse)");
    /// One open line. The first frame is the mainline; each `(` pushes another.
    #[derive(Default)]
    struct Frame {
        moves: Vec<AnnotatedMove>,
        lead: String,
        /// The line and move this variation was opened after, so it can be
        /// attached when it closes.
        parent_line: usize,
        parent_move: Option<usize>,
    }

    struct Collector {
        tags: Vec<(String, String)>,
    }

    impl Visitor for Collector {
        type Tags = Vec<(String, String)>;
        type Movetext = (Vec<Frame>, String);
        type Output = AnnotatedGame;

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
            let main = Frame {
                parent_line: 0,
                ..Frame::default()
            };
            ControlFlow::Continue((vec![main], String::new()))
        }

        fn san(
            &mut self,
            movetext: &mut Self::Movetext,
            san_plus: PgnSanPlus,
        ) -> ControlFlow<Self::Output> {
            let (frames, _) = movetext;
            if let Some(frame) = frames.last_mut() {
                let lead = std::mem::take(&mut frame.lead);
                frame.moves.push(AnnotatedMove {
                    lead,
                    san: san_plus.to_string(),
                    ..AnnotatedMove::default()
                });
            }
            ControlFlow::Continue(())
        }

        fn nag(&mut self, movetext: &mut Self::Movetext, nag: Nag) -> ControlFlow<Self::Output> {
            let (frames, _) = movetext;
            if let Some(mv) = frames.last_mut().and_then(|f| f.moves.last_mut()) {
                mv.nags.push(format!("${}", nag.0));
            }
            ControlFlow::Continue(())
        }

        fn comment(
            &mut self,
            movetext: &mut Self::Movetext,
            comment: RawComment<'_>,
        ) -> ControlFlow<Self::Output> {
            let text = String::from_utf8_lossy(comment.as_bytes())
                .trim()
                .to_string();
            if text.is_empty() {
                return ControlFlow::Continue(());
            }
            let (frames, pregame) = movetext;
            let at_mainline = frames.len() == 1;
            if let Some(frame) = frames.last_mut() {
                match frame.moves.last_mut() {
                    Some(mv) => {
                        if !mv.comment.is_empty() {
                            mv.comment.push(' ');
                        }
                        mv.comment.push_str(&text);
                    }
                    None => {
                        if at_mainline {
                            if !pregame.is_empty() {
                                pregame.push(' ');
                            }
                            pregame.push_str(&text);
                        } else {
                            if !frame.lead.is_empty() {
                                frame.lead.push(' ');
                            }
                            frame.lead.push_str(&text);
                        }
                    }
                }
            }
            ControlFlow::Continue(())
        }

        fn begin_variation(
            &mut self,
            movetext: &mut Self::Movetext,
        ) -> ControlFlow<Self::Output, Skip> {
            let (frames, _) = movetext;
            let parent_line = frames.len().saturating_sub(1);
            let parent_move = frames.last().and_then(|f| f.moves.len().checked_sub(1));
            frames.push(Frame {
                parent_line,
                parent_move,
                ..Frame::default()
            });
            // The variation must be read, not skipped: keeping it is the point.
            ControlFlow::Continue(Skip(false))
        }

        fn end_variation(&mut self, movetext: &mut Self::Movetext) -> ControlFlow<Self::Output> {
            let (frames, _) = movetext;
            if frames.len() < 2 {
                return ControlFlow::Continue(());
            }
            let Some(frame) = frames.pop() else {
                return ControlFlow::Continue(());
            };
            if frame.moves.is_empty() {
                return ControlFlow::Continue(());
            }
            let Some(parent_move) = frame.parent_move else {
                // A variation with nothing before it cannot be attached.
                return ControlFlow::Continue(());
            };
            if let Some(parent) = frames.get_mut(frame.parent_line)
                && let Some(mv) = parent.moves.get_mut(parent_move)
            {
                mv.variations.push(frame.moves);
            }
            ControlFlow::Continue(())
        }

        fn end_game(&mut self, movetext: Self::Movetext) -> Self::Output {
            let (frames, pregame) = movetext;
            let mut game = AnnotatedGame {
                comment: pregame,
                ..AnnotatedGame::default()
            };
            for (name, value) in std::mem::take(&mut self.tags) {
                game.tags.insert(name, value);
            }
            game.start_fen = game.tags.get("FEN").cloned();
            game.result = game.tags.get("Result").cloned();
            game.moves = frames
                .into_iter()
                .next()
                .map(|f| f.moves)
                .unwrap_or_default();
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

#[cfg(test)]
mod tests {
    use super::*;

    const ANNOTATED: &str = "[Event \"Round trip\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"1-0\"]\n\n{pre-game note} 1. e4 {best by test} $1 e5 (1... c5 {the Sicilian} 2. Nf3) 2. Nf3 Nc6 (2... Nf6 3. Nxe5) 1-0\n";

    #[test]
    fn comments_nags_and_variations_are_kept() {
        let games = parse_annotated(ANNOTATED).expect("a PGN");
        assert_eq!(games.len(), 1);
        let game = &games[0];
        assert_eq!(game.comment, "pre-game note");
        assert_eq!(game.moves.len(), 4, "e4 e5 Nf3 Nc6");
        assert_eq!(game.moves[0].san, "e4");
        assert_eq!(game.moves[0].comment, "best by test");
        assert_eq!(game.moves[0].nags, vec!["$1".to_string()]);
        // `(1... c5)` is written after e5, so it replaces e5.
        assert_eq!(game.moves[1].variations.len(), 1, "c5 after e5");
        assert_eq!(game.moves[1].variations[0][0].san, "c5");
        assert_eq!(game.moves[1].variations[0][0].comment, "the Sicilian");
        assert_eq!(game.moves[2].san, "Nf3");
        assert_eq!(game.moves[3].san, "Nc6");
        assert_eq!(game.moves[3].variations.len(), 1, "Nf6 after Nc6");
        assert_eq!(game.move_count(), 8, "4 mainline + 2 Sicilian + 2 Nf6 line");
        assert_eq!(game.variation_count(), 2);
    }

    #[test]
    fn a_written_file_reads_back_identical() {
        let game = parse_annotated(ANNOTATED).unwrap().remove(0);
        let text = game.to_pgn();
        let back = parse_annotated(&text).unwrap().remove(0);
        assert_eq!(back.comment, game.comment);
        assert_eq!(back.moves, game.moves);

        // And the written file is still valid PGN for the mainline reader.
        let parsed = super::super::parse_pgn(&text).unwrap();
        assert_eq!(parsed[0].sans, vec!["e4", "e5", "Nf3", "Nc6"]);
    }

    #[test]
    fn nested_variations_keep_their_place() {
        let pgn = "1. e4 e5 2. Nf3 Nc6 3. Bb5 (3. Bc4 Bc5 (3... Nf6) 4. c3) a6 1-0\n";
        let game = parse_annotated(pgn).unwrap().remove(0);
        assert_eq!(game.moves[4].san, "Bb5");
        let outer = &game.moves[4].variations[0];
        assert_eq!(outer[0].san, "Bc4");
        assert_eq!(outer[1].san, "Bc5");
        assert_eq!(outer[1].variations[0][0].san, "Nf6");

        let back = parse_annotated(&game.to_pgn()).unwrap().remove(0);
        assert_eq!(back.moves, game.moves);
    }

    #[test]
    fn the_common_nags_round_trip_as_glyphs() {
        let game = parse_annotated("1. e4! e5? 2. Nf3!! 1-0\n")
            .unwrap()
            .remove(0);
        assert_eq!(game.moves[0].nags, vec!["$1".to_string()]);
        assert_eq!(game.moves[1].nags, vec!["$2".to_string()]);
        assert_eq!(game.moves[2].nags, vec!["$3".to_string()]);
        let text = game.to_pgn();
        assert!(text.contains("e4!"), "glyph form is written: {text}");
        assert_eq!(parse_annotated(&text).unwrap()[0].moves, game.moves);
    }

    #[test]
    fn a_variation_that_starts_before_the_first_move_is_ignored_not_invented() {
        // A stray `(` before any move has nothing to attach to; reading it must
        // not lose the mainline or panic.
        let game = parse_annotated("1. e4 (1... c5) e5 1-0\n")
            .unwrap()
            .remove(0);
        assert_eq!(game.moves[0].san, "e4");
        assert_eq!(game.moves[1].san, "e5");
        // It attached to e4 as an alternative to e5, which is where PGN puts it.
        assert_eq!(game.moves[0].variations[0][0].san, "c5");
    }

    #[test]
    fn a_start_position_is_kept_and_replayed() {
        let pgn = "[FEN \"4k3/8/8/8/8/8/4P3/4K3 w - - 0 1\"]\n[SetUp \"1\"]\n\n1. e4 Kd7 1-0\n";
        let game = parse_annotated(pgn).unwrap().remove(0);
        assert_eq!(
            game.start_fen.as_deref(),
            Some("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1")
        );
        assert_eq!(game.moves.len(), 2);
        let (replayed, skipped) = game.to_game().unwrap();
        assert!(skipped.is_empty(), "both moves replay from the FEN");
        assert_eq!(replayed.ply(), 2);
    }
}
