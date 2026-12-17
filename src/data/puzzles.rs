//! Puzzle bank storage and per-profile attempt records (Phase 3 foundation).
//!
//! The `puzzles` table predates this module: it stores the Lichess puzzle
//! format, where `moves` is a space separated UCI line whose first move is the
//! opponent's setup move and whose remaining moves are the accepted solution.
//! This module fills that table from a user supplied CSV, reads it back by
//! index (never by loading the bank into memory), and records per-profile
//! attempts and theme totals.
//!
//! Nothing here invents a rating algorithm. `puzzle_stats.rating` keeps its
//! stored default until the puzzle trainer specification defines the update
//! rule; the columns that are written are counts and timestamps only.

use anyhow::Result;
use rusqlite::params;

use super::{Db, now};
use crate::chess_core::Game;

/// Column order of the published Lichess puzzle CSV export. Rows are accepted
/// by name, so a file with fewer optional trailing columns still parses.
#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
const CSV_COLUMNS: [&str; 10] = [
    "PuzzleId",
    "FEN",
    "Moves",
    "Rating",
    "RatingDeviation",
    "Popularity",
    "NbPlays",
    "Themes",
    "GameUrl",
    "OpeningTags",
];

/// The smallest rating a stored puzzle may claim. The published export starts
/// at 400; anything outside this window is a corrupt row, not a hard puzzle.
#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
pub const MIN_PUZZLE_RATING: u32 = 400;
/// The largest rating a stored puzzle may claim.
#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
pub const MAX_PUZZLE_RATING: u32 = 4000;

/// How many rows a caller should hand to [`Db::import_puzzles`] at once so a
/// large export streams instead of becoming one long transaction.
#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
pub const IMPORT_CHUNK: usize = 500;

/// One stored puzzle, as read back from the bank.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
pub struct PuzzleRecord {
    pub id: String,
    pub fen: String,
    /// UCI line. Index 0 is the opponent's setup move, the rest is the solution.
    pub moves: Vec<String>,
    pub rating: u32,
    pub themes: Vec<String>,
    pub game_url: Option<String>,
}

#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
impl PuzzleRecord {
    /// The opponent's setup move that is played before the solver starts.
    pub fn setup_move(&self) -> Option<&str> {
        self.moves.first().map(String::as_str)
    }

    /// The solution the solver has to find, in order.
    pub fn solution(&self) -> &[String] {
        self.moves.get(1..).unwrap_or(&[])
    }

    /// True when the puzzle carries this theme key.
    pub fn has_theme(&self, theme: &str) -> bool {
        self.themes.iter().any(|t| t == theme)
    }
}

/// A rejected CSV line, kept so an import can report what it skipped instead
/// of failing the whole file.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
pub struct SkippedRow {
    pub line: usize,
    pub reason: &'static str,
}

/// Result of parsing an export. `puzzles` is ready to insert; `skipped` names
/// every line that was dropped and why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
pub struct PuzzleParse {
    pub puzzles: Vec<PuzzleRecord>,
    pub skipped: Vec<SkippedRow>,
}

/// Per-theme totals for one profile, read from `puzzle_stats`.
#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
pub struct ThemeStats {
    pub theme: String,
    pub attempts: u32,
    pub solved: u32,
    pub rating: f64,
}

#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
impl ThemeStats {
    /// Solved share in percent, when the theme has any attempt.
    pub fn accuracy(&self) -> Option<f64> {
        (self.attempts > 0).then(|| self.solved as f64 * 100.0 / self.attempts as f64)
    }
}

/// The completed-attempt summary the Puzzles header can show without reading
/// the whole bank.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
pub struct PuzzleSummary {
    pub attempts: u32,
    pub solved: u32,
}

#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
impl PuzzleSummary {
    pub fn accuracy(&self) -> Option<f64> {
        (self.attempts > 0).then(|| self.solved as f64 * 100.0 / self.attempts as f64)
    }
}

/// Split one CSV line, honouring double quotes with doubled quote escapes.
fn split_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    fields.push(field);
    fields
}

