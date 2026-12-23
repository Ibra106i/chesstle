//! Puzzle bank storage and the F32 puzzle trainer state.
//!
//! The `puzzles` table stores the Lichess puzzle format: `moves` is a space
//! separated UCI line whose first move is the opponent's setup move and whose
//! remaining moves are the accepted solution. The FEN is the position *before*
//! that setup move. This module fills the table from a published CSV export,
//! reads puzzles back by index (never loading the bank into memory), and keeps
//! the per-profile personal rating, streak, theme accuracy and band mastery.
//!
//! ALL rating and selection rules come from [`crate::learn::puzzles`]; nothing
//! here invents a second version of them.

use std::collections::BTreeMap;

use anyhow::Result;
use rusqlite::{OptionalExtension, Row, params};

use super::{Db, now};
#[cfg(test)]
use crate::chess_core::Game;
use crate::learn::puzzles::{
    self, DailyResult, EloResult, MASTERY_ACCURACY, MASTERY_WINDOW, RushScore,
};

/// Header aliases accepted for the play count column.
#[cfg(test)]
const PLAY_COUNT_ALIASES: [&str; 2] = ["NbPlays", "NumberOfPlays"];

/// The smallest rating a stored puzzle may claim. The published export starts
/// at 400; anything outside this window is a corrupt row, not a hard puzzle.
pub const MIN_PUZZLE_RATING: u32 = 400;
/// The largest rating a stored puzzle may claim.
pub const MAX_PUZZLE_RATING: u32 = 4000;

/// How many rows a caller should hand to [`Db::import_puzzles`] at once so a
/// large export streams instead of becoming one long transaction.
pub const IMPORT_CHUNK: usize = 500;

/// One stored puzzle, as read back from the bank.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PuzzleRecord {
    pub id: String,
    pub fen: String,
    /// UCI line. Index 0 is the opponent's setup move, the rest is the solution.
    pub moves: Vec<String>,
    pub rating: u32,
    pub rating_deviation: u32,
    pub popularity: u32,
    pub themes: Vec<String>,
    /// Lower-cased opening tag words from the export, joined by single spaces
    /// in storage so an opening filter is a simple substring match.
    pub opening_tags: Vec<String>,
    pub game_url: Option<String>,
}

impl PuzzleRecord {
    /// The opponent's setup move that is played before the solver starts.
    #[cfg(test)]
    pub fn setup_move(&self) -> Option<&str> {
        self.moves.first().map(String::as_str)
    }

    /// The solution the solver has to find, in order.
    #[cfg(test)]
    pub fn solution(&self) -> &[String] {
        self.moves.get(1..).unwrap_or(&[])
    }

    /// True when the puzzle carries this theme key.
    #[cfg(test)]
    pub fn has_theme(&self, theme: &str) -> bool {
        self.themes.iter().any(|t| t == theme)
    }
}

/// A rejected CSV line, kept so an import can report what it skipped instead
/// of failing the whole file.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(test)]
pub struct SkippedRow {
    pub line: usize,
    pub reason: &'static str,
}

/// Result of parsing an export. `puzzles` is ready to insert; `skipped` names
/// every line that was dropped and why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg(test)]
pub struct PuzzleParse {
    pub puzzles: Vec<PuzzleRecord>,
    pub skipped: Vec<SkippedRow>,
}

/// Per-theme totals for one profile, read from `puzzle_stats`.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeStats {
    pub theme: String,
    pub attempts: u32,
    pub solved: u32,
    pub rating: f64,
}

impl ThemeStats {
    /// Solved share in percent, when the theme has any attempt.
    pub fn accuracy(&self) -> Option<f64> {
        (self.attempts > 0).then(|| self.solved as f64 * 100.0 / self.attempts as f64)
    }
}

/// The completed-attempt summary the Puzzles header can show without reading
/// the whole bank.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PuzzleSummary {
    pub attempts: u32,
    pub solved: u32,
}

impl PuzzleSummary {
    pub fn accuracy(&self) -> Option<f64> {
        (self.attempts > 0).then(|| self.solved as f64 * 100.0 / self.attempts as f64)
    }
}

/// Configurable mastery rule for an F43 training band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MasteryConfig {
    pub window: usize,
    pub accuracy: f64,
}

impl Default for MasteryConfig {
    fn default() -> Self {
        Self {
            window: MASTERY_WINDOW,
            accuracy: MASTERY_ACCURACY,
        }
    }
}

/// Personal puzzle profile, stored in `puzzle_profile`.
#[derive(Clone, Debug, PartialEq)]
pub struct PuzzleProfile {
    pub rating: i64,
    pub attempts: u32,
    pub solved: u32,
    pub streak: u32,
    pub best_streak: u32,
    pub theme_accuracy: BTreeMap<String, f64>,
}

impl Default for PuzzleProfile {
    fn default() -> Self {
        Self {
            rating: puzzles::round_rating(puzzles::START_RATING),
            attempts: 0,
            solved: 0,
            streak: 0,
            best_streak: 0,
            theme_accuracy: BTreeMap::new(),
        }
    }
}

/// One band's mastery state for a theme.
#[derive(Clone, Debug, PartialEq)]
pub struct BandMastery {
    pub band: usize,
    pub attempts: u32,
    pub solved: u32,
    pub recent: Vec<bool>,
    pub mastered: bool,
    pub unlocked: bool,
    pub accuracy: Option<f64>,
}

/// Filter for the F32 selector. An empty query offers every puzzle in the
/// bank within the personal rating radius.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PuzzleQuery {
    pub theme: Option<String>,
    pub opening: Option<String>,
    pub min_rating: u32,
    pub max_rating: u32,
}

impl Default for PuzzleQuery {
    fn default() -> Self {
        Self {
            theme: None,
            opening: None,
            min_rating: MIN_PUZZLE_RATING,
            max_rating: MAX_PUZZLE_RATING,
        }
    }
}

/// What one recorded standard attempt changed.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayOutcome {
    pub profile: PuzzleProfile,
    pub elo: EloResult,
    pub band: usize,
    pub band_mastered: bool,
    pub newly_mastered: bool,
}

/// Split one CSV line, honouring double quotes with doubled quote escapes.
#[cfg(test)]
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

