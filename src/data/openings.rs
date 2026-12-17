//! Opening library, offline tree pack, repertoire and SRS storage (Step 9).
//!
//! User-owned rows are always reached through their profile: repertoire lines
//! join `repertoires` and lesson progress joins `courses`, so a caller that
//! knows another profile's id cannot read or update it. The shipped opening
//! library and tree pack are shared datasets and carry no user state.

use std::path::Path;

use anyhow::{Context, Result, bail};
use rusqlite::{OptionalExtension, params};

use super::{Db, now};
use crate::learn::srs::{CardState, SrsCard};

/// One shipped opening line in the database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpeningLibraryRow {
    pub eco: String,
    pub name: String,
    pub pgn: String,
    pub moves: Vec<String>,
    pub hash: u64,
    pub plies: usize,
}

/// Metadata written by the pack builder and copied into the profile database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackInfo {
    pub version: u32,
    pub source: String,
    pub built_at: String,
    pub games_seen: u64,
    pub games_included: u64,
    pub min_count: u64,
    pub max_plies: usize,
}

/// One move in the offline explorer with real W/D/L counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpeningStatMove {
    pub uci: String,
    pub san: String,
    pub games: u64,
    pub white_wins: u64,
    pub draws: u64,
    pub black_wins: u64,
}

impl OpeningStatMove {
    #[allow(dead_code)] // storage API surface exercised by tests and later screens.
    pub fn white_score(&self) -> f64 {
        if self.games == 0 {
            return 0.5;
        }
        (self.white_wins as f64 + self.draws as f64 / 2.0) / self.games as f64
    }
}

/// Explorer report for one position and rating band. `band` uses the pack
/// constants; `BAND_ALL` sums every band.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpeningStats {
    pub games: u64,
    pub white_wins: u64,
    pub draws: u64,
    pub black_wins: u64,
    pub moves: Vec<OpeningStatMove>,
}

impl OpeningStats {
    #[allow(dead_code)] // storage API surface exercised by tests and later screens.
    pub fn white_score(&self) -> f64 {
        if self.games == 0 {
            return 0.5;
        }
        (self.white_wins as f64 + self.draws as f64 / 2.0) / self.games as f64
    }
}

/// A cached coach evaluation for one position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedEval {
    pub hash: u64,
    pub fen: String,
    pub depth: u32,
    pub cp: i32,
    pub mate: Option<i32>,
    pub best_uci: Option<String>,
    pub pv: Vec<String>,
    pub engine: String,
    pub updated_at: i64,
}

/// A named repertoire owned by a profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repertoire {
    pub id: i64,
    pub profile_id: i64,
    pub name: String,
    pub colour: String,
    pub created_at: i64,
    pub line_count: i64,
}

/// A stored repertoire line with its SRS state.
#[derive(Clone, Debug, PartialEq)]
pub struct RepertoireLine {
    pub id: i64,
    pub repertoire_id: i64,
    pub repertoire_name: String,
    pub colour: String,
    pub moves: Vec<String>,
    pub eco: Option<String>,
    pub name: String,
    pub card: SrsCard,
    pub last_reviewed_at: Option<i64>,
}

/// One line to store when a repertoire is built.
#[derive(Clone, Debug, PartialEq)]
pub struct RepertoireLineInput {
    pub moves: Vec<String>,
    pub eco: Option<String>,
    pub name: String,
}

impl Db {
    // ---- opening library -------------------------------------------------

    pub fn opening_library_count(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM opening_library", [], |r| r.get(0))?)
    }

