//! Storage for personalised mistake puzzles (F54).
//!
//! Rows live in `mistake_puzzles`, are owned by one profile and unique by
//! position hash, so re-profiling refreshes a position's puzzle without
//! resetting its SRS schedule. Review outcomes move through the shared SRS
//! module.

use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use super::Db;
use crate::learn::mistakes::MistakeDraft;
use crate::learn::srs::{self, SrsCard};

/// One stored mistake puzzle, with its current SRS card.
#[derive(Clone, Debug, PartialEq)]
pub struct MistakePuzzle {
    pub id: i64,
    pub source_game_id: i64,
    pub source_ply: usize,
    pub source_date: Option<i64>,
    pub fen: String,
    pub solution_move: String,
    pub accepted: Vec<String>,
    pub rating: u32,
    pub themes: Vec<String>,
    pub position_hash: String,
    pub card: SrsCard,
    pub created_at: i64,
    pub updated_at: i64,
}

/// The identity of the game a mistake puzzle came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MistakeSource {
    pub game_id: i64,
    pub white: String,
    pub black: String,
    pub opening: String,
    pub player_colour: Option<String>,
    pub played_at: Option<i64>,
    pub imported_at: i64,
}

impl MistakeSource {}

impl MistakePuzzle {
    pub fn is_due(&self, now: i64) -> bool {
        self.card.is_due(now)
    }

    /// Accepted move list, always starting with the engine's best move.
    pub fn accepted_moves(&self) -> Vec<String> {
        if self.accepted.is_empty() {
            vec![self.solution_move.clone()]
        } else {
            self.accepted.clone()
        }
    }
}

impl Db {
    /// Insert or refresh mistake puzzles for one profile. Existing rows keep
    /// their SRS state because the conflict update only touches puzzle data.
    pub fn upsert_mistake_puzzles(
        &self,
        profile_id: i64,
        drafts: &[MistakeDraft],
        now: i64,
    ) -> Result<usize> {
        if drafts.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO mistake_puzzles
                    (profile_id, source_game_id, source_ply, source_date, fen, solution_move,
                     accepted_json, rating, themes, position_hash, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)
                 ON CONFLICT(profile_id, position_hash) DO UPDATE SET
                    source_game_id = excluded.source_game_id,
                    source_ply = excluded.source_ply,
                    source_date = excluded.source_date,
                    fen = excluded.fen,
                    solution_move = excluded.solution_move,
                    accepted_json = excluded.accepted_json,
                    themes = excluded.themes,
                    updated_at = excluded.updated_at",
            )?;
            for d in drafts {
                let accepted = serde_json::to_string(&d.accepted).unwrap_or_else(|_| "[]".into());
                stmt.execute(params![
                    profile_id,
                    d.source_game_id,
                    d.source_ply as i64,
                    d.source_date,
                    d.fen,
                    d.solution_move,
                    accepted,
                    d.rating_placeholder() as i64,
                    d.themes.join(" "),
                    d.position_hash,
                    now,
                ])?;
            }
        }
        tx.commit()?;
        Ok(drafts.len())
    }

    fn mistake_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MistakePuzzle> {
        let accepted_json: String = row.get(6)?;
        let themes: String = row.get(9)?;
        let ease: f64 = row.get(10)?;
        let interval: i64 = row.get(11)?;
        let due_at: Option<i64> = row.get(12)?;
        let state: String = row.get(13)?;
        let reviews: i64 = row.get(14)?;
        let lapses: i64 = row.get(15)?;
        let accepted: Vec<String> = serde_json::from_str(&accepted_json).unwrap_or_default();
        Ok(MistakePuzzle {
            id: row.get(0)?,
            source_game_id: row.get(1)?,
            source_ply: row.get::<_, i64>(2)? as usize,
            source_date: row.get(3)?,
            fen: row.get(4)?,
            solution_move: row.get(5)?,
            accepted,
            rating: row.get::<_, i64>(7)?.max(0) as u32,
            position_hash: row.get(8)?,
            themes: themes
                .split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>(),
            card: SrsCard::from_stored(ease, interval, due_at, &state, reviews, lapses),
            created_at: row.get(16)?,
            updated_at: row.get(17)?,
        })
    }

    /// Every mistake puzzle for a profile, due first and then by source date.
    pub fn mistake_puzzles(&self, profile_id: i64) -> Result<Vec<MistakePuzzle>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, source_game_id, source_ply, source_date, fen, solution_move,
                    accepted_json, rating, position_hash, themes, ease, interval_days,
                    due_at, state, reviews, lapses, created_at, updated_at
             FROM mistake_puzzles WHERE profile_id = ?1
             ORDER BY COALESCE(due_at, 0), source_date DESC, id",
        )?;
        let rows = stmt.query_map(params![profile_id], Self::mistake_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Mistake puzzles that are due at `now`, in schedule order.
    pub fn due_mistake_puzzles(&self, profile_id: i64, now: i64) -> Result<Vec<MistakePuzzle>> {
        Ok(self
            .mistake_puzzles(profile_id)?
            .into_iter()
            .filter(|p| p.is_due(now))
            .collect())
    }

    /// One mistake puzzle by id, scoped to the profile.
    pub fn mistake_puzzle(&self, profile_id: i64, id: i64) -> Result<Option<MistakePuzzle>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, source_game_id, source_ply, source_date, fen, solution_move,
                        accepted_json, rating, position_hash, themes, ease, interval_days,
                        due_at, state, reviews, lapses, created_at, updated_at
                 FROM mistake_puzzles WHERE profile_id = ?1 AND id = ?2",
                params![profile_id, id],
                Self::mistake_from_row,
            )
            .optional()?)
    }

    /// Record one solve attempt against a mistake puzzle's SRS card.
    pub fn review_mistake_puzzle(
        &self,
        profile_id: i64,
        id: i64,
        solved: bool,
        now: i64,
    ) -> Result<Option<SrsCard>> {
        let Some(puzzle) = self.mistake_puzzle(profile_id, id)? else {
            return Ok(None);
        };
        let quality = if solved { 4 } else { 0 };
        let next = srs::review(&puzzle.card, quality, now);
        self.conn.execute(
            "UPDATE mistake_puzzles SET ease = ?3, interval_days = ?4, due_at = ?5,
                    state = ?6, reviews = ?7, lapses = ?8, updated_at = ?9
             WHERE profile_id = ?1 AND id = ?2",
            params![
                profile_id,
                id,
                next.ease,
                next.interval_days as i64,
                next.due_at,
                next.state.as_db(),
                next.reviews as i64,
                next.lapses as i64,
                now,
            ],
        )?;
        Ok(Some(next))
    }

    /// The source game identity for a mistake puzzle, scoped to the profile.
    pub fn mistake_source(&self, profile_id: i64, game_id: i64) -> Result<Option<MistakeSource>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, white, black, COALESCE(opening, ''), player_colour,
                        played_at, imported_at
                 FROM games WHERE profile_id = ?1 AND id = ?2",
                params![profile_id, game_id],
                |r| {
                    Ok(MistakeSource {
                        game_id: r.get(0)?,
                        white: r.get(1)?,
                        black: r.get(2)?,
                        opening: r.get(3)?,
                        player_colour: r.get(4)?,
                        played_at: r.get(5)?,
                        imported_at: r.get(6)?,
                    })
                },
            )
            .optional()?)
    }

    /// Number of stored mistake puzzles for a profile.
    pub fn mistake_puzzle_count(&self, profile_id: i64) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM mistake_puzzles WHERE profile_id = ?1",
            params![profile_id],
            |r| r.get(0),
        )?)
    }
}

