//! Home dashboard read model.
//!
//! The Home screen needs its recent games, puzzle progress, next lesson,
//! review count and this week's practised days in one worker pass. These
//! queries run on that worker so the interface thread never parses a PGN or
//! touches SQLite directly.

use rusqlite::params;
use shakmaty::Color;

use super::catalog::{estimate_time_class, move_count_label, replay_final, time_control_label};
use super::{Db, format_date, parse_date};
use crate::import::{PlayerResult, TimeClass};

/// One recent game as the Home history table shows it.
#[derive(Clone, Debug)]
pub struct HomeGame {
    pub id: i64,
    pub white: String,
    pub black: String,
    pub white_elo: Option<i64>,
    pub black_elo: Option<i64>,
    /// `1-0`, `0-1`, `1/2-1/2` or empty when unknown.
    pub result: String,
    pub time_control: Option<String>,
    pub time_class: Option<TimeClass>,
    pub player_colour: Option<Color>,
    pub played_at: Option<i64>,
    pub imported_at: i64,
    pub plies: usize,
    pub accuracy_white: Option<f64>,
    pub accuracy_black: Option<f64>,
}

impl HomeGame {
    /// A compact clock badge, e.g. `10+0 · Rapid` (same as the catalog).
    pub fn clock_label(&self) -> String {
        let tc = self.time_control.as_deref().and_then(time_control_label);
        match (tc, self.time_class) {
            (Some(tc), Some(class)) => {
                if tc == class.label() || (tc == "Daily" && class == TimeClass::Correspondence) {
                    tc
                } else {
                    format!("{tc} · {}", class.label())
                }
            }
            (Some(tc), None) => tc,
            (None, Some(class)) => class.label().to_string(),
            (None, None) => "-".into(),
        }
    }

    /// The player's outcome from their own point of view.
    pub fn result_for_player(&self) -> PlayerResult {
        match (self.player_colour, self.result.as_str()) {
            (Some(Color::White), "1-0") | (Some(Color::Black), "0-1") => PlayerResult::Win,
            (_, "1/2-1/2") => PlayerResult::Draw,
            (Some(Color::White), "0-1") | (Some(Color::Black), "1-0") => PlayerResult::Loss,
            _ => PlayerResult::Unknown,
        }
    }

    /// Both sides' accuracy when a completed review exists.
    pub fn accuracy_pair(&self) -> Option<(f64, f64)> {
        match (self.accuracy_white, self.accuracy_black) {
            (Some(w), Some(b)) => Some((w, b)),
            _ => None,
        }
    }

    /// The opponent's name from the player's point of view.
    pub fn opponent(&self) -> String {
        match self.player_colour {
            Some(Color::White) => self.black.clone(),
            Some(Color::Black) => self.white.clone(),
            None => self.black.clone(),
        }
    }

    /// The player's rating in this game, when known.
    pub fn player_rating(&self) -> Option<i64> {
        match self.player_colour {
            Some(Color::White) => self.white_elo,
            Some(Color::Black) => self.black_elo,
            None => self.white_elo.or(self.black_elo),
        }
    }

    /// Move count label, e.g. `40 moves`.
    pub fn moves_label(&self) -> String {
        move_count_label(self.plies)
    }

    /// The game's date as `YYYY-MM-DD`.
    pub fn date_label(&self) -> String {
        format_date(self.played_at.unwrap_or(self.imported_at))
    }
}

/// Ply count read from the PGN move text, as a fallback when a replay fails.
fn pgn_plies(pgn: &str) -> usize {
    let body = pgn
        .lines()
        .filter(|l| !l.trim_start().starts_with('[') && !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut n = 0;
    for tok in body.split_whitespace() {
        if tok.starts_with('{') || tok.starts_with(';') {
            continue;
        }
        let t = tok.trim_end_matches('.');
        if t.chars().all(|c| c.is_ascii_digit())
            || t == "1-0"
            || t == "0-1"
            || t == "1/2-1/2"
            || t == "*"
        {
            continue;
        }
        if tok.contains('.') && tok.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            if tok.split('.').next_back().is_some_and(|m| !m.is_empty()) {
                n += 1;
            }
            continue;
        }
        n += 1;
    }
    n
}

