//! Per-profile timed scores for the F35 board-vision drills.

use anyhow::Result;
use rusqlite::params;

use super::{Db, now};

/// One stored vision drill score.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisionScore {
    pub drill: String,
    pub score: u32,
    pub correct: u32,
    pub answered: u32,
    pub duration_ms: u32,
    pub created_at: i64,
}

impl Db {
    /// Save one finished 60-second vision round and return the new best score
    /// for that drill.
    pub fn save_vision_score(
        &self,
        profile_id: i64,
        drill: &str,
        score: u32,
        correct: u32,
        answered: u32,
        duration_ms: u32,
    ) -> Result<u32> {
        self.conn.execute(
            "INSERT INTO vision_scores
                (profile_id, drill, score, correct, answered, duration_ms, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                profile_id,
                drill,
                score as i64,
                correct as i64,
                answered as i64,
                duration_ms as i64,
                now(),
            ],
        )?;
        let best: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(score), 0) FROM vision_scores
             WHERE profile_id = ?1 AND drill = ?2",
            params![profile_id, drill],
            |r| r.get(0),
        )?;
        Ok(best.max(0) as u32)
    }

    /// Top scores for one drill and profile, best first.
    pub fn vision_scores(
        &self,
        profile_id: i64,
        drill: &str,
        limit: u32,
    ) -> Result<Vec<VisionScore>> {
        let mut stmt = self.conn.prepare(
            "SELECT drill, score, correct, answered, duration_ms, created_at
             FROM vision_scores
             WHERE profile_id = ?1 AND drill = ?2
             ORDER BY score DESC, created_at ASC, id ASC LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![profile_id, drill, limit as i64], |r| {
            Ok(VisionScore {
                drill: r.get(0)?,
                score: r.get::<_, i64>(1)?.max(0) as u32,
                correct: r.get::<_, i64>(2)?.max(0) as u32,
                answered: r.get::<_, i64>(3)?.max(0) as u32,
                duration_ms: r.get::<_, i64>(4)?.max(0) as u32,
                created_at: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vision_scores_are_ranked_and_profile_scoped() {
        let db = Db::open_in_memory().unwrap();
        let a = db.create_profile("A", "").unwrap();
        let b = db.create_profile("B", "").unwrap();
        assert_eq!(
            db.save_vision_score(a, "coordinate", 8, 8, 9, 60_000)
                .unwrap(),
            8
        );
        assert_eq!(
            db.save_vision_score(a, "coordinate", 12, 12, 14, 60_000)
                .unwrap(),
            12
        );
        db.save_vision_score(a, "knight-path", 4, 4, 5, 60_000)
            .unwrap();
        db.save_vision_score(b, "coordinate", 99, 99, 99, 60_000)
            .unwrap();
        let list = db.vision_scores(a, "coordinate", 5).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].score, 12);
        assert_eq!(list[1].score, 8);
        assert_eq!(db.vision_scores(a, "knight-path", 5).unwrap().len(), 1);
    }
}
