//! Calibration persistence and the player's own rating anchor.
//!
//! Three things are stored here:
//!
//! - **Runs**: every gauntlet writes a row so history survives a restart. The
//!   report itself is JSON produced by the calibration engine; the data layer
//!   only stores and returns it, so the statistics live in one place.
//! - **Measurements**: the Elo a gauntlet observed for a bot, kept next to the
//!   bot's reference setting rather than replacing it.
//! - **Anchors**: the one place where a human rating enters the app. A player
//!   gives their Chess.com and FIDE ratings and their measured Stockfish
//!   equivalent; that triple links the three systems, and the provisional
//!   curve can then be rebuilt through it.

use anyhow::Result;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::{Db, now};

/// One stored gauntlet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalibrationRun {
    pub id: i64,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub games: u32,
    /// The report JSON. The calibration engine owns its shape.
    pub result_json: Option<String>,
}

/// The player's cross-system anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    /// The Stockfish-equivalent rating the player's games measured.
    pub stockfish: u32,
    pub chesscom: u32,
    pub fide: u32,
    /// How many games produced the Stockfish estimate.
    pub games: u32,
}

impl Db {
    /// Open a run before the games start, so a crash still leaves a record.
    pub fn start_calibration_run(&self, profile_id: i64) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO calibration_runs (profile_id, started_at, games)
             VALUES (?1, ?2, 0)",
            params![profile_id, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Close a run with its report.
    pub fn finish_calibration_run(&self, id: i64, games: u32, result_json: &str) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE calibration_runs SET finished_at = ?1, games = ?2, result_json = ?3
             WHERE id = ?4",
            params![now(), games, result_json, id],
        )?;
        Ok(changed == 1)
    }

    /// Most recent runs first. Unfinished runs come back with no report.
    pub fn calibration_runs(&self, profile_id: i64, limit: u32) -> Result<Vec<CalibrationRun>> {
        self.cached(("calibration_runs", profile_id, limit as i64), |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, started_at, finished_at, games, result_json
                 FROM calibration_runs WHERE profile_id = ?1
                 ORDER BY started_at DESC, id DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![profile_id, limit], |r| {
                Ok(CalibrationRun {
                    id: r.get(0)?,
                    started_at: r.get(1)?,
                    finished_at: r.get(2)?,
                    games: r.get::<_, i64>(3)? as u32,
                    result_json: r.get(4)?,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(Into::into)
        })
    }

    /// Record what a gauntlet observed for one bot. The reference rating is
    /// untouched: the observation is separate information.
    pub fn record_measurement(&self, bot_id: i64, elo: u32, games: u32) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE bots SET measured_elo = ?1, measured_games = ?2, measured_at = ?3
             WHERE id = ?4",
            params![elo, games, now(), bot_id],
        )?;
        Ok(changed == 1)
    }

    /// Record a game the player finished against a ladder bot, so the anchor
    /// calculation reads real results rather than a stated preference.
    pub fn record_bot_game(
        &self,
        profile_id: i64,
        game_id: i64,
        bot_id: i64,
        player_colour: &str,
        result: &str,
        time_control: &str,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO bot_games
                (profile_id, game_id, bot_id, player_colour, result, time_control, started_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                profile_id,
                game_id,
                bot_id,
                player_colour,
                result,
                time_control,
                now()
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The ladder record row for one saved game, if there is one.
    pub fn bot_game_for(&self, game_id: i64) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM bot_games WHERE game_id = ?1 LIMIT 1",
                params![game_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Every bot the player has finished a game against, with the record.
    pub fn played_bots(&self, profile_id: i64) -> Result<Vec<(i64, u32, u32, u32)>> {
        self.cached(("played_bots", profile_id, 0), |conn| {
            let mut stmt = conn.prepare(
                "SELECT bot_id, player_colour, result FROM bot_games
                 WHERE profile_id = ?1 AND bot_id IS NOT NULL AND result IS NOT NULL",
            )?;
            let rows = stmt.query_map(params![profile_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?;
            let mut by_bot: std::collections::BTreeMap<i64, (u32, u32, u32)> =
                std::collections::BTreeMap::new();
            for row in rows {
                let (bot, colour, result) = row?;
                let entry = by_bot.entry(bot).or_insert((0, 0, 0));
                match player_outcome(&result, &colour) {
                    Some(Outcome::Win) => entry.0 += 1,
                    Some(Outcome::Draw) => entry.1 += 1,
                    Some(Outcome::Loss) => entry.2 += 1,
                    None => {}
                }
            }
            Ok(by_bot
                .into_iter()
                .map(|(id, (w, d, l))| (id, w, d, l))
                .collect())
        })
    }

    /// Store the player's anchor, replacing any previous one.
    pub fn set_anchor(&mut self, profile_id: i64, anchor: Anchor) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM calibration_anchors WHERE profile_id = ?1",
            params![profile_id],
        )?;
        tx.execute(
            "INSERT INTO calibration_anchors
                (profile_id, stockfish_elo, chesscom_elo, fide_elo, games, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                profile_id,
                anchor.stockfish,
                anchor.chesscom,
                anchor.fide,
                anchor.games,
                now()
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn anchor(&self, profile_id: i64) -> Result<Option<Anchor>> {
        self.cached(("anchor", profile_id, 0), |conn| {
            Ok(conn
                .query_row(
                    "SELECT stockfish_elo, chesscom_elo, fide_elo, games
                     FROM calibration_anchors WHERE profile_id = ?1
                     ORDER BY created_at DESC, id DESC LIMIT 1",
                    params![profile_id],
                    |r| {
                        Ok(Anchor {
                            stockfish: r.get(0)?,
                            chesscom: r.get(1)?,
                            fide: r.get(2)?,
                            games: r.get::<_, i64>(3)? as u32,
                        })
                    },
                )
                .optional()?)
        })
    }

    pub fn clear_anchor(&self, profile_id: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM calibration_anchors WHERE profile_id = ?1",
            params![profile_id],
        )?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Win,
    Draw,
    Loss,
}

/// Read a stored result from the player's point of view. A missing or
/// unfinished result is not counted, never guessed.
fn player_outcome(result: &str, player_colour: &str) -> Option<Outcome> {
    let white_won = match result {
        "1-0" => true,
        "0-1" => false,
        "1/2-1/2" => return Some(Outcome::Draw),
        _ => return None,
    };
    let player_white = player_colour.eq_ignore_ascii_case("white");
    Some(if white_won == player_white {
        Outcome::Win
    } else {
        Outcome::Loss
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.seed_rating_map().unwrap();
        db.seed_builtin_bots().unwrap();
        db
    }

    #[test]
    fn a_run_is_recorded_and_listed_newest_first() {
        let db = db();
        let profile = db.profiles().unwrap()[0].id;
        let id = db.start_calibration_run(profile).unwrap();
        assert!(
            db.calibration_runs(profile, 10).unwrap()[0]
                .finished_at
                .is_none()
        );
        db.finish_calibration_run(id, 20, r#"{"pairings":[]}"#)
            .unwrap();
        let runs = db.calibration_runs(profile, 10).unwrap();
        assert_eq!(runs[0].id, id);
        assert_eq!(runs[0].games, 20);
        assert_eq!(runs[0].result_json.as_deref(), Some(r#"{"pairings":[]}"#));
        assert!(runs[0].finished_at.is_some());

        // Another run sorts above it, and the history is per profile.
        let second = db.start_calibration_run(profile).unwrap();
        assert_eq!(db.calibration_runs(profile, 10).unwrap()[0].id, second);
        let other = db.create_profile("Other", "Pawn").unwrap();
        assert!(db.calibration_runs(other, 10).unwrap().is_empty());
    }

    #[test]
    fn a_measurement_is_stored_next_to_the_reference() {
        let db = db();
        let bot = db
            .ladder()
            .unwrap()
            .into_iter()
            .find(|b| b.name == "Pawn Sprout")
            .unwrap();
        assert!(db.record_measurement(bot.id, 742, 24).unwrap());
        let after = db
            .bot(bot.id, db.profiles().unwrap()[0].id)
            .unwrap()
            .unwrap();
        assert_eq!(
            after.reference_elo, bot.reference_elo,
            "the setting is unchanged"
        );
        assert_eq!(after.measured_elo, Some(742));
        assert_eq!(after.measured_games, 24);
        assert_eq!(after.display_elo(), 742);
    }

    #[test]
    fn bot_games_count_from_the_players_side_only() {
        let db = db();
        let profile = db.profiles().unwrap()[0].id;
        let bot = db.ladder().unwrap()[0].id;
        let g = db
            .save_game(
                profile,
                &crate::data::NewGame {
                    white: "Player",
                    black: "Pawn Sprout",
                    white_elo: None,
                    black_elo: None,
                    result: "*",
                    time_control: None,
                    eco: None,
                    opening: None,
                    played_at: now(),
                    pgn: "",
                    time_class: None,
                    player_colour: Some("white"),
                },
            )
            .unwrap();
        assert!(db.bot_game_for(g).unwrap().is_none(), "not recorded yet");
        db.record_bot_game(profile, g, bot, "white", "1-0", "")
            .unwrap();
        assert!(db.bot_game_for(g).unwrap().is_some());
        db.record_bot_game(profile, g, bot, "white", "0-1", "")
            .unwrap();
        db.record_bot_game(profile, g, bot, "black", "1-0", "")
            .unwrap();
        db.record_bot_game(profile, g, bot, "black", "1/2-1/2", "")
            .unwrap();
        // An unfinished game is not counted as anything.
        db.record_bot_game(profile, g, bot, "white", "*", "")
            .unwrap();

        let played = db.played_bots(profile).unwrap();
        assert_eq!(played.len(), 1);
        assert_eq!(played[0], (bot, 1, 1, 2));

        // Another profile sees none of it.
        let other = db.create_profile("Other", "Pawn").unwrap();
        assert!(db.played_bots(other).unwrap().is_empty());
    }

    #[test]
    fn an_anchor_round_trips_and_can_be_replaced_or_cleared() {
        let mut db = db();
        let profile = db.profiles().unwrap()[0].id;
        assert!(db.anchor(profile).unwrap().is_none());

        let first = Anchor {
            stockfish: 1100,
            chesscom: 1250,
            fide: 1150,
            games: 12,
        };
        db.set_anchor(profile, first).unwrap();
        assert_eq!(db.anchor(profile).unwrap(), Some(first));

        let second = Anchor {
            stockfish: 1180,
            chesscom: 1320,
            fide: 1210,
            games: 30,
        };
        db.set_anchor(profile, second).unwrap();
        assert_eq!(
            db.anchor(profile).unwrap(),
            Some(second),
            "the newest anchor wins"
        );

        db.clear_anchor(profile).unwrap();
        assert!(db.anchor(profile).unwrap().is_none());
    }
}