impl MistakeDraft {
    /// Rating placeholder carried into the `rating` column for display. The
    /// puzzle's own difficulty comes from the review position, not a Lichess
    /// rating, so every generated puzzle uses the middle band.
    pub fn rating_placeholder(&self) -> u32 {
        1500
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::mistakes::MistakeDraft;
    use crate::learn::srs::CardState;

    fn draft(hash: &str) -> MistakeDraft {
        MistakeDraft {
            source_game_id: 4,
            source_ply: 10,
            source_date: Some(1_700_000_000),
            move_number: 6,
            opponent: "Them".into(),
            played_san: "Nf3".into(),
            played_move: "g1f3".into(),
            win_loss: 0.4,
            win_before: 0.5,
            fen: "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".into(),
            solution_move: "e2e4".into(),
            accepted: vec!["e2e4".into(), "d2d4".into()],
            themes: vec!["fork".into()],
            position_hash: hash.into(),
        }
    }

    #[test]
    fn upsert_keeps_srs_state_and_isolates_profiles() {
        let db = Db::open_in_memory().unwrap();
        let one = db.create_profile("One", "").unwrap();
        let two = db.create_profile("Two", "").unwrap();
        let now = 1_800_000_000;

        assert_eq!(
            db.upsert_mistake_puzzles(one, &[draft("abc")], now)
                .unwrap(),
            1
        );
        let list = db.mistake_puzzles(one).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].accepted, vec!["e2e4", "d2d4"]);
        assert!(list[0].is_due(now));

        // A failed solve schedules the card now and records a lapse.
        let card = db
            .review_mistake_puzzle(one, list[0].id, false, now)
            .unwrap()
            .unwrap();
        assert_eq!(card.state, CardState::Relearning);
        assert_eq!(card.lapses, 1);
        assert!(db.mistake_puzzles(two).unwrap().is_empty());
        assert!(
            db.review_mistake_puzzle(two, list[0].id, true, now)
                .unwrap()
                .is_none()
        );

        // Re-profiling refreshes puzzle data but keeps the SRS card.
        let mut changed = draft("abc");
        changed.solution_move = "d2d4".into();
        db.upsert_mistake_puzzles(one, &[changed], now + 60)
            .unwrap();
        let again = db.mistake_puzzles(one).unwrap();
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].solution_move, "d2d4");
        assert_eq!(again[0].card.lapses, 1);
        assert_eq!(again[0].card.state, CardState::Relearning);
    }

    #[test]
    fn due_list_moves_past_a_passed_card() {
        let db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("One", "").unwrap();
        let now = 1_800_000_000;
        db.upsert_mistake_puzzles(profile, &[draft("abc"), draft("def")], now)
            .unwrap();
        let list = db.mistake_puzzles(profile).unwrap();
        let passed = db
            .review_mistake_puzzle(profile, list[0].id, true, now)
            .unwrap()
            .unwrap();
        assert_eq!(passed.interval_days, 1);
        let due_now = db.due_mistake_puzzles(profile, now).unwrap();
        assert_eq!(due_now.len(), 1);
        assert_eq!(due_now[0].id, list[1].id);
        let due_later = db.due_mistake_puzzles(profile, now + 2 * 86_400).unwrap();
        assert_eq!(due_later.len(), 2);
    }
}