    /// Replace the shared opening library inside one transaction.
    pub fn import_opening_library(&mut self, rows: &[OpeningLibraryRow]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM opening_library", [])?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO opening_library
                    (eco, name, pgn, moves, hash, plies)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for row in rows {
                stmt.execute(params![
                    row.eco,
                    row.name,
                    row.pgn,
                    row.moves.join(" "),
                    row.hash as i64,
                    row.plies as i64,
                ])?;
            }
        }
        tx.commit()?;
        Ok(rows.len())
    }

    #[allow(dead_code)] // storage API surface exercised by tests and later screens.
    pub fn opening_library_rows(&self) -> Result<Vec<OpeningLibraryRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT eco, name, pgn, moves, hash, plies FROM opening_library
             ORDER BY plies DESC, eco, name",
        )?;
        let rows = stmt.query_map([], |r| {
            let moves: String = r.get(3)?;
            Ok(OpeningLibraryRow {
                eco: r.get(0)?,
                name: r.get(1)?,
                pgn: r.get(2)?,
                moves: moves.split_whitespace().map(str::to_string).collect(),
                hash: r.get::<_, i64>(4)? as u64,
                plies: r.get::<_, i64>(5)? as usize,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    // ---- tree pack -------------------------------------------------------

    /// Copy the standalone pack database at `path` into the shared pack tables.
    ///
    /// The pack file is opened read-only as an attached schema, so a broken or
    /// wrong-version pack is rejected before any old data is replaced.
    pub fn import_opening_pack(&mut self, path: &Path) -> Result<usize> {
        if !path.is_file() {
            bail!("opening pack not found at {}", path.display());
        }
        let path_text = path.to_string_lossy().to_string();
        self.conn
            .execute("ATTACH DATABASE ?1 AS opening_pack_src", params![path_text])
            .context("attaching opening pack")?;
        let result = (|| -> Result<usize> {
            let version: String = self.conn.query_row(
                "SELECT value FROM opening_pack_src.pack_meta WHERE key = 'version'",
                [],
                |r| r.get(0),
            )?;
            if version != crate::learn::opening_pack::PACK_VERSION.to_string() {
                bail!(
                    "opening pack version {version} is not supported (expected {})",
                    crate::learn::opening_pack::PACK_VERSION
                );
            }
            let tx = self.conn.transaction()?;
            tx.execute("DELETE FROM opening_pack_positions", [])?;
            tx.execute("DELETE FROM opening_pack_moves", [])?;
            tx.execute("DELETE FROM opening_pack_meta", [])?;
            let positions = tx.execute(
                "INSERT INTO opening_pack_positions
                    (hash, band, games, white_wins, draws, black_wins)
                 SELECT hash, band, games, white_wins, draws, black_wins
                 FROM opening_pack_src.pack_positions",
                [],
            )?;
            tx.execute(
                "INSERT INTO opening_pack_moves
                    (hash, band, uci, san, games, white_wins, draws, black_wins)
                 SELECT hash, band, uci, san, games, white_wins, draws, black_wins
                 FROM opening_pack_src.pack_moves",
                [],
            )?;
            tx.execute(
                "INSERT INTO opening_pack_meta (key, value)
                 SELECT key, value FROM opening_pack_src.pack_meta",
                [],
            )?;
            tx.commit()?;
            Ok(positions)
        })();
        let detach = self.conn.execute("DETACH DATABASE opening_pack_src", []);
        match (result, detach) {
            (Ok(n), Ok(_)) => Ok(n),
            (Err(e), _) => Err(e),
            (Ok(_), Err(e)) => Err(e.into()),
        }
    }

    pub fn opening_pack_info(&self) -> Result<Option<PackInfo>> {
        let mut stmt = self
            .conn
            .prepare("SELECT key, value FROM opening_pack_meta")?;
        let pairs = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if pairs.is_empty() {
            return Ok(None);
        }
        let get = |key: &str| {
            pairs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let parse = |key: &str| get(key).parse::<u64>().unwrap_or(0);
        Ok(Some(PackInfo {
            version: parse("version") as u32,
            source: get("source"),
            built_at: get("built_at"),
            games_seen: parse("games_seen"),
            games_included: parse("games_included"),
            min_count: parse("min_count"),
            max_plies: parse("max_plies") as usize,
        }))
    }

    /// Look up explorer moves for one position and band. `BAND_ALL` sums the
    /// three bands. Both queries use the pack's primary key index, so a lookup
    /// touches only the rows for this position.
    pub fn opening_stats(&self, hash: u64, band: u8) -> Result<OpeningStats> {
        let hash_i = hash as i64;
        if band == crate::learn::opening_pack::BAND_ALL {
            let mut stmt = self.conn.prepare(
                "SELECT uci, san, SUM(games), SUM(white_wins), SUM(draws), SUM(black_wins)
                 FROM opening_pack_moves
                 WHERE hash = ?1
                 GROUP BY uci
                 HAVING SUM(games) > 0
                 ORDER BY SUM(games) DESC, uci",
            )?;
            let moves = stmt
                .query_map(params![hash_i], |r| {
                    Ok(OpeningStatMove {
                        uci: r.get(0)?,
                        san: r.get(1)?,
                        games: r.get::<_, i64>(2)?.max(0) as u64,
                        white_wins: r.get::<_, i64>(3)?.max(0) as u64,
                        draws: r.get::<_, i64>(4)?.max(0) as u64,
                        black_wins: r.get::<_, i64>(5)?.max(0) as u64,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut stats = OpeningStats {
                moves,
                ..OpeningStats::default()
            };
            for mv in &stats.moves {
                stats.games += mv.games;
                stats.white_wins += mv.white_wins;
                stats.draws += mv.draws;
                stats.black_wins += mv.black_wins;
            }
            return Ok(stats);
        }
        let mut stmt = self.conn.prepare(
            "SELECT uci, san, games, white_wins, draws, black_wins
             FROM opening_pack_moves
             WHERE hash = ?1 AND band = ?2
             ORDER BY games DESC, uci",
        )?;
        let moves = stmt
            .query_map(params![hash_i, band as i64], |r| {
                Ok(OpeningStatMove {
                    uci: r.get(0)?,
                    san: r.get(1)?,
                    games: r.get::<_, i64>(2)?.max(0) as u64,
                    white_wins: r.get::<_, i64>(3)?.max(0) as u64,
                    draws: r.get::<_, i64>(4)?.max(0) as u64,
                    black_wins: r.get::<_, i64>(5)?.max(0) as u64,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut stats = OpeningStats {
            moves,
            ..OpeningStats::default()
        };
        for mv in &stats.moves {
            stats.games += mv.games;
            stats.white_wins += mv.white_wins;
            stats.draws += mv.draws;
            stats.black_wins += mv.black_wins;
        }
        Ok(stats)
    }

    // ---- cached coach evaluations ---------------------------------------

    pub fn cached_opening_eval(&self, hash: u64) -> Result<Option<CachedEval>> {
        let row = self
            .conn
            .query_row(
                "SELECT hash, fen, depth, cp, mate, best_uci, pv_json, engine, updated_at
                 FROM opening_eval_cache WHERE hash = ?1",
                params![hash as i64],
                |r| {
                    Ok(CachedEval {
                        hash: r.get::<_, i64>(0)? as u64,
                        fen: r.get(1)?,
                        depth: r.get::<_, i64>(2)? as u32,
                        cp: r.get(3)?,
                        mate: r.get(4)?,
                        best_uci: r.get(5)?,
                        pv: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
                        engine: r.get(7)?,
                        updated_at: r.get(8)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn save_opening_eval(&self, eval: &CachedEval) -> Result<()> {
        self.conn.execute(
            "INSERT INTO opening_eval_cache
                (hash, fen, depth, cp, mate, best_uci, pv_json, engine, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(hash) DO UPDATE SET
                fen = excluded.fen, depth = excluded.depth, cp = excluded.cp,
                mate = excluded.mate, best_uci = excluded.best_uci,
                pv_json = excluded.pv_json, engine = excluded.engine,
                updated_at = excluded.updated_at",
            params![
                eval.hash as i64,
                eval.fen,
                eval.depth as i64,
                eval.cp,
                eval.mate,
                eval.best_uci,
                serde_json::to_string(&eval.pv).unwrap_or_else(|_| "[]".into()),
                eval.engine,
                eval.updated_at,
            ],
        )?;
        Ok(())
    }

    // ---- repertoires -----------------------------------------------------

    pub fn create_repertoire(&self, profile_id: i64, name: &str, colour: &str) -> Result<i64> {
        let colour = colour.to_ascii_lowercase();
        if colour != "white" && colour != "black" {
            bail!("repertoire colour must be white or black");
        }
        let name = name.trim();
        if name.is_empty() {
            bail!("repertoire name cannot be empty");
        }
        self.conn.execute(
            "INSERT INTO repertoires (profile_id, name, colour, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![profile_id, name, colour, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn repertoires(&self, profile_id: i64) -> Result<Vec<Repertoire>> {
        let mut stmt = self.conn.prepare(
            "SELECT r.id, r.profile_id, r.name, r.colour, r.created_at,
                    (SELECT COUNT(*) FROM repertoire_lines l WHERE l.repertoire_id = r.id)
             FROM repertoires r
             WHERE r.profile_id = ?1
             ORDER BY r.created_at DESC, r.id DESC",
        )?;
        let rows = stmt.query_map(params![profile_id], |r| {
            Ok(Repertoire {
                id: r.get(0)?,
                profile_id: r.get(1)?,
                name: r.get(2)?,
                colour: r.get(3)?,
                created_at: r.get(4)?,
                line_count: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    #[allow(dead_code)] // storage API surface exercised by tests and later screens.
    pub fn delete_repertoire(&self, profile_id: i64, repertoire_id: i64) -> Result<bool> {
        let changed = self.conn.execute(
            "DELETE FROM repertoires WHERE id = ?1 AND profile_id = ?2",
            params![repertoire_id, profile_id],
        )?;
        Ok(changed > 0)
    }

    /// Replace a repertoire's lines, after checking that the repertoire belongs
    /// to the profile. New lines are due immediately with fresh SRS state.
    pub fn replace_repertoire_lines(
        &mut self,
        profile_id: i64,
        repertoire_id: i64,
        lines: &[RepertoireLineInput],
    ) -> Result<usize> {
        let owner: Option<i64> = self
            .conn
            .query_row(
                "SELECT profile_id FROM repertoires WHERE id = ?1",
                params![repertoire_id],
                |r| r.get(0),
            )
            .optional()?;
        if owner != Some(profile_id) {
            bail!("repertoire does not belong to this profile");
        }
        let at = now();
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM repertoire_lines WHERE repertoire_id = ?1",
            params![repertoire_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO repertoire_lines
                    (repertoire_id, moves, eco, name, ease, interval_days,
                     due_at, reviews, lapses, state, last_reviewed_at)
                 VALUES (?1, ?2, ?3, ?4, 2.5, 0, ?5, 0, 0, 'new', NULL)",
            )?;
            for line in lines {
                if line.moves.is_empty() {
                    continue;
                }
                stmt.execute(params![
                    repertoire_id,
                    line.moves.join(" "),
                    line.eco,
                    line.name,
                    at,
                ])?;
            }
        }
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM repertoire_lines WHERE repertoire_id = ?1",
            params![repertoire_id],
            |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(count as usize)
    }

    fn line_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RepertoireLine> {
        let moves: String = row.get(4)?;
        let ease: f64 = row.get(7)?;
        let interval_days: i64 = row.get(8)?;
        let due_at: Option<i64> = row.get(9)?;
        let reviews: i64 = row.get(10)?;
        let lapses: i64 = row.get(11)?;
        let state: String = row.get(12)?;
        Ok(RepertoireLine {
            id: row.get(0)?,
            repertoire_id: row.get(1)?,
            repertoire_name: row.get(2)?,
            colour: row.get(3)?,
            moves: moves.split_whitespace().map(str::to_string).collect(),
            eco: row.get(5)?,
            name: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
            card: SrsCard::from_stored(ease, interval_days, due_at, &state, reviews, lapses),
            last_reviewed_at: row.get(13)?,
        })
    }

    #[allow(dead_code)] // storage API surface exercised by tests and later screens.
    pub fn repertoire_lines_for(
        &self,
        profile_id: i64,
        repertoire_id: i64,
    ) -> Result<Vec<RepertoireLine>> {
        let mut stmt = self.conn.prepare(
            "SELECT l.id, l.repertoire_id, r.name, r.colour, l.moves, l.eco, l.name,
                    l.ease, l.interval_days, l.due_at, l.reviews, l.lapses,
                    l.state, l.last_reviewed_at
             FROM repertoire_lines l
             JOIN repertoires r ON r.id = l.repertoire_id
             WHERE r.profile_id = ?1 AND r.id = ?2
             ORDER BY l.id",
        )?;
        let rows = stmt.query_map(params![profile_id, repertoire_id], Self::line_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Every repertoire line across a profile's repertoires, in stable order.
    pub fn all_repertoire_lines(&self, profile_id: i64) -> Result<Vec<RepertoireLine>> {
        let mut stmt = self.conn.prepare(
            "SELECT l.id, l.repertoire_id, r.name, r.colour, l.moves, l.eco, l.name,
                    l.ease, l.interval_days, l.due_at, l.reviews, l.lapses,
                    l.state, l.last_reviewed_at
             FROM repertoire_lines l
             JOIN repertoires r ON r.id = l.repertoire_id
             WHERE r.profile_id = ?1
             ORDER BY r.colour, r.id, l.id",
        )?;
        let rows = stmt.query_map(params![profile_id], Self::line_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    #[allow(dead_code)] // storage API surface exercised by tests and later screens.
    pub fn due_repertoire_count(&self, profile_id: i64, at: i64) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*)
             FROM repertoire_lines l
             JOIN repertoires r ON r.id = l.repertoire_id
             WHERE r.profile_id = ?1 AND (l.due_at IS NULL OR l.due_at <= ?2)",
            params![profile_id, at],
            |r| r.get(0),
        )?)
    }

    /// Persist a line's SRS state. The id is scoped through the owning
    /// profile, so another profile's line id updates zero rows.
    pub fn save_repertoire_line_srs(
        &self,
        profile_id: i64,
        line_id: i64,
        card: &SrsCard,
        reviewed_at: Option<i64>,
    ) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE repertoire_lines
             SET ease = ?3, interval_days = ?4, due_at = ?5, reviews = ?6,
                 lapses = ?7, state = ?8, last_reviewed_at = COALESCE(?9, last_reviewed_at)
             WHERE id = ?2
               AND repertoire_id IN (SELECT id FROM repertoires WHERE profile_id = ?1)",
            params![
                profile_id,
                line_id,
                card.ease,
                card.interval_days as i64,
                card.due_at,
                card.reviews as i64,
                card.lapses as i64,
                card.state.as_db(),
                reviewed_at,
            ],
        )?;
        Ok(changed > 0)
    }

    // ---- lesson SRS persistence -----------------------------------------

    #[allow(dead_code)] // storage API surface exercised by tests and later screens.
    pub fn lesson_srs(&self, profile_id: i64, lesson_id: i64) -> Result<Option<SrsCard>> {
        let row = self
            .conn
            .query_row(
                "SELECT p.ease, p.interval_days, p.due_at, p.state, p.reviews, p.lapses
                 FROM lesson_progress p
                 JOIN lessons l ON l.id = p.lesson_id
                 JOIN courses c ON c.id = l.course_id
                 WHERE p.profile_id = ?1 AND p.lesson_id = ?2 AND c.profile_id = ?1",
                params![profile_id, lesson_id],
                |r| {
                    Ok(SrsCard::from_stored(
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        &r.get::<_, String>(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .optional()?;
        Ok(row)
    }

    #[allow(dead_code)] // storage API surface exercised by tests and later screens.
    pub fn save_lesson_srs(
        &self,
        profile_id: i64,
        lesson_id: i64,
        card: &SrsCard,
        completed: bool,
        score: Option<f64>,
    ) -> Result<bool> {
        let owned: bool = self.conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM lessons l JOIN courses c ON c.id = l.course_id
                WHERE l.id = ?2 AND c.profile_id = ?1
             )",
            params![profile_id, lesson_id],
            |r| r.get(0),
        )?;
        if !owned {
            return Ok(false);
        }
        self.conn.execute(
            "INSERT INTO lesson_progress
                (profile_id, lesson_id, completed, score, updated_at,
                 ease, interval_days, due_at, state, reviews, lapses)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(profile_id, lesson_id) DO UPDATE SET
                completed = excluded.completed, score = excluded.score,
                updated_at = excluded.updated_at, ease = excluded.ease,
                interval_days = excluded.interval_days, due_at = excluded.due_at,
                state = excluded.state, reviews = excluded.reviews,
                lapses = excluded.lapses",
            params![
                profile_id,
                lesson_id,
                completed as i64,
                score,
                now(),
                card.ease,
                card.interval_days as i64,
                card.due_at,
                card.state.as_db(),
                card.reviews as i64,
                card.lapses as i64,
            ],
        )?;
        Ok(true)
    }

    /// Count of cards in a familiar state, for tests and summaries.
    #[allow(dead_code)] // storage API surface exercised by tests and later screens.
    pub fn repertoire_card_state_count(&self, profile_id: i64, state: CardState) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM repertoire_lines l
             JOIN repertoires r ON r.id = l.repertoire_id
             WHERE r.profile_id = ?1 AND l.state = ?2",
            params![profile_id, state.as_db()],
            |r| r.get(0),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::opening_pack::{BAND_ALL, BAND_LOW, BAND_MID, PACK_SCHEMA};
    use crate::learn::srs;

    fn db() -> Db {
        Db::open_in_memory().expect("in-memory db")
    }

    fn row(eco: &str, name: &str, moves: &str, hash: u64) -> OpeningLibraryRow {
        OpeningLibraryRow {
            eco: eco.into(),
            name: name.into(),
            pgn: "1. e4 e5".into(),
            moves: moves.split_whitespace().map(str::to_string).collect(),
            hash,
            plies: moves.split_whitespace().count(),
        }
    }

    fn pack_file(games: u64) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "ct-opening-pack-test-{}-{}.sqlite",
            std::process::id(),
            games
        ));
        let _ = std::fs::remove_file(&path);
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(PACK_SCHEMA).unwrap();
        conn.execute("INSERT INTO pack_meta VALUES ('version', '1')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO pack_meta VALUES ('games_included', ?1)",
            params![games.to_string()],
        )
        .unwrap();
        conn.execute("INSERT INTO pack_meta VALUES ('source', 'fixture')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO pack_positions VALUES (42, 0, ?1, 3, 1, 1), (42, 1, 5, 1, 2, 2)",
            params![games as i64],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO pack_moves VALUES (42, 0, 'e2e4', 'e4', ?1, 3, 1, 1),
                (42, 1, 'd2d4', 'd4', 5, 1, 2, 2)",
            params![games as i64],
        )
        .unwrap();
        path
    }

    #[test]
    fn opening_library_import_replaces_and_reads_back() {
        let mut db = db();
        assert_eq!(db.opening_library_count().unwrap(), 0);
        db.import_opening_library(&[row("C50", "Italian Game", "e2e4 e7e5 g1f3 b8c6 f1c4", 7)])
            .unwrap();
        assert_eq!(db.opening_library_count().unwrap(), 1);
        let rows = db.opening_library_rows().unwrap();
        assert_eq!(rows[0].name, "Italian Game");
        assert_eq!(rows[0].hash, 7);
        db.import_opening_library(&[row("C60", "Ruy Lopez", "e2e4 e7e5 g1f3 b8c6 f1b5", 9)])
            .unwrap();
        let rows = db.opening_library_rows().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].eco, "C60");
    }

    #[test]
    fn pack_import_explorer_band_and_all_band_queries() {
        let mut db = db();
        let path = pack_file(10);
        let copied = db.import_opening_pack(&path).unwrap();
        assert_eq!(copied, 2);
        let _ = std::fs::remove_file(&path);
        let info = db.opening_pack_info().unwrap().unwrap();
        assert_eq!(info.version, 1);
        assert_eq!(info.games_included, 10);

        let low = db.opening_stats(42, BAND_LOW).unwrap();
        assert_eq!(low.games, 10);
        assert_eq!(low.moves.len(), 1);
        assert_eq!(low.moves[0].san, "e4");
        assert_eq!(low.white_wins, 3);

        let mid = db.opening_stats(42, BAND_MID).unwrap();
        assert_eq!(mid.moves[0].uci, "d2d4");
        assert_eq!(mid.games, 5);

        let all = db.opening_stats(42, BAND_ALL).unwrap();
        assert_eq!(all.games, 15);
        assert_eq!(all.moves.len(), 2);
        assert_eq!(all.moves[0].uci, "e2e4");
    }

    #[test]
    fn pack_import_rejects_a_missing_file_without_touching_existing_data() {
        let mut db = db();
        let path = pack_file(4);
        db.import_opening_pack(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(db.import_opening_pack(&path).is_err());
        assert!(db.opening_pack_info().unwrap().is_some());
    }

    #[test]
    fn pack_import_rejects_a_wrong_version_and_leaves_the_existing_pack_intact() {
        let mut db = db();
        let good = pack_file(61);
        db.import_opening_pack(&good).unwrap();
        let before = db.opening_stats(42, BAND_MID).unwrap();

        let bad = std::env::temp_dir().join(format!(
            "ct-opening-pack-bad-version-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&bad);
        let conn = rusqlite::Connection::open(&bad).unwrap();
        conn.execute_batch(PACK_SCHEMA).unwrap();
        conn.execute("INSERT INTO pack_meta VALUES ('version', '999')", [])
            .unwrap();
        conn.execute("INSERT INTO pack_meta VALUES ('games_included', '99')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO pack_positions VALUES (42, 1, 999, 1, 1, 1)",
            [],
        )
        .unwrap();
        drop(conn);

        let err = db.import_opening_pack(&bad).unwrap_err().to_string();
        assert!(err.contains("version"), "unexpected error: {err}");
        assert_eq!(db.opening_pack_info().unwrap().unwrap().games_included, 61);
        assert_eq!(db.opening_stats(42, BAND_MID).unwrap(), before);
        // The failed attach must have been detached: a fresh import on the
        // same connection must not collide with a leftover schema name.
        let again = pack_file(63);
        assert_eq!(db.import_opening_pack(&again).unwrap(), 2);
        assert_eq!(db.opening_pack_info().unwrap().unwrap().games_included, 63);
        let _ = std::fs::remove_file(&good);
        let _ = std::fs::remove_file(&bad);
        let _ = std::fs::remove_file(&again);
    }

    #[test]
    fn pack_import_rejects_a_tampered_file_and_rolls_back_partial_copies() {
        let mut db = db();
        let good = pack_file(62);
        db.import_opening_pack(&good).unwrap();
        let before = db.opening_stats(42, BAND_MID).unwrap();

        // Right version, positions present, moves table missing: the copy
        // fails after deleting the old rows and must roll the whole thing back.
        let bad = std::env::temp_dir().join(format!(
            "ct-opening-pack-missing-table-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&bad);
        let conn = rusqlite::Connection::open(&bad).unwrap();
        conn.execute_batch(
            "CREATE TABLE pack_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE pack_positions (
                 hash INTEGER NOT NULL, band INTEGER NOT NULL, games INTEGER NOT NULL,
                 white_wins INTEGER NOT NULL, draws INTEGER NOT NULL,
                 black_wins INTEGER NOT NULL, PRIMARY KEY (hash, band)
             );",
        )
        .unwrap();
        conn.execute("INSERT INTO pack_meta VALUES ('version', '1')", [])
            .unwrap();
        conn.execute("INSERT INTO pack_meta VALUES ('games_included', '55')", [])
            .unwrap();
        drop(conn);

        assert!(db.import_opening_pack(&bad).is_err());
        assert_eq!(db.opening_pack_info().unwrap().unwrap().games_included, 62);
        assert_eq!(db.opening_stats(42, BAND_MID).unwrap(), before);

        // A non-pack database and a directory are both refused without
        // touching the imported pack.
        let plain = std::env::temp_dir().join(format!(
            "ct-opening-pack-plain-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&plain);
        drop(rusqlite::Connection::open(&plain).unwrap());
        assert!(db.import_opening_pack(&plain).is_err());
        let dir = std::env::temp_dir();
        assert!(db.import_opening_pack(&dir).is_err());
        assert!(db.opening_pack_info().unwrap().is_some());
        assert_eq!(db.opening_stats(42, BAND_MID).unwrap(), before);

        let _ = std::fs::remove_file(&good);
        let _ = std::fs::remove_file(&bad);
        let _ = std::fs::remove_file(&plain);
    }

    #[test]
    fn malformed_eval_cache_json_is_read_as_an_empty_pv() {
        let db = db();
        db.conn
            .execute(
                "INSERT INTO opening_eval_cache
                    (hash, fen, depth, cp, mate, best_uci, pv_json, engine, updated_at)
                 VALUES (77, '8/8/8/8/8/8/8/K6k w - - 0 1', 12, 15, NULL, 'a1b1',
                         'not json', 'Stockfish', 1)",
                [],
            )
            .unwrap();
        let eval = db.cached_opening_eval(77).unwrap().unwrap();
        assert_eq!(eval.hash, 77);
        assert_eq!(eval.cp, 15);
        assert!(eval.pv.is_empty());
        assert_eq!(eval.best_uci.as_deref(), Some("a1b1"));
    }

    #[test]
    fn eval_cache_round_trips_without_fabricating_a_missing_entry() {
        let db = db();
        assert!(db.cached_opening_eval(99).unwrap().is_none());
        let eval = CachedEval {
            hash: 99,
            fen: "start".into(),
            depth: 18,
            cp: 24,
            mate: None,
            best_uci: Some("e2e4".into()),
            pv: vec!["e2e4".into(), "e7e5".into()],
            engine: "Stockfish".into(),
            updated_at: 123,
        };
        db.save_opening_eval(&eval).unwrap();
        assert_eq!(db.cached_opening_eval(99).unwrap().unwrap(), eval);
    }

    #[test]
    fn repertoire_lines_are_isolated_by_profile() {
        let mut db = db();
        let alice = db.create_profile("Alice", "").unwrap();
        let bob = db.create_profile("Bob", "").unwrap();
        let rep = db.create_repertoire(alice, "Italian", "white").unwrap();
        let input = RepertoireLineInput {
            moves: vec!["e2e4".into(), "e7e5".into()],
            eco: Some("C20".into()),
            name: "King's Pawn".into(),
        };
        assert_eq!(
            db.replace_repertoire_lines(alice, rep, std::slice::from_ref(&input))
                .unwrap(),
            1
        );
        // Bob cannot read, replace, delete or update Alice's repertoire.
        assert!(db.replace_repertoire_lines(bob, rep, &[]).is_err());
        assert!(!db.delete_repertoire(bob, rep).unwrap());
        assert!(db.repertoire_lines_for(bob, rep).unwrap().is_empty());
        assert_eq!(db.all_repertoire_lines(bob).unwrap().len(), 0);
        assert_eq!(db.due_repertoire_count(bob, i64::MAX).unwrap(), 0);
        let line = db.repertoire_lines_for(alice, rep).unwrap().remove(0);
        db.save_repertoire_line_srs(bob, line.id, &srs::review(&line.card, 0, 100), Some(100))
            .unwrap();
        assert_eq!(
            db.repertoire_lines_for(alice, rep).unwrap()[0].card.reviews,
            0
        );
        assert_eq!(db.due_repertoire_count(alice, i64::MAX).unwrap(), 1);

        // The owner updates the same line and the failed state persists.
        let failed = srs::review(&line.card, 0, 100);
        assert!(
            db.save_repertoire_line_srs(alice, line.id, &failed, Some(100))
                .unwrap()
        );
        let stored = db.repertoire_lines_for(alice, rep).unwrap().remove(0);
        assert_eq!(stored.card.state, CardState::Relearning);
        assert_eq!(stored.card.lapses, 1);
        assert_eq!(stored.card.due_at, Some(100));
        assert_eq!(stored.last_reviewed_at, Some(100));
        assert_eq!(
            db.repertoire_card_state_count(alice, CardState::Relearning)
                .unwrap(),
            1
        );
        assert_eq!(
            db.repertoire_card_state_count(bob, CardState::Relearning)
                .unwrap(),
            0
        );
    }

    #[test]
    fn lesson_progress_srs_is_isolated_by_profile() {
        let db = db();
        let alice = db.create_profile("Alice", "").unwrap();
        let bob = db.create_profile("Bob", "").unwrap();
        db.conn
            .execute(
                "INSERT INTO courses (profile_id, slug, title, version, author, licence, imported_at)
                 VALUES (?1, 'c', 'Course', '1', 'a', 'CC0', 1)",
                params![alice],
            )
            .unwrap();
        let course = db.conn.last_insert_rowid();
        db.conn
            .execute(
                "INSERT INTO lessons (course_id, ordinal, kind, title, payload_json)
                 VALUES (?1, 1, 'read', 'Lesson', '{}')",
                params![course],
            )
            .unwrap();
        let lesson = db.conn.last_insert_rowid();
        assert!(db.lesson_srs(alice, lesson).unwrap().is_none());
        let card = srs::review(&SrsCard::default(), 4, 1_700_000_000);
        assert!(
            !db.save_lesson_srs(bob, lesson, &card, true, Some(90.0))
                .unwrap()
        );
        assert!(db.lesson_srs(bob, lesson).unwrap().is_none());
        assert!(
            db.save_lesson_srs(alice, lesson, &card, true, Some(100.0))
                .unwrap()
        );
        let stored = db.lesson_srs(alice, lesson).unwrap().unwrap();
        assert_eq!(stored.interval_days, 1);
        assert_eq!(stored.state, CardState::Learning);
    }
}