impl Db {
    /// The newest games in a profile, including local bot games, with the
    /// latest completed review's accuracy for each side.
    pub fn home_games(&self, profile_id: i64, limit: u32) -> anyhow::Result<Vec<HomeGame>> {
        let mut stmt = self.conn.prepare(
            "SELECT g.id, g.white, g.black, g.white_elo, g.black_elo, COALESCE(g.result, ''),
                    g.time_control, g.time_class, g.player_colour, g.played_at, g.imported_at, g.pgn,
                    (SELECT r.accuracy_white FROM reviews r
                      WHERE r.game_id = g.id AND r.accuracy_white IS NOT NULL
                      ORDER BY r.created_at DESC, r.id DESC LIMIT 1),
                    (SELECT r.accuracy_black FROM reviews r
                      WHERE r.game_id = g.id AND r.accuracy_white IS NOT NULL
                      ORDER BY r.created_at DESC, r.id DESC LIMIT 1)
             FROM games g
             WHERE g.profile_id = ?1
             ORDER BY COALESCE(g.played_at, g.imported_at) DESC, g.id DESC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![profile_id, limit], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, Option<i64>>(9)?,
                    r.get::<_, i64>(10)?,
                    r.get::<_, String>(11)?,
                    r.get::<_, Option<f64>>(12)?,
                    r.get::<_, Option<f64>>(13)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Ok(rows
            .into_iter()
            .map(
                |(
                    id,
                    white,
                    black,
                    white_elo,
                    black_elo,
                    result,
                    time_control,
                    time_class,
                    player_colour,
                    played_at,
                    imported_at,
                    pgn,
                    accuracy_white,
                    accuracy_black,
                )| {
                    let raw_tc = time_control.filter(|v| !v.trim().is_empty());
                    let time_class = time_class
                        .as_deref()
                        .and_then(TimeClass::parse)
                        .or_else(|| raw_tc.as_deref().and_then(estimate_time_class));
                    let player_colour = match player_colour.as_deref() {
                        Some("white") => Some(Color::White),
                        Some("black") => Some(Color::Black),
                        _ => None,
                    };
                    let plies = replay_final(&pgn)
                        .map(|r| r.plies)
                        .unwrap_or_else(|| pgn_plies(&pgn));
                    HomeGame {
                        id,
                        white,
                        black,
                        white_elo,
                        black_elo,
                        result,
                        time_control: raw_tc,
                        time_class,
                        player_colour,
                        played_at,
                        imported_at,
                        plies,
                        accuracy_white,
                        accuracy_black,
                    }
                },
            )
            .collect())
    }

    /// Days between `from_day` and `to_day` (inclusive) where the player
    /// finished at least one item.
    pub fn practiced_days(
        &self,
        profile_id: i64,
        from_day: &str,
        to_day: &str,
    ) -> anyhow::Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT day FROM today_days
             WHERE profile_id = ?1 AND day >= ?2 AND day <= ?3 AND items_done > 0
             ORDER BY day",
        )?;
        let rows = stmt
            .query_map(params![profile_id, from_day, to_day], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(rows)
    }
}

/// The seven dates (Monday to Sunday) of the week containing `day`.
pub fn week_days(day: &str) -> Vec<String> {
    let Some(secs) = parse_date(day) else {
        return vec![day.to_string(); 7];
    };
    let days = secs.div_euclid(86_400);
    // 1970-01-01 was a Thursday, so Monday is three days before it.
    let offset = (days + 3).rem_euclid(7);
    let monday = secs - offset * 86_400;
    (0..7).map(|i| format_date(monday + i * 86_400)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_week_runs_monday_to_sunday_around_its_day() {
        // 2026-12-21 is a Monday.
        let week = week_days("2026-12-21");
        assert_eq!(week.len(), 7);
        assert_eq!(week[0], "2026-12-21");
        assert_eq!(week[6], "2026-12-27");
        // A Sunday belongs to the week that started six days earlier.
        let sunday = week_days("2026-12-27");
        assert_eq!(sunday[0], "2026-12-21");
        assert_eq!(sunday[6], "2026-12-27");
    }
}