/// Parse a published puzzle CSV export.
///
/// The header is matched by column name, so extra columns and a different
/// order are tolerated. Every row is validated by replaying its UCI line from
/// its FEN on [`Game`], which rejects corrupt positions and illegal move
/// sequences before they reach the database.
#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
pub fn parse_puzzle_csv(text: &str) -> PuzzleParse {
    let mut out = PuzzleParse::default();
    let mut lines = text.lines();
    let Some(header) = lines.next() else {
        return out;
    };
    let header = header.trim_start_matches('\u{feff}');
    let columns: Vec<String> = split_csv_line(header)
        .into_iter()
        .map(|c| c.trim().to_string())
        .collect();
    if !CSV_COLUMNS
        .iter()
        .all(|required| columns.iter().any(|c| c == required))
    {
        out.skipped.push(SkippedRow {
            line: 1,
            reason: "header does not name the puzzle columns",
        });
        return out;
    }
    let index = |name: &str| columns.iter().position(|c| c == name);

    for (offset, line) in lines.enumerate() {
        let number = offset + 2;
        if line.trim().is_empty() {
            continue;
        }
        let fields = split_csv_line(line);
        let get = |name: &str| -> Option<&str> {
            index(name).and_then(|i| fields.get(i)).map(|s| s.trim())
        };
        let Some(id) = get("PuzzleId").filter(|s| !s.is_empty() && !s.contains(' ')) else {
            out.skipped.push(SkippedRow {
                line: number,
                reason: "missing or malformed puzzle id",
            });
            continue;
        };
        let Some(fen) = get("FEN").filter(|s| !s.is_empty()) else {
            out.skipped.push(SkippedRow {
                line: number,
                reason: "missing FEN",
            });
            continue;
        };
        let Some(moves_text) = get("Moves").filter(|s| !s.is_empty()) else {
            out.skipped.push(SkippedRow {
                line: number,
                reason: "missing move line",
            });
            continue;
        };
        let Some(rating) = get("Rating").and_then(|r| r.parse::<u32>().ok()) else {
            out.skipped.push(SkippedRow {
                line: number,
                reason: "rating is not a number",
            });
            continue;
        };
        if !(MIN_PUZZLE_RATING..=MAX_PUZZLE_RATING).contains(&rating) {
            out.skipped.push(SkippedRow {
                line: number,
                reason: "rating is outside the accepted range",
            });
            continue;
        }

        let moves: Vec<String> = moves_text
            .split_whitespace()
            .map(|m| m.to_ascii_lowercase())
            .collect();
        if moves.len() < 2 {
            out.skipped.push(SkippedRow {
                line: number,
                reason: "move line has no solution",
            });
            continue;
        }
        let mut game = match Game::from_fen(fen) {
            Ok(game) => game,
            Err(_) => {
                out.skipped.push(SkippedRow {
                    line: number,
                    reason: "FEN does not describe a legal position",
                });
                continue;
            }
        };
        if moves.iter().any(|m| game.play_uci(m).is_err()) {
            out.skipped.push(SkippedRow {
                line: number,
                reason: "move line is illegal from that position",
            });
            continue;
        }

        let mut themes: Vec<String> = get("Themes")
            .unwrap_or("")
            .split_whitespace()
            .map(|t| t.to_ascii_lowercase())
            .collect();
        themes.sort();
        themes.dedup();
        let game_url = get("GameUrl").filter(|s| !s.is_empty()).map(str::to_string);

        out.puzzles.push(PuzzleRecord {
            id: id.to_string(),
            fen: fen.to_string(),
            moves,
            rating,
            themes,
            game_url,
        });
    }
    out
}

fn themes_to_text(themes: &[String]) -> String {
    themes.join(" ")
}

fn text_to_themes(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_string).collect()
}