/// Normalize the Lichess opening tags column: tags are separated by spaces in
/// the export; underscores become word separators so "Italian_Game" matches an
/// opening filter for "italian game".
#[cfg(test)]
fn parse_opening_tags(raw: &str) -> Vec<String> {
    let joined = raw
        .split_whitespace()
        .map(|t| t.replace('_', " ").to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    if joined.trim().is_empty() {
        Vec::new()
    } else {
        vec![joined]
    }
}

/// Parse a published puzzle CSV export.
///
/// The header is matched by column name, so extra columns and a different
/// order are tolerated. Every row is validated by replaying its UCI line from
/// its FEN on [`Game`], which rejects corrupt positions and illegal move
/// sequences before they reach the database.
#[cfg(test)]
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
    let has = |name: &str| columns.iter().any(|c| c == name);
    let required = [
        "PuzzleId",
        "FEN",
        "Moves",
        "Rating",
        "RatingDeviation",
        "Popularity",
        "Themes",
    ];
    let play_count_ok = PLAY_COUNT_ALIASES.iter().any(|alias| has(alias));
    if !required.iter().all(|name| has(name)) || !play_count_ok {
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
        let rating_deviation = get("RatingDeviation")
            .and_then(|r| r.parse::<u32>().ok())
            .unwrap_or(0);
        let popularity = get("Popularity")
            .and_then(|r| r.parse::<u32>().ok())
            .unwrap_or(0);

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
        let opening_tags = parse_opening_tags(get("OpeningTags").unwrap_or(""));
        let game_url = get("GameUrl").filter(|s| !s.is_empty()).map(str::to_string);

        out.puzzles.push(PuzzleRecord {
            id: id.to_string(),
            fen: fen.to_string(),
            moves,
            rating,
            rating_deviation,
            popularity,
            themes,
            opening_tags,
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

fn record_from_row(row: &Row<'_>) -> rusqlite::Result<PuzzleRecord> {
    let moves: String = row.get(2)?;
    let themes: String = row.get(4)?;
    let opening: String = row.get(8)?;
    Ok(PuzzleRecord {
        id: row.get(0)?,
        fen: row.get(1)?,
        moves: moves.split_whitespace().map(str::to_string).collect(),
        rating: row.get::<_, i64>(3)?.max(0) as u32,
        themes: text_to_themes(&themes),
        game_url: row.get(5)?,
        rating_deviation: row.get::<_, i64>(6)?.max(0) as u32,
        popularity: row.get::<_, i64>(7)?.max(0) as u32,
        opening_tags: if opening.trim().is_empty() {
            Vec::new()
        } else {
            vec![opening]
        },
    })
}

const PUZZLE_COLUMNS: &str =
    "id, fen, moves, rating, themes, game_url, rating_deviation, popularity, opening_tags";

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
                "INSERT INTO puzzles
                    (id, fen, moves, rating, themes, game_url, rating_deviation, popularity, opening_tags)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET
                     fen = excluded.fen,
                     moves = excluded.moves,
                     rating = excluded.rating,
                     themes = excluded.themes,
                     game_url = excluded.game_url,
                     rating_deviation = excluded.rating_deviation,
                     popularity = excluded.popularity,
                     opening_tags = excluded.opening_tags",
            )?;
            for puzzle in puzzles {
                stmt.execute(params![
                    puzzle.id,
                    puzzle.fen,
                    puzzle.moves.join(" "),
                    puzzle.rating as i64,
                    themes_to_text(&puzzle.themes),
                    puzzle.game_url,
                    puzzle.rating_deviation as i64,
                    puzzle.popularity as i64,
                    puzzle.opening_tags.join(" "),
                ])?;
            }
        }
        tx.commit()?;
        Ok(puzzles.len())
    }

    /// Read one puzzle by id.
    pub fn puzzle(&self, id: &str) -> Result<Option<PuzzleRecord>> {
        let sql = format!("SELECT {PUZZLE_COLUMNS} FROM puzzles WHERE id = ?1");
        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = stmt.query(params![id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        Ok(Some(record_from_row(row)?))
    }

    /// Ensure a profile has a puzzle profile row, starting at 1500.
    pub fn ensure_puzzle_profile(&self, profile_id: i64) -> Result<PuzzleProfile> {
        // Only write when the row is missing: an unconditional INSERT OR IGNORE
        // still increments the mutation counter on every reload, which makes
        // the Puzzles screen re-query its data forever.
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM puzzle_profile WHERE profile_id = ?1)",
            params![profile_id],
            |r| r.get(0),
        )?;
        if !exists {
            self.conn.execute(
                "INSERT OR IGNORE INTO puzzle_profile (profile_id, rating, updated_at)
                 VALUES (?1, ?2, ?3)",
                params![
                    profile_id,
                    puzzles::round_rating(puzzles::START_RATING),
                    now()
                ],
            )?;
        }
        self.puzzle_profile(profile_id)
    }

    /// Read the personal puzzle profile, creating the default row if absent.
    pub fn puzzle_profile(&self, profile_id: i64) -> Result<PuzzleProfile> {
        let row = self
            .conn
            .query_row(
                "SELECT rating, attempts, solved, streak, best_streak, theme_accuracy_json
                 FROM puzzle_profile WHERE profile_id = ?1",
                params![profile_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, String>(5)?,
                    ))
                },
            )
            .optional()?;
        let Some((rating, attempts, solved, streak, best_streak, json)) = row else {
            return self.ensure_puzzle_profile(profile_id);
        };
        Ok(PuzzleProfile {
            rating,
            attempts: attempts.max(0) as u32,
            solved: solved.max(0) as u32,
            streak: streak.max(0) as u32,
            best_streak: best_streak.max(0) as u32,
            theme_accuracy: puzzles::parse_theme_accuracy(&json),
        })
    }

    /// Read the configurable band mastery rule for a profile from settings.
    pub fn mastery_config(&self, profile_id: i64) -> MasteryConfig {
        let window = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE profile_id = ?1 AND key = 'puzzles.mastery_window'",
                params![profile_id],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .map(|w| w.clamp(1, 100))
            .unwrap_or(MASTERY_WINDOW);
        let accuracy = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE profile_id = ?1 AND key = 'puzzles.mastery_accuracy'",
                params![profile_id],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|a| a.is_finite())
            .map(|a| a.clamp(0.5, 1.0))
            .unwrap_or(MASTERY_ACCURACY);
        MasteryConfig { window, accuracy }
    }

    /// Pick the next puzzle for a profile (F32).
    ///
    /// Only puzzles inside the personal rating radius are considered, any
    /// theme with accuracy under 60 percent is weighted twice, and puzzles
    /// attempted inside the last 30 days are excluded. Ranking is computed
    /// from the pure [`puzzles::selection_score`].
    pub fn select_puzzle(
        &self,
        profile_id: i64,
        query: &PuzzleQuery,
        now: i64,
    ) -> Result<Option<PuzzleRecord>> {
        let profile = self.puzzle_profile(profile_id)?;
        let lo = query.min_rating.min(query.max_rating);
        let hi = query.max_rating.max(query.min_rating);
        let target = profile.rating.clamp(lo as i64, hi as i64) as u32;
        let radius = puzzles::SELECT_RADIUS;
        let from = target.saturating_sub(radius).max(lo);
        let to = target.saturating_add(radius).min(hi);
        let cutoff = now - puzzles::REPEAT_WINDOW_DAYS * puzzles::DAY_SECS;
        let theme_needle = query
            .theme
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(|t| format!(" {} ", t.to_ascii_lowercase()));
        let opening = query
            .opening
            .as_deref()
            .map(|o| o.trim().replace('_', " ").to_ascii_lowercase())
            .filter(|o| !o.is_empty());

        let sql = format!(
            "SELECT {PUZZLE_COLUMNS} FROM puzzles p
             WHERE p.rating BETWEEN ?2 AND ?3
               AND (?4 IS NULL OR instr(' ' || lower(p.themes) || ' ', ?4) > 0)
               AND (?5 IS NULL OR instr(lower(p.opening_tags), ?5) > 0)
               AND NOT EXISTS (
                   SELECT 1 FROM puzzle_attempts a
                   WHERE a.profile_id = ?1 AND a.puzzle_id = p.id
                     AND a.source = 'standard' AND a.attempted_at > ?6
               )
             ORDER BY p.popularity DESC, p.rating, p.id
             LIMIT 800"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let candidates = stmt
            .query_map(
                params![
                    profile_id,
                    from as i64,
                    to as i64,
                    theme_needle,
                    opening,
                    cutoff
                ],
                record_from_row,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let best = candidates.into_iter().max_by(|a, b| {
            let score = |p: &PuzzleRecord| {
                puzzles::selection_score(
                    p.rating,
                    target as f64,
                    &p.themes,
                    &profile.theme_accuracy,
                    p.popularity,
                )
            };
            score(a)
                .total_cmp(&score(b))
                .then_with(|| a.popularity.cmp(&b.popularity))
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(best)
    }

    /// Record one completed standard puzzle attempt: write the attempt, credit
    /// the puzzle's themes, update the Elo-style rating and streak, refresh the
    /// theme accuracy map and mark band mastery when the rule is met.
    #[allow(clippy::too_many_arguments)]
    pub fn record_puzzle_result(
        &self,
        profile_id: i64,
        puzzle_id: &str,
        solved: bool,
        attempted_move: Option<&str>,
        duration_ms: Option<u32>,
        now: i64,
        mastery: MasteryConfig,
    ) -> Result<PlayOutcome> {
        let puzzle = self
            .puzzle(puzzle_id)?
            .ok_or_else(|| anyhow::anyhow!("unknown puzzle"))?;
        let profile = self.puzzle_profile(profile_id)?;
        let attempts_before = profile.attempts;
        let rating_before = profile.rating;
        let updated = puzzles::update_rating(
            rating_before as f64,
            puzzle.rating as f64,
            solved,
            attempts_before,
        );
        let rating_after = puzzles::round_rating(updated);
        let elo = EloResult {
            rating_before,
            rating_after,
            attempts_after: attempts_before.saturating_add(1),
        };
        let streak = if solved {
            profile.streak.saturating_add(1)
        } else {
            0
        };
        let best_streak = profile.best_streak.max(streak);
        let attempts = profile.attempts.saturating_add(1);
        let solved_total = profile.solved.saturating_add(u32::from(solved));

        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO puzzle_attempts
                (profile_id, puzzle_id, solved, duration_ms, attempted_at, theme, attempted_move, source)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, 'standard')",
            params![
                profile_id,
                puzzle_id,
                solved as i64,
                duration_ms.map(|d| d as i64),
                now,
                attempted_move,
            ],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO puzzle_stats (profile_id, theme, attempts, solved, rating, updated_at)
                 VALUES (?1, ?2, 1, ?3, 1200, ?4)
                 ON CONFLICT(profile_id, theme) DO UPDATE SET
                     attempts = puzzle_stats.attempts + 1,
                     solved = puzzle_stats.solved + excluded.solved,
                     updated_at = excluded.updated_at",
            )?;
            for theme in &puzzle.themes {
                stmt.execute(params![profile_id, theme, solved as i64, now])?;
            }
        }
        // Recompute the theme accuracy map from all stored totals so it can
        // never drift from the theme table.
        let mut accuracy: BTreeMap<String, f64> = BTreeMap::new();
        {
            let mut stmt = tx.prepare(
                "SELECT theme, attempts, solved FROM puzzle_stats WHERE profile_id = ?1",
            )?;
            let rows = stmt.query_map(params![profile_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?.max(0) as u32,
                    r.get::<_, i64>(2)?.max(0) as u32,
                ))
            })?;
            for row in rows {
                let (theme, att, sol) = row?;
                if att > 0 {
                    accuracy.insert(theme, sol as f64 * 100.0 / att as f64);
                }
            }
        }
        let accuracy_json = puzzles::encode_theme_accuracy(&accuracy);
        tx.execute(
            "UPDATE puzzle_profile
             SET rating = ?2, attempts = ?3, solved = ?4, streak = ?5,
                 best_streak = ?6, theme_accuracy_json = ?7, updated_at = ?8
             WHERE profile_id = ?1",
            params![
                profile_id,
                rating_after,
                attempts as i64,
                solved_total as i64,
                streak as i64,
                best_streak as i64,
                accuracy_json,
                now,
            ],
        )?;

        let band = puzzles::band_for_rating(puzzle.rating);
        let band_theme = puzzle
            .themes
            .first()
            .cloned()
            .unwrap_or_else(|| "mixed".to_string());
        let existing: Option<(i64, i64, String, i64)> = tx
            .query_row(
                "SELECT attempts, solved, recent_json, mastered FROM puzzle_band_mastery
                 WHERE profile_id = ?1 AND theme = ?2 AND band = ?3",
                params![profile_id, band_theme, band as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let (mut b_attempts, mut b_solved, mut recent, was_mastered) = match existing {
            Some((a, s, json, m)) => (
                a.max(0) as u32,
                s.max(0) as u32,
                puzzles::parse_recent(&json),
                m != 0,
            ),
            None => (0, 0, Vec::new(), false),
        };
        b_attempts = b_attempts.saturating_add(1);
        b_solved = b_solved.saturating_add(u32::from(solved));
        puzzles::push_recent(&mut recent, solved, mastery.window);
        let mastered =
            was_mastered || puzzles::band_mastered(&recent, mastery.window, mastery.accuracy);
        let newly_mastered = mastered && !was_mastered;
        tx.execute(
            "INSERT INTO puzzle_band_mastery
                (profile_id, theme, band, attempts, solved, recent_json, mastered, mastered_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(profile_id, theme, band) DO UPDATE SET
                attempts = excluded.attempts,
                solved = excluded.solved,
                recent_json = excluded.recent_json,
                mastered = excluded.mastered,
                mastered_at = COALESCE(puzzle_band_mastery.mastered_at, excluded.mastered_at),
                updated_at = excluded.updated_at",
            params![
                profile_id,
                band_theme,
                band as i64,
                b_attempts as i64,
                b_solved as i64,
                puzzles::encode_recent(&recent),
                mastered as i64,
                if newly_mastered { Some(now) } else { None },
                now,
            ],
        )?;
        tx.commit()?;

        Ok(PlayOutcome {
            profile: PuzzleProfile {
                rating: rating_after,
                attempts,
                solved: solved_total,
                streak,
                best_streak,
                theme_accuracy: accuracy,
            },
            elo,
            band,
            band_mastered: mastered,
            newly_mastered,
        })
    }

    /// Per-band mastery for one theme. Band 0 is always unlocked; each later
    /// band unlocks once the previous band is mastered. A mastered band stays
    /// mastered even if recent results dip.
    pub fn band_mastery(
        &self,
        profile_id: i64,
        theme: &str,
        mastery: MasteryConfig,
    ) -> Result<Vec<BandMastery>> {
        let mut rows: BTreeMap<usize, (u32, u32, Vec<bool>, bool)> = BTreeMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT band, attempts, solved, recent_json, mastered
                 FROM puzzle_band_mastery WHERE profile_id = ?1 AND theme = ?2",
            )?;
            let list = stmt.query_map(params![profile_id, theme], |r| {
                Ok((
                    r.get::<_, i64>(0)?.max(0) as usize,
                    r.get::<_, i64>(1)?.max(0) as u32,
                    r.get::<_, i64>(2)?.max(0) as u32,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)? != 0,
                ))
            })?;
            for row in list {
                let (band, attempts, solved, json, mastered) = row?;
                rows.insert(
                    band,
                    (attempts, solved, puzzles::parse_recent(&json), mastered),
                );
            }
        }
        let mut out = Vec::with_capacity(puzzles::BAND_LABELS.len());
        let mut previous_mastered = false;
        for band in 0..puzzles::BAND_LABELS.len() {
            let (attempts, solved, recent, mastered) =
                rows.remove(&band).unwrap_or((0, 0, Vec::new(), false));
            let rule_met =
                mastered || puzzles::band_mastered(&recent, mastery.window, mastery.accuracy);
            let unlocked = band == 0 || previous_mastered;
            out.push(BandMastery {
                band,
                attempts,
                solved,
                recent,
                mastered: rule_met,
                unlocked,
                accuracy: (attempts > 0).then(|| solved as f64 * 100.0 / attempts as f64),
            });
            previous_mastered = rule_met;
        }
        Ok(out)
    }

    /// The first unlocked band that is not mastered for a theme.
    pub fn current_band(
        &self,
        profile_id: i64,
        theme: &str,
        mastery: MasteryConfig,
    ) -> Result<usize> {
        let bands = self.band_mastery(profile_id, theme, mastery)?;
        Ok(bands
            .iter()
            .find(|b| b.unlocked && !b.mastered)
            .map(|b| b.band)
            .unwrap_or(puzzles::BAND_LABELS.len() - 1))
    }

    /// Record one attempt and fold it into every theme of the puzzle.
    ///
    /// Kept as the lower-level attempt recorder; the F32 screen uses
    /// [`Db::record_puzzle_result`] so the rating and streak also update.
    #[cfg(test)]
    pub fn record_puzzle_attempt(
        &self,
        profile_id: i64,
        puzzle_id: &str,
        solved: bool,
        duration_ms: Option<u32>,
        theme: Option<&str>,
    ) -> Result<()> {
        let themes_text: String = self.conn.query_row(
            "SELECT themes FROM puzzles WHERE id = ?1",
            params![puzzle_id],
            |r| r.get(0),
        )?;
        let at = now();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO puzzle_attempts (profile_id, puzzle_id, solved, duration_ms, attempted_at, theme, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'standard')",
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
            Some(one) if text_to_themes(&themes_text).iter().any(|t| t == one) => {
                vec![one.to_string()]
            }
            Some(_) => Vec::new(),
            None => text_to_themes(&themes_text),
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

    /// Completed standard attempts for one profile, used by the Puzzles header.
    pub fn puzzle_summary(&self, profile_id: i64) -> Result<PuzzleSummary> {
        let (attempts, solved): (i64, i64) = self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(solved), 0) FROM puzzle_attempts
             WHERE profile_id = ?1 AND source = 'standard'",
            params![profile_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(PuzzleSummary {
            attempts: attempts.max(0) as u32,
            solved: solved.max(0) as u32,
        })
    }

    /// The most recent standard puzzle results for one profile, oldest
    /// first, capped at `limit`. Used by the Puzzles progress strip when
    /// there is no next rating band left to climb.
    pub fn puzzle_recent_results(&self, profile_id: i64, limit: usize) -> Result<Vec<bool>> {
        let limit = limit.clamp(1, 100) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT solved FROM puzzle_attempts
             WHERE profile_id = ?1 AND source = 'standard'
             ORDER BY attempted_at DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![profile_id, limit], |r| {
            Ok(r.get::<_, i64>(0)? != 0)
        })?;
        let mut results = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        results.reverse();
        Ok(results)
    }

    /// How many distinct puzzles this profile has solved.
    #[cfg(test)]
    pub fn solved_puzzle_count(&self, profile_id: i64) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(DISTINCT puzzle_id) FROM puzzle_attempts
             WHERE profile_id = ?1 AND solved = 1 AND source = 'standard'",
            params![profile_id],
            |r| r.get(0),
        )?)
    }

    /// Select the next Rush puzzle near `target_rating`, skipping ids already
    /// used in this run. Deterministic order keeps tests reproducible.
    pub fn select_rush_puzzle(
        &self,
        target_rating: f64,
        exclude: &[String],
    ) -> Result<Option<PuzzleRecord>> {
        let center = target_rating.round().clamp(400.0, 4000.0) as i64;
        let radius = i64::from(puzzles::SELECT_RADIUS);
        let excluded = if exclude.is_empty() {
            "''".to_string()
        } else {
            exclude
                .iter()
                .map(|id| format!("'{}'", id.replace('\'', "''")))
                .collect::<Vec<_>>()
                .join(",")
        };
        let sql = format!(
            "SELECT {PUZZLE_COLUMNS} FROM puzzles
             WHERE rating BETWEEN ?1 AND ?2 AND id NOT IN ({excluded})
             ORDER BY ABS(rating - ?3), id
             LIMIT 1"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = stmt.query(params![(center - radius).max(0), center + radius, center])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        Ok(Some(record_from_row(row)?))
    }

    /// Insert one Rush high score and return the profile's best score for the
    /// same time control.
    pub fn save_rush_score(
        &self,
        profile_id: i64,
        seconds: u32,
        score: u32,
        puzzles: u32,
        strikes: u8,
    ) -> Result<u32> {
        self.conn.execute(
            "INSERT INTO puzzle_rush_scores
                (profile_id, seconds, score, puzzles, strikes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                profile_id,
                seconds as i64,
                score as i64,
                puzzles as i64,
                strikes as i64,
                now(),
            ],
        )?;
        let best = self.conn.query_row(
            "SELECT COALESCE(MAX(score), 0) FROM puzzle_rush_scores
                 WHERE profile_id = ?1 AND seconds = ?2",
            params![profile_id, seconds as i64],
            |r| r.get::<_, i64>(0),
        )?;
        Ok(best.max(0) as u32)
    }

    /// Per-profile Rush high-score table for one time control, best first.
    pub fn rush_high_scores(
        &self,
        profile_id: i64,
        seconds: u32,
        limit: u32,
    ) -> Result<Vec<RushScore>> {
        let mut stmt = self.conn.prepare(
            "SELECT seconds, score, puzzles, strikes, created_at
             FROM puzzle_rush_scores
             WHERE profile_id = ?1 AND seconds = ?2
             ORDER BY score DESC, created_at ASC, id ASC LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![profile_id, seconds as i64, limit as i64], |r| {
            Ok(RushScore {
                seconds: r.get::<_, i64>(0)?.max(0) as u32,
                score: r.get::<_, i64>(1)?.max(0) as u32,
                puzzles: r.get::<_, i64>(2)?.max(0) as u32,
                strikes: r.get::<_, i64>(3)?.clamp(0, 255) as u8,
                created_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Pick the deterministic Daily puzzle for a date and rating band.
    /// Candidates are ordered by id so every profile with the same band sees
    /// the same puzzle on the same date.
    pub fn select_daily_puzzle(&self, day: &str, band: usize) -> Result<Option<PuzzleRecord>> {
        let (lo, hi) = puzzles::band_bounds(band);
        let ids: Vec<String> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id FROM puzzles WHERE rating BETWEEN ?1 AND ?2 ORDER BY id")?;
            let rows = stmt.query_map(params![lo as i64, hi as i64], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let Some(index) = puzzles::daily_index(day, band, ids.len()) else {
            return Ok(None);
        };
        self.puzzle(&ids[index])
    }

    /// Record or refresh the profile's Daily result for a date and band.
    pub fn save_daily_result(
        &self,
        profile_id: i64,
        day: &str,
        band: usize,
        puzzle_id: &str,
        solved: bool,
        duration_ms: u32,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO puzzle_daily_results
                (profile_id, day, band, puzzle_id, solved, duration_ms, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(profile_id, day, band) DO UPDATE SET
                puzzle_id = excluded.puzzle_id,
                solved = excluded.solved,
                duration_ms = excluded.duration_ms,
                completed_at = excluded.completed_at",
            params![
                profile_id,
                day,
                band as i64,
                puzzle_id,
                solved as i64,
                duration_ms as i64,
                now(),
            ],
        )?;
        Ok(())
    }

    /// Read a profile's stored Daily result.
    pub fn daily_result(
        &self,
        profile_id: i64,
        day: &str,
        band: usize,
    ) -> Result<Option<DailyResult>> {
        self.conn
            .query_row(
                "SELECT day, band, puzzle_id, solved, duration_ms, completed_at
                 FROM puzzle_daily_results
                 WHERE profile_id = ?1 AND day = ?2 AND band = ?3",
                params![profile_id, day, band as i64],
                |r| {
                    Ok(DailyResult {
                        day: r.get(0)?,
                        band: r.get::<_, i64>(1)?.max(0) as usize,
                        puzzle_id: r.get(2)?,
                        solved: r.get::<_, i64>(3)? != 0,
                        duration_ms: r.get::<_, i64>(4)?.max(0) as u32,
                        completed_at: r.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    /// The Lichess theme keys actually present in the bank, for filter chips.
    #[cfg(test)]
    pub fn puzzle_bank_count_by_theme(&self, theme: &str) -> Result<i64> {
        let needle = format!(" {} ", theme.to_ascii_lowercase());
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM puzzles WHERE instr(' ' || lower(themes) || ' ', ?1) > 0",
            params![needle],
            |r| r.get(0),
        )?)
    }
}

/// Bundled puzzle pack file name under `assets/puzzles/`.
pub const PACK_FILE: &str = "lichess_db_puzzle.sqlite";

/// Metadata recorded by `tools/build_puzzle_pack.rs` inside a pack file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackMeta {
    pub version: String,
    pub label: String,
    pub source: String,
    pub built_at: String,
    pub rows: u64,
    pub matched: u64,
    pub limit: u64,
    pub min_popularity: u32,
    pub min_plays: u32,
    pub max_deviation: u32,
    pub strategy: String,
}

/// True when the pack label marks it as a sample rather than the full export.
impl PackMeta {
    pub fn is_sample(&self) -> bool {
        self.label.to_ascii_uppercase().starts_with("SAMPLE")
    }
}

/// What one pack import did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackImport {
    pub meta: PackMeta,
    pub imported: usize,
    pub already_present: bool,
}

/// Read the metadata table of a built puzzle pack.
pub fn read_pack_meta(pack_path: &std::path::Path) -> Result<PackMeta> {
    crate::ui_thread_guard!("read_pack_meta (pack file)");
    let conn = rusqlite::Connection::open_with_flags(
        pack_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut stmt = conn.prepare("SELECT key, value FROM puzzle_pack_meta")?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut meta = PackMeta::default();
    for (key, value) in rows {
        let number = || value.trim().parse::<u64>().unwrap_or(0);
        match key.as_str() {
            "version" => meta.version = value,
            "label" => meta.label = value,
            "source" => meta.source = value,
            "built_at" => meta.built_at = value,
            "rows" => meta.rows = number(),
            "matched" => meta.matched = number(),
            "limit" => meta.limit = number(),
            "min_popularity" => meta.min_popularity = number() as u32,
            "min_plays" => meta.min_plays = number() as u32,
            "max_deviation" => meta.max_deviation = number() as u32,
            "strategy" => meta.strategy = value,
            _ => {}
        }
    }
    Ok(meta)
}

/// Locate the bundled puzzle pack next to the binary or in the source tree.
pub fn find_bundled_pack() -> Option<std::path::PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(std::path::Path::to_path_buf);
        for _ in 0..4 {
            let Some(current) = dir.clone() else { break };
            roots.push(current.join("assets").join("puzzles"));
            dir = current.parent().map(std::path::Path::to_path_buf);
        }
    }
    roots.push(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("puzzles"),
    );
    for root in roots {
        let candidate = root.join(PACK_FILE);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Import a built puzzle pack into the profile database, on a worker thread.
///
/// The bank is global (shared by every profile). Import streams the pack in
/// [`IMPORT_CHUNK`] batches through [`Db::import_puzzles`]; when the target
/// already holds at least the pack's row count the import is skipped, so it is
/// safe to call on every visit.
pub fn import_pack_into(
    target: &Db,
    pack_path: &std::path::Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<PackImport> {
    crate::ui_thread_guard!("import_pack_into (pack file and batches)");
    let meta = read_pack_meta(pack_path)?;
    let existing = target.puzzle_count()?;
    if existing >= meta.rows as i64 {
        progress(meta.rows, meta.rows);
        return Ok(PackImport {
            meta,
            imported: 0,
            already_present: true,
        });
    }
    let source = rusqlite::Connection::open_with_flags(
        pack_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut stmt = source.prepare(
        "SELECT id, fen, moves, rating, rating_deviation, popularity, themes, game_url, opening_tags
         FROM puzzles ORDER BY id",
    )?;
    let mut rows = stmt.query([])?;
    let mut batch: Vec<PuzzleRecord> = Vec::with_capacity(IMPORT_CHUNK);
    let mut imported = 0usize;
    let total = meta.rows.max(1);
    while let Some(row) = rows.next()? {
        let moves: String = row.get(2)?;
        let themes: String = row.get(6)?;
        let opening: String = row.get(8)?;
        let game_url: Option<String> = row.get(7)?;
        batch.push(PuzzleRecord {
            id: row.get(0)?,
            fen: row.get(1)?,
            moves: moves.split_whitespace().map(str::to_string).collect(),
            rating: row.get::<_, i64>(3)?.clamp(0, u32::MAX as i64) as u32,
            rating_deviation: row.get::<_, i64>(4)?.clamp(0, u32::MAX as i64) as u32,
            popularity: row.get::<_, i64>(5)?.clamp(0, u32::MAX as i64) as u32,
            themes: themes.split_whitespace().map(str::to_string).collect(),
            opening_tags: if opening.trim().is_empty() {
                Vec::new()
            } else {
                vec![opening]
            },
            game_url: game_url.filter(|u| !u.trim().is_empty()),
        });
        if batch.len() >= IMPORT_CHUNK {
            imported += target.import_puzzles(&batch)?;
            batch.clear();
            progress(imported as u64, total);
        }
    }
    if !batch.is_empty() {
        imported += target.import_puzzles(&batch)?;
        progress(imported as u64, total);
    }
    Ok(PackImport {
        meta,
        imported,
        already_present: false,
    })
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
             00sHx,{KINGS},e2e4 e8e7 e4e5,1550,80,90,1200,mate mateIn1,https://lichess.org/abcd,Italian_Game\n\
             00sHy,{KINGS},e2e3 e8d7,1500,80,70,800,endgame,,"
        )
    }

    fn db() -> (Db, i64) {
        let db = Db::open_in_memory().expect("open");
        let profile = db.create_profile("Tester", "").expect("profile");
        (db, profile)
    }

    fn record(puzzle: &str, moves: &[&str]) -> PuzzleRecord {
        PuzzleRecord {
            id: "p".into(),
            fen: "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1".into(),
            moves: moves.iter().map(|s| s.to_string()).collect(),
            rating: 1500,
            rating_deviation: 50,
            popularity: 90,
            themes: vec![puzzle.to_string()],
            opening_tags: Vec::new(),
            game_url: None,
        }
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
        assert_eq!(first.rating_deviation, 80);
        assert_eq!(first.popularity, 90);
        assert_eq!(first.opening_tags, vec!["italian game".to_string()]);
        assert_eq!(first.game_url.as_deref(), Some("https://lichess.org/abcd"));
        assert!(parse.puzzles[1].game_url.is_none());
        assert!(parse.puzzles[1].opening_tags.is_empty());
    }

    #[test]
    fn the_alternative_play_count_column_name_is_accepted() {
        let header = "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NumberOfPlays,Themes,GameUrl,OpeningTags";
        let csv = format!("{header}\n00sHx,{KINGS},e2e4 e8e7,1250,80,90,1200,mate,,");
        let parse = parse_puzzle_csv(&csv);
        assert!(parse.skipped.is_empty(), "{:?}", parse.skipped);
        assert_eq!(parse.puzzles.len(), 1);
        assert_eq!(parse.puzzles[0].rating, 1250);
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
        assert_eq!(stored.rating, 1550);
        assert_eq!(stored.rating_deviation, 80);
        assert_eq!(stored.popularity, 90);
        assert!(stored.has_theme("mate"));
        assert_eq!(
            stored.moves,
            vec!["e2e4".to_string(), "e8e7".to_string(), "e4e5".to_string()]
        );
    }

    #[test]
    fn the_selector_stays_near_the_rating_and_follows_filters() {
        let (db, profile) = db();
        db.import_puzzles(&parse_puzzle_csv(&sample()).puzzles)
            .expect("import");
        let now = 1_800_000_000;

        // Profile starts at 1500: the 1500 puzzle is preferred over 1550.
        let any = db
            .select_puzzle(profile, &PuzzleQuery::default(), now)
            .expect("query")
            .expect("puzzle");
        assert_eq!(any.id, "00sHy");

        let themed = db
            .select_puzzle(
                profile,
                &PuzzleQuery {
                    theme: Some("mate".into()),
                    ..PuzzleQuery::default()
                },
                now,
            )
            .expect("query")
            .expect("puzzle");
        assert_eq!(themed.id, "00sHx");

        let opening = db
            .select_puzzle(
                profile,
                &PuzzleQuery {
                    opening: Some("italian".into()),
                    ..PuzzleQuery::default()
                },
                now,
            )
            .expect("query")
            .expect("puzzle");
        assert_eq!(opening.id, "00sHx");

        assert!(
            db.select_puzzle(
                profile,
                &PuzzleQuery {
                    theme: Some("fork".into()),
                    ..PuzzleQuery::default()
                },
                now,
            )
            .expect("query")
            .is_none()
        );
    }

    #[test]
    fn a_puzzle_is_not_repeated_inside_thirty_days() {
        let (db, profile) = db();
        db.import_puzzles(&parse_puzzle_csv(&sample()).puzzles)
            .expect("import");
        let now = 1_800_000_000;
        let first = db
            .select_puzzle(profile, &PuzzleQuery::default(), now)
            .unwrap()
            .unwrap();
        assert_eq!(first.id, "00sHy");
        db.record_puzzle_attempt(profile, &first.id, false, Some(1200), None)
            .unwrap();
        let second = db
            .select_puzzle(profile, &PuzzleQuery::default(), now + 60)
            .unwrap()
            .unwrap();
        assert_eq!(second.id, "00sHx", "the attempted puzzle is excluded");
        // After the 30 day window the puzzle is offered again.
        let later = now + puzzles::REPEAT_WINDOW_DAYS * puzzles::DAY_SECS + 1;
        let again = db
            .select_puzzle(
                profile,
                &PuzzleQuery {
                    theme: Some("endgame".into()),
                    ..PuzzleQuery::default()
                },
                later,
            )
            .unwrap()
            .unwrap();
        assert_eq!(again.id, "00sHy");
    }

    #[test]
    fn weak_themes_are_weighted_twice_in_selection() {
        let (db, profile) = db();
        let mut a = record("mate", &["e2e4", "e8e7", "e4e5"]);
        a.id = "strong".into();
        a.fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1".into();
        let mut b = record("fork", &["e2e4", "e8e7", "e4e5"]);
        b.id = "weak".into();
        b.fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1".into();
        db.import_puzzles(&[a, b]).unwrap();
        db.ensure_puzzle_profile(profile).unwrap();
        db.conn
            .execute(
                "UPDATE puzzle_profile SET theme_accuracy_json = '{\"fork\":20.0,\"mate\":95.0}' WHERE profile_id = ?1",
                params![profile],
            )
            .unwrap();
        let now = 1_800_000_000;
        let pick = db
            .select_puzzle(profile, &PuzzleQuery::default(), now)
            .unwrap()
            .unwrap();
        assert_eq!(pick.id, "weak");
    }

    #[test]
    fn recording_a_result_updates_every_profile_counter_consistently() {
        let (db, profile) = db();
        db.import_puzzles(&parse_puzzle_csv(&sample()).puzzles)
            .unwrap();
        let now = 1_800_000_000;
        let out = db
            .record_puzzle_result(
                profile,
                "00sHx",
                true,
                Some("d3d8"),
                Some(1500),
                now,
                MasteryConfig::default(),
            )
            .unwrap();
        assert_eq!(out.elo.rating_before, 1500);
        assert!(out.elo.rating_after > 1500);
        assert_eq!(out.profile.attempts, 1);
        assert_eq!(out.profile.solved, 1);
        assert_eq!(out.profile.streak, 1);
        assert_eq!(out.profile.best_streak, 1);
        assert_eq!(out.band, puzzles::band_for_rating(1550));
        assert!(!out.band_mastered);
        assert_eq!(out.profile.theme_accuracy.get("mate"), Some(&100.0));
        assert_eq!(out.profile.theme_accuracy.get("matein1"), Some(&100.0));

        let stored = db.puzzle_profile(profile).unwrap();
        assert_eq!(stored.rating, out.elo.rating_after);
        assert_eq!(stored.attempts, 1);
        // The next result is a failure: streak resets but best streak stays.
        let out2 = db
            .record_puzzle_result(
                profile,
                "00sHy",
                false,
                Some("e2e4"),
                None,
                now + 5,
                MasteryConfig::default(),
            )
            .unwrap();
        assert_eq!(out2.profile.streak, 0);
        assert_eq!(out2.profile.best_streak, 1);
        assert!(out2.elo.rating_after < out.elo.rating_after);
        // The attempted move was persisted.
        let attempted: Option<String> = db
            .conn
            .query_row(
                "SELECT attempted_move FROM puzzle_attempts
                 WHERE profile_id = ?1 AND puzzle_id = '00sHy'",
                params![profile],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(attempted.as_deref(), Some("e2e4"));
        assert!(profile_isolated(&db, profile));
    }

    fn profile_isolated(db: &Db, profile: i64) -> bool {
        let other = db.create_profile("Other", "").unwrap();
        db.puzzle_profile(profile).unwrap();
        let other_profile = db.puzzle_profile(other).unwrap();
        other_profile.attempts == 0 && db.puzzle_summary(other).unwrap().attempts == 0
    }

    #[test]
    fn band_mastery_unlocks_the_next_band_at_eighty_percent_of_twenty() {
        let (db, profile) = db();
        let mut easy = record("endgame", &["e2e4", "e8e7", "e4e5"]);
        easy.id = "easy-band".into();
        easy.rating = 900;
        db.import_puzzles(&[easy]).unwrap();
        let mastery = MasteryConfig::default();
        assert_eq!(db.current_band(profile, "endgame", mastery).unwrap(), 0);
        let now = 1_800_000_000;
        // 16 of 20 in band 0 is 80 percent.
        for i in 0..20 {
            let solved = i < 16;
            let out = db
                .record_puzzle_result(profile, "easy-band", solved, None, None, now + i, mastery)
                .unwrap();
            assert_eq!(out.newly_mastered, i == 19);
        }
        let bands = db.band_mastery(profile, "endgame", mastery).unwrap();
        assert!(bands[0].mastered);
        assert!(bands[1].unlocked);
        assert!(!bands[1].mastered);
        assert_eq!(db.current_band(profile, "endgame", mastery).unwrap(), 1);
        // A mastered band stays mastered after a bad run.
        for i in 0..20 {
            db.record_puzzle_result(
                profile,
                "easy-band",
                false,
                None,
                None,
                now + 100 + i,
                mastery,
            )
            .unwrap();
        }
        let after = db.band_mastery(profile, "endgame", mastery).unwrap();
        assert!(after[0].mastered, "mastered bands lock in");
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
        assert!(
            db.record_puzzle_result(
                profile,
                "missing",
                true,
                None,
                None,
                1,
                MasteryConfig::default(),
            )
            .is_err()
        );
    }

    #[test]
    fn bank_theme_counts_follow_the_stored_themes() {
        let (db, _) = db();
        db.import_puzzles(&parse_puzzle_csv(&sample()).puzzles)
            .unwrap();
        assert_eq!(db.puzzle_bank_count_by_theme("mate").unwrap(), 1);
        assert_eq!(db.puzzle_bank_count_by_theme("matein1").unwrap(), 1);
        assert_eq!(db.puzzle_bank_count_by_theme("fork").unwrap(), 0);
    }

    #[test]
    fn mastery_configuration_is_read_from_settings_with_bounds() {
        let (db, profile) = db();
        let default = db.mastery_config(profile);
        assert_eq!(default.window, 20);
        assert!((default.accuracy - 0.8).abs() < 1e-9);
        db.conn
            .execute(
                "INSERT INTO settings (profile_id, key, value) VALUES (?1, 'puzzles.mastery_window', '10')",
                params![profile],
            )
            .unwrap();
        db.conn
            .execute(
                "INSERT INTO settings (profile_id, key, value) VALUES (?1, 'puzzles.mastery_accuracy', '0.7')",
                params![profile],
            )
            .unwrap();
        let custom = db.mastery_config(profile);
        assert_eq!(custom.window, 10);
        assert!((custom.accuracy - 0.7).abs() < 1e-9);
        // Garbage values fall back to safe clamped defaults rather than panic.
        db.conn
            .execute(
                "UPDATE settings SET value = 'nonsense' WHERE key = 'puzzles.mastery_accuracy'",
                [],
            )
            .unwrap();
        assert_eq!(db.mastery_config(profile).accuracy, 0.8);
    }

    #[test]
    fn rush_scores_are_ranked_per_profile_and_time_control() {
        let (db, profile) = db();
        let other = db.create_profile("Other", "").unwrap();
        assert_eq!(db.save_rush_score(profile, 180, 7, 9, 3).unwrap(), 7);
        assert_eq!(db.save_rush_score(profile, 180, 11, 12, 3).unwrap(), 11);
        assert_eq!(db.save_rush_score(profile, 300, 4, 5, 3).unwrap(), 4);
        db.save_rush_score(other, 180, 99, 100, 3).unwrap();
        let scores = db.rush_high_scores(profile, 180, 10).unwrap();
        assert_eq!(scores.len(), 2);
        assert_eq!(scores[0].score, 11);
        assert_eq!(scores[1].score, 7);
        assert_eq!(db.rush_high_scores(profile, 300, 10).unwrap().len(), 1);
    }

    #[test]
    fn daily_selection_is_identical_for_same_date_and_band_across_profiles() {
        let (db, profile) = db();
        let other = db.create_profile("Other", "").unwrap();
        let mut rows = Vec::new();
        for i in 0..6 {
            rows.push(PuzzleRecord {
                id: format!("daily-{i}"),
                fen: "7k/6pp/8/8/8/3Q4/8/R5K1 w - - 0 1".into(),
                moves: vec!["d3d8".into()],
                rating: 1250 + i * 10,
                themes: vec!["mate".into()],
                game_url: None,
                rating_deviation: 50,
                popularity: 90,
                opening_tags: Vec::new(),
            });
        }
        db.import_puzzles(&rows).unwrap();
        let first = db.select_daily_puzzle("2026-12-18", 1).unwrap().unwrap();
        let second = db.select_daily_puzzle("2026-12-18", 1).unwrap().unwrap();
        assert_eq!(first.id, second.id);
        assert!(first.rating >= 1200 && first.rating <= 1599);
        db.save_daily_result(profile, "2026-12-18", 1, &first.id, true, 4200)
            .unwrap();
        db.save_daily_result(profile, "2026-12-18", 1, &first.id, false, 5000)
            .unwrap();
        let result = db.daily_result(profile, "2026-12-18", 1).unwrap().unwrap();
        assert!(!result.solved);
        assert_eq!(result.duration_ms, 5000);
        assert!(db.daily_result(other, "2026-12-18", 1).unwrap().is_none());
    }
}