#[allow(dead_code)] // consumed by the puzzle trainer in the next work package; unit tests exercise it now.
impl Db {
    /// Insert or refresh a batch of parsed puzzles.
    ///
    /// Callers stream the export in [`IMPORT_CHUNK`] batches on a worker, so
    /// the bank is written in bounded transactions and the interface thread
    /// never touches the file.
    pub fn import_puzzles(&self, puzzles: &[PuzzleRecord]) -> Result<usize> {
        if puzzles.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO puzzles (id, fen, moves, rating, themes, game_url)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(id) DO UPDATE SET
                     fen = excluded.fen,
                     moves = excluded.moves,
                     rating = excluded.rating,
                     themes = excluded.themes,
                     game_url = excluded.game_url",
            )?;
            for puzzle in puzzles {
                stmt.execute(params![
                    puzzle.id,
                    puzzle.fen,
                    puzzle.moves.join(" "),
                    puzzle.rating as i64,
                    themes_to_text(&puzzle.themes),
                    puzzle.game_url,
                ])?;
            }
        }
        tx.commit()?;
        Ok(puzzles.len())
    }

    /// Read one puzzle by id.
    pub fn puzzle(&self, id: &str) -> Result<Option<PuzzleRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, fen, moves, rating, themes, game_url FROM puzzles WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let moves: String = row.get(2)?;
        let themes: String = row.get(4)?;
        Ok(Some(PuzzleRecord {
            id: row.get(0)?,
            fen: row.get(1)?,
            moves: moves.split_whitespace().map(str::to_string).collect(),
            rating: row.get::<_, i64>(3)?.max(0) as u32,
            themes: text_to_themes(&themes),
            game_url: row.get(5)?,
        }))
    }

    /// Pick the next unsolved puzzle for a profile, closest to `target`.
    ///
    /// The filter, the theme match and the solved-exclusion all run in SQLite
    /// against the rating and theme indexes, so a large bank is never loaded.
    /// `theme` uses the stored space separated theme keys.
    pub fn next_puzzle(
        &self,
        profile_id: i64,
        theme: Option<&str>,
        band: (u32, u32),
        target: u32,
    ) -> Result<Option<PuzzleRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.fen, p.moves, p.rating, p.themes, p.game_url
             FROM puzzles p
             WHERE p.rating BETWEEN ?2 AND ?3
               AND (?4 IS NULL OR instr(' ' || p.themes || ' ', ?5) > 0)
               AND NOT EXISTS (
                   SELECT 1 FROM puzzle_attempts a
                   WHERE a.profile_id = ?1 AND a.puzzle_id = p.id AND a.solved = 1
               )
             ORDER BY ABS(p.rating - ?6), p.popularity DESC, p.id
             LIMIT 1",
        )?;
        let needle = theme.map(|t| format!(" {} ", t.trim()));
        let mut rows = stmt.query(params![
            profile_id,
            band.0 as i64,
            band.1 as i64,
            theme,
            needle,
            target as i64,
        ])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let moves: String = row.get(2)?;
        let themes: String = row.get(4)?;
        Ok(Some(PuzzleRecord {
            id: row.get(0)?,
            fen: row.get(1)?,
            moves: moves.split_whitespace().map(str::to_string).collect(),
            rating: row.get::<_, i64>(3)?.max(0) as u32,
            themes: text_to_themes(&themes),
            game_url: row.get(5)?,
        }))
    }

    /// Record one attempt and fold it into every theme of the puzzle.
    ///
    /// The row is scoped by profile, and the theme totals are derived from the
    /// stored puzzle, so a caller cannot credit a theme the puzzle lacks.
    pub fn record_puzzle_attempt(
        &self,
        profile_id: i64,
        puzzle_id: &str,
        solved: bool,
        duration_ms: Option<u32>,
        theme: Option<&str>,
    ) -> Result<()> {
        let themes: String = self.conn.query_row(
            "SELECT themes FROM puzzles WHERE id = ?1",
            params![puzzle_id],
            |r| r.get(0),
        )?;
        let at = now();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO puzzle_attempts (profile_id, puzzle_id, solved, duration_ms, attempted_at, theme)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                profile_id,
                puzzle_id,
                solved as i64,
                duration_ms.map(|d| d as i64),
                at,
                theme,
            ],
        )?;
        let credits: Vec<String> = match theme {
            Some(one) if text_to_themes(&themes).iter().any(|t| t == one) => vec![one.to_string()],
            Some(_) => Vec::new(),
            None => text_to_themes(&themes),
        };
        {
            let mut stmt = tx.prepare(
                "INSERT INTO puzzle_stats (profile_id, theme, attempts, solved, rating, updated_at)
                 VALUES (?1, ?2, 1, ?3, 1200, ?4)
                 ON CONFLICT(profile_id, theme) DO UPDATE SET
                     attempts = puzzle_stats.attempts + 1,
                     solved = puzzle_stats.solved + excluded.solved,
                     updated_at = excluded.updated_at",
            )?;
            for theme in credits {
                stmt.execute(params![profile_id, theme, solved as i64, at])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Theme totals for one profile, most attempted first.
    pub fn puzzle_theme_stats(&self, profile_id: i64) -> Result<Vec<ThemeStats>> {
        let mut stmt = self.conn.prepare(
            "SELECT theme, attempts, solved, rating FROM puzzle_stats
             WHERE profile_id = ?1
             ORDER BY attempts DESC, theme",
        )?;
        let rows = stmt.query_map(params![profile_id], |r| {
            Ok(ThemeStats {
                theme: r.get(0)?,
                attempts: r.get::<_, i64>(1)?.max(0) as u32,
                solved: r.get::<_, i64>(2)?.max(0) as u32,
                rating: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Completed attempts for one profile, used by the Puzzles header.
    pub fn puzzle_summary(&self, profile_id: i64) -> Result<PuzzleSummary> {
        let (attempts, solved): (i64, i64) = self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(solved), 0) FROM puzzle_attempts WHERE profile_id = ?1",
            params![profile_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(PuzzleSummary {
            attempts: attempts.max(0) as u32,
            solved: solved.max(0) as u32,
        })
    }

    /// How many distinct puzzles this profile has solved.
    pub fn solved_puzzle_count(&self, profile_id: i64) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(DISTINCT puzzle_id) FROM puzzle_attempts
             WHERE profile_id = ?1 AND solved = 1",
            params![profile_id],
            |r| r.get(0),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str =
        "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags";
    const KINGS: &str = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";

    fn sample() -> String {
        format!(
            "{HEADER}\n\
             00sHx,{KINGS},e2e4 e8e7 e4e5,1250,80,90,1200,mate mateIn1,https://lichess.org/abcd,Italian_Game\n\
             00sHy,{KINGS},e2e3 e8d7,900,80,70,800,endgame,,"
        )
    }

    fn db() -> (Db, i64) {
        let db = Db::open_in_memory().expect("open");
        let profile = db.create_profile("Tester", "").expect("profile");
        (db, profile)
    }

    #[test]
    fn a_valid_export_parses_into_bank_rows() {
        let parse = parse_puzzle_csv(&sample());
        assert!(parse.skipped.is_empty(), "{:?}", parse.skipped);
        assert_eq!(parse.puzzles.len(), 2);
        let first = &parse.puzzles[0];
        assert_eq!(first.id, "00sHx");
        assert_eq!(first.setup_move(), Some("e2e4"));
        assert_eq!(first.solution(), &["e8e7".to_string(), "e4e5".to_string()]);
        assert_eq!(
            first.themes,
            vec!["mate".to_string(), "matein1".to_string()]
        );
        assert_eq!(first.game_url.as_deref(), Some("https://lichess.org/abcd"));
        assert!(parse.puzzles[1].game_url.is_none());
    }

    #[test]
    fn corrupt_rows_are_skipped_with_a_reason_and_do_not_stop_the_file() {
        let csv = format!(
            "{HEADER}\n\
             good,{KINGS},e2e4 e8e7,900,80,70,800,endgame,,\n\
             ,{KINGS},e2e4 e8e7,900,80,70,800,endgame,,\n\
             badfen,not-a-fen,e2e4 e8e7,900,80,70,800,endgame,,\n\
             illegal,{KINGS},e2e9 e8e7,900,80,70,800,endgame,,\n\
             lowrated,{KINGS},e2e4 e8e7,100,80,70,800,endgame,,\n\
             single,{KINGS},e2e4,900,80,70,800,endgame,,"
        );
        let parse = parse_puzzle_csv(&csv);
        assert_eq!(parse.puzzles.len(), 1, "{:?}", parse.skipped);
        let reasons: Vec<&str> = parse.skipped.iter().map(|s| s.reason).collect();
        assert_eq!(reasons.len(), 5, "{reasons:?}");
        assert!(reasons.contains(&"missing or malformed puzzle id"));
        assert!(reasons.contains(&"FEN does not describe a legal position"));
        assert!(reasons.contains(&"move line is illegal from that position"));
        assert!(reasons.contains(&"rating is outside the accepted range"));
        assert!(reasons.contains(&"move line has no solution"));
    }

    #[test]
    fn a_file_without_the_puzzle_columns_is_rejected_once() {
        let parse = parse_puzzle_csv("id,fem,moves\n1,2,3\n");
        assert!(parse.puzzles.is_empty());
        assert_eq!(parse.skipped.len(), 1);
        assert_eq!(parse.skipped[0].line, 1);
    }

    #[test]
    fn importing_twice_refreshes_rows_instead_of_duplicating_them() {
        let (db, _) = db();
        let parse = parse_puzzle_csv(&sample());
        assert_eq!(db.import_puzzles(&parse.puzzles).expect("import"), 2);
        assert_eq!(db.puzzle_count().expect("count"), 2);
        assert_eq!(db.import_puzzles(&parse.puzzles).expect("reimport"), 2);
        assert_eq!(db.puzzle_count().expect("count"), 2);

        let stored = db.puzzle("00sHx").expect("read").expect("row");
        assert_eq!(stored.rating, 1250);
        assert!(stored.has_theme("mate"));
        assert_eq!(
            stored.moves,
            vec!["e2e4".to_string(), "e8e7".to_string(), "e4e5".to_string()]
        );
    }

    #[test]
    fn the_next_puzzle_follows_theme_band_and_solved_state() {
        let (db, profile) = db();
        db.import_puzzles(&parse_puzzle_csv(&sample()).puzzles)
            .expect("import");

        let any = db
            .next_puzzle(profile, None, (400, 4000), 900)
            .expect("query")
            .expect("puzzle");
        assert_eq!(any.id, "00sHy", "closest rating to the target wins");

        let themed = db
            .next_puzzle(profile, Some("mate"), (400, 4000), 1000)
            .expect("query")
            .expect("puzzle");
        assert_eq!(themed.id, "00sHx");

        assert!(
            db.next_puzzle(profile, Some("fork"), (400, 4000), 1000)
                .expect("query")
                .is_none()
        );

        db.record_puzzle_attempt(profile, "00sHy", true, Some(4200), None)
            .expect("attempt");
        let after = db
            .next_puzzle(profile, None, (400, 4000), 900)
            .expect("query")
            .expect("puzzle");
        assert_eq!(after.id, "00sHx", "a solved puzzle is not offered again");
    }

    #[test]
    fn attempts_credit_the_puzzles_own_themes_and_stay_with_their_profile() {
        let (db, profile) = db();
        let other = db.create_profile("Other", "").expect("second profile");
        db.import_puzzles(&parse_puzzle_csv(&sample()).puzzles)
            .expect("import");

        db.record_puzzle_attempt(profile, "00sHx", true, Some(9000), None)
            .expect("attempt");
        db.record_puzzle_attempt(profile, "00sHx", false, None, Some("matein1"))
            .expect("attempt");
        // A theme the puzzle does not carry is not credited anywhere.
        db.record_puzzle_attempt(profile, "00sHx", true, None, Some("fork"))
            .expect("attempt");

        let stats = db.puzzle_theme_stats(profile).expect("stats");
        let mate = stats.iter().find(|s| s.theme == "mate").expect("mate row");
        assert_eq!(mate.attempts, 1);
        assert_eq!(mate.solved, 1);
        assert_eq!(mate.accuracy(), Some(100.0));
        let mate_in_one = stats
            .iter()
            .find(|s| s.theme == "matein1")
            .expect("matein1 row");
        assert_eq!(mate_in_one.attempts, 2);
        assert_eq!(mate_in_one.solved, 1);
        assert_eq!(mate_in_one.accuracy(), Some(50.0));
        assert!(!stats.iter().any(|s| s.theme == "fork"));

        let summary = db.puzzle_summary(profile).expect("summary");
        assert_eq!(summary.attempts, 3);
        assert_eq!(summary.solved, 2);
        assert_eq!(db.solved_puzzle_count(profile).expect("distinct"), 1);

        assert_eq!(
            db.puzzle_summary(other).expect("other summary"),
            PuzzleSummary::default()
        );
        assert!(
            db.puzzle_theme_stats(other)
                .expect("other stats")
                .is_empty()
        );
        assert_eq!(db.solved_puzzle_count(other).expect("other distinct"), 0);
    }

    #[test]
    fn attempts_for_an_unknown_puzzle_are_refused() {
        let (db, profile) = db();
        assert!(
            db.record_puzzle_attempt(profile, "missing", true, None, None)
                .is_err()
        );
    }
}
