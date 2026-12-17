//! Chess.com's public API.
//!
//! Three endpoints matter: the archive list, one month of games, and the
//! player's current ratings. A month is streamed element by element (see
//! [`crate::import::json`]), so an archive never has to fit in memory.
//!
//! The API asks for serial requests and a descriptive agent, which is why the
//! sync loop for this platform waits for each month before asking for the next.

use serde_json::Value;
use shakmaty::Color;

use super::http::{RetryPolicy, Transport, get_with_retry};
use super::json::ArrayReader;
use super::{Cancel, ImportError, ImportedGame, TimeClass, pgn_tag};
use crate::data::days_from_civil;

pub const API: &str = "https://api.chess.com/pub";

/// One month of one player's games.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveMonth {
    pub year: u32,
    pub month: u32,
    pub url: String,
}

impl ArchiveMonth {
    /// `2024/03`, for the progress line.
    pub fn label(&self) -> String {
        format!("{:04}/{:02}", self.year, self.month)
    }

    /// First instant of the month, UTC, so a "since" cursor can compare months.
    fn start_unix(&self) -> i64 {
        days_from_civil(self.year as i64, self.month as i64, 1) * 86_400
    }
}

fn archives_url(username: &str) -> String {
    format!("{API}/player/{username}/games/archives")
}

/// The archive URL, kept for the tests that pin the public API's shape.
#[cfg(test)]
pub fn month_url(username: &str, year: u32, month: u32) -> String {
    format!("{API}/player/{username}/games/{year:04}/{month:02}")
}

fn stats_url(username: &str) -> String {
    format!("{API}/player/{username}/stats")
}

/// Every month this player has games in, oldest first.
///
/// The API returns them newest first; the spec asks for oldest-to-newest
/// processing, so the order is reversed here rather than at each call site.
pub fn archives(
    transport: &dyn Transport,
    username: &str,
    cancel: &Cancel,
    policy: RetryPolicy,
) -> Result<Vec<ArchiveMonth>, ImportError> {
    let mut response = get_with_retry(
        transport,
        &archives_url(username),
        &[("Accept", "application/json".into())],
        cancel,
        policy,
    )
    .map_err(|e| match e {
        ImportError::NotFound(_) => ImportError::NotFound(username.to_string()),
        other => other,
    })?;
    let body = response.read_to_string()?;
    let value: Value = serde_json::from_str(&body)
        .map_err(|e| ImportError::Parse(format!("archive list: {e}")))?;
    let mut months: Vec<ArchiveMonth> = value
        .get("archives")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .filter_map(month_from_url)
                .collect()
        })
        .unwrap_or_default();
    months.sort_by_key(|m| (m.year, m.month));
    Ok(months)
}

/// Read `.../games/2024/03` back into a month, so the list needs no extra state.
fn month_from_url(url: &str) -> Option<ArchiveMonth> {
    let mut parts = url.trim_end_matches('/').rsplit('/');
    let month = parts.next()?.parse::<u32>().ok()?;
    let year = parts.next()?.parse::<u32>().ok()?;
    if !(1..=12).contains(&month) || year < 2007 {
        return None;
    }
    Some(ArchiveMonth {
        year,
        month,
        url: url.trim_end_matches('/').to_string(),
    })
}

/// The months worth asking for when the player already has games up to `since`.
///
/// An incremental sync should not re-download a decade of archives, but it must
/// include the month the cursor falls in: that month's file is rewritten as new
/// games are added to it.
pub fn months_since(months: &[ArchiveMonth], since: Option<i64>) -> Vec<ArchiveMonth> {
    let Some(since) = since else {
        return months.to_vec();
    };
    months
        .iter()
        .filter(|m| {
            let end_of_month = m.start_unix() + 32 * 86_400;
            end_of_month > since
        })
        .cloned()
        .collect()
}

/// The player's current ratings, by category.
///
/// Chess.com keeps a "last" record per time control; that is the rating the
/// player had at their most recent game in that category.
pub fn ratings(
    transport: &dyn Transport,
    username: &str,
    cancel: &Cancel,
    policy: RetryPolicy,
) -> Result<Vec<(String, i64)>, ImportError> {
    let mut response = get_with_retry(
        transport,
        &stats_url(username),
        &[("Accept", "application/json".into())],
        cancel,
        policy,
    )?;
    let body = response.read_to_string()?;
    let value: Value = serde_json::from_str(&body)
        .map_err(|e| ImportError::Parse(format!("player stats: {e}")))?;
    let mut out = Vec::new();
    for (key, category) in [
        ("chess_bullet", "bullet"),
        ("chess_blitz", "blitz"),
        ("chess_rapid", "rapid"),
        ("chess_daily", "daily"),
    ] {
        if let Some(rating) = value
            .get(key)
            .and_then(|v| v.get("last"))
            .and_then(|v| v.get("rating"))
            .and_then(Value::as_i64)
        {
            out.push((category.to_string(), rating));
        }
    }
    Ok(out)
}

/// One game from a month's `games` array.
///
/// Returns `Ok(None)` for a game that cannot be imported honestly: no URL to
/// deduplicate on, no PGN to review, or a variant the local rules engine cannot
/// replay. Those are counted, not silently dropped.
pub fn parse_game(element: &str, player: &str) -> Result<Option<ImportedGame>, String> {
    let value: Value = serde_json::from_str(element).map_err(|e| format!("game record: {e}"))?;

    let url = value
        .get("url")
        .and_then(Value::as_str)
        .filter(|u| u.starts_with("https://"))
        .ok_or("the game has no URL")?
        .trim_end_matches('/')
        .to_string();
    let pgn = match value.get("pgn").and_then(Value::as_str) {
        Some(pgn) if !pgn.trim().is_empty() => pgn.to_string(),
        _ => return Ok(None),
    };
    let rules = value
        .get("rules")
        .and_then(Value::as_str)
        .unwrap_or("chess");
    if rules != "chess" {
        // Chess960, Bughouse, King of the Hill: stored nowhere, because every
        // review in this app is played by the standard rules engine.
        return Ok(None);
    }

    let white = player_name(&value, "white");
    let black = player_name(&value, "black");
    let white_elo = player_rating(&value, "white");
    let black_elo = player_rating(&value, "black");
    let player_lower = player.to_ascii_lowercase();
    let player_colour = if white.to_ascii_lowercase() == player_lower {
        Some(Color::White)
    } else if black.to_ascii_lowercase() == player_lower {
        Some(Color::Black)
    } else {
        None
    };

    let result = match (side_outcome(&value, "white"), side_outcome(&value, "black")) {
        (Some("win"), _) => "1-0".to_string(),
        (_, Some("win")) => "0-1".to_string(),
        (Some("draw"), _) | (_, Some("draw")) => "1/2-1/2".to_string(),
        // A record with no outcome at all (an abandoned game, say) still has
        // the PGN's own result as a last word.
        _ => pgn_tag(&pgn, "Result").unwrap_or_else(|| "*".to_string()),
    };

    let time_class = match value.get("time_class").and_then(Value::as_str) {
        Some(text) => TimeClass::parse(text),
        None => None,
    };

    Ok(Some(ImportedGame {
        external_id: value
            .get("uuid")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| url.clone()),
        url,
        white,
        black,
        white_elo,
        black_elo,
        result,
        time_control: value
            .get("time_control")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| pgn_tag(&pgn, "TimeControl")),
        eco: pgn_tag(&pgn, "ECO"),
        opening: pgn_tag(&pgn, "Opening"),
        played_at: value.get("end_time").and_then(Value::as_i64),
        rated: value.get("rated").and_then(Value::as_bool).unwrap_or(false),
        time_class,
        variant: None,
        pgn,
        player: player_colour,
    }))
}

fn player_name(value: &Value, side: &str) -> String {
    value
        .get(side)
        .and_then(|s| s.get("username"))
        .and_then(Value::as_str)
        .unwrap_or("?")
        .to_string()
}

fn player_rating(value: &Value, side: &str) -> Option<i64> {
    value
        .get(side)
        .and_then(|s| s.get("rating"))
        .and_then(Value::as_i64)
}

/// How one side's result token reads: a win, a draw, or a loss.
///
/// Chess.com names a draw by its cause (`agreed`, `repetition`, `stalemate`,
/// `insufficient`, `50move`) as often as by the word "draw", and every other
/// token (checkmated, resigned, timeout, abandoned) is a loss for that side.
fn side_outcome(value: &Value, side: &str) -> Option<&'static str> {
    let text = side_result(value, side)?;
    Some(match text.as_str() {
        "win" => "win",
        "agreed" | "repetition" | "stalemate" | "insufficient" | "50move"
        | "timevsinsufficient" => "draw",
        _ => "loss",
    })
}

fn side_result(value: &Value, side: &str) -> Option<String> {
    value
        .get(side)
        .and_then(|s| s.get("result"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Stream the `games` array of one month.
pub fn month_stream(
    transport: &dyn Transport,
    month: &ArchiveMonth,
    cancel: &Cancel,
    policy: RetryPolicy,
) -> Result<ArrayReader<Box<dyn std::io::BufRead>>, ImportError> {
    let response = get_with_retry(
        transport,
        &month.url,
        &[("Accept", "application/json".into())],
        cancel,
        policy,
    )?;
    ArrayReader::open(response.body, "games").map_err(ImportError::Parse)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::GameFacts;
    use crate::import::http::testing::FakeTransport;

    fn month_json() -> String {
        serde_json::json!({
            "archives": [
                "https://api.chess.com/pub/player/carlsen/games/2024/03",
                "https://api.chess.com/pub/player/carlsen/games/2024/01",
                "https://api.chess.com/pub/player/carlsen/games/2024/02"
            ]
        })
        .to_string()
    }

    fn game_json(
        url: &str,
        white: &str,
        black: &str,
        white_result: &str,
        black_result: &str,
    ) -> String {
        serde_json::json!({
            "url": url,
            "pgn": "[Event \"Live Chess\"]\n[Site \"Chess.com\"]\n[Date \"2024.03.02\"]\n\
                    [White \"Player\"]\n[Black \"Opponent\"]\n[Result \"1-0\"]\n\
                    [ECO \"B10\"]\n[Opening \"Caro-Kann Defense\"]\n[TimeControl \"600\"]\n\n\
                    1. e4 c6 2. d4 d5 1-0",
            "time_control": "600",
            "end_time": 1_709_366_400i64,
            "rated": true,
            "time_class": "rapid",
            "rules": "chess",
            "uuid": "abc-123",
            "white": {"username": white, "rating": 1800, "result": white_result},
            "black": {"username": black, "rating": 1750, "result": black_result}
        })
        .to_string()
    }

    #[test]
    fn archives_are_ordered_oldest_first() {
        let transport = FakeTransport::new();
        transport.ok(month_json());
        let months = archives(
            &transport,
            "carlsen",
            &Cancel::new(),
            RetryPolicy::instant(),
        )
        .unwrap();
        assert_eq!(months.len(), 3);
        assert_eq!(months[0].label(), "2024/01");
        assert_eq!(months[2].label(), "2024/03");
        assert!(transport.last_url().unwrap().ends_with("/games/archives"));
    }

    #[test]
    fn an_unknown_player_is_reported_by_name() {
        let transport = FakeTransport::new();
        transport.push(404, None, "");
        let err =
            archives(&transport, "nobody", &Cancel::new(), RetryPolicy::instant()).unwrap_err();
        assert_eq!(err, ImportError::NotFound("nobody".into()));
        assert!(err.message().contains("nobody"));
    }

    #[test]
    fn an_empty_archive_list_is_not_an_error() {
        let transport = FakeTransport::new();
        transport.ok(r#"{"archives":[]}"#);
        let months = archives(&transport, "new", &Cancel::new(), RetryPolicy::instant()).unwrap();
        assert!(months.is_empty());
    }

    #[test]
    fn a_since_cursor_keeps_only_the_months_that_can_hold_new_games() {
        let transport = FakeTransport::new();
        transport.ok(month_json());
        let months = archives(
            &transport,
            "carlsen",
            &Cancel::new(),
            RetryPolicy::instant(),
        )
        .unwrap();
        // Mid-February: January cannot contain anything new, February can.
        let feb_15 = days_from_civil(2024, 2, 15) * 86_400;
        let recent = months_since(&months, Some(feb_15));
        assert_eq!(
            recent.iter().map(ArchiveMonth::label).collect::<Vec<_>>(),
            vec!["2024/02", "2024/03"]
        );
        // No cursor means everything.
        assert_eq!(months_since(&months, None).len(), 3);
    }

    #[test]
    fn a_game_record_becomes_an_importable_game() {
        let json = game_json(
            "https://www.chess.com/game/live/1",
            "Player",
            "Opponent",
            "win",
            "checkmated",
        );
        let game = parse_game(&json, "Player").unwrap().unwrap();
        assert_eq!(game.url, "https://www.chess.com/game/live/1");
        assert_eq!(game.external_id, "abc-123");
        assert_eq!(game.result, "1-0");
        assert_eq!(game.player, Some(Color::White));
        assert_eq!(game.player_result(), crate::import::PlayerResult::Win);
        assert_eq!(game.time_class, Some(TimeClass::Rapid));
        assert!(game.rated);
        assert_eq!(game.played_at, Some(1_709_366_400));
        assert_eq!(game.eco.as_deref(), Some("B10"));
        assert_eq!(game.opening.as_deref(), Some("Caro-Kann Defense"));
        assert_eq!(game.white_elo, Some(1800));
        assert_eq!(game.opponent_elo(), Some(1750));
    }

    #[test]
    fn being_checkmated_is_a_loss_from_the_players_side() {
        let json = game_json(
            "https://www.chess.com/game/live/2",
            "Player",
            "Opponent",
            "checkmated",
            "win",
        );
        let game = parse_game(&json, "Player").unwrap().unwrap();
        assert_eq!(game.result, "0-1");
        assert_eq!(game.player_result(), crate::import::PlayerResult::Loss);
    }

    #[test]
    fn a_draw_is_read_from_either_side() {
        let json = game_json(
            "https://www.chess.com/game/live/3",
            "Player",
            "Opponent",
            "agreed",
            "agreed",
        );
        let game = parse_game(&json, "Player").unwrap().unwrap();
        assert_eq!(game.result, "1/2-1/2");
        assert_eq!(game.player_result(), crate::import::PlayerResult::Draw);
    }

    #[test]
    fn games_that_cannot_be_reviewed_are_skipped_rather_than_stored_broken() {
        // A variant.
        let mut value: Value = serde_json::from_str(&game_json(
            "https://www.chess.com/game/live/4",
            "Player",
            "Opponent",
            "win",
            "checkmated",
        ))
        .unwrap();
        value["rules"] = Value::String("chess960".into());
        assert_eq!(parse_game(&value.to_string(), "Player").unwrap(), None);

        // An abandoned game with no PGN at all.
        let mut value: Value = serde_json::from_str(&game_json(
            "https://www.chess.com/game/live/5",
            "Player",
            "Opponent",
            "abandoned",
            "win",
        ))
        .unwrap();
        value.as_object_mut().unwrap().remove("pgn");
        assert_eq!(parse_game(&value.to_string(), "Player").unwrap(), None);

        // A record with no URL cannot be deduplicated, so it is not stored.
        let mut value: Value = serde_json::from_str(&game_json(
            "https://www.chess.com/game/live/6",
            "Player",
            "Opponent",
            "win",
            "checkmated",
        ))
        .unwrap();
        value.as_object_mut().unwrap().remove("url");
        assert!(parse_game(&value.to_string(), "Player").is_err());
    }

    #[test]
    fn ratings_are_read_per_category() {
        let transport = FakeTransport::new();
        transport.ok(serde_json::json!({
            "chess_blitz": {"last": {"rating": 3200, "date": 1}},
            "chess_rapid": {"last": {"rating": 3100, "date": 1}},
            "chess_daily": {"last": {"rating": 2900, "date": 1}}
        })
        .to_string());
        let ratings = ratings(
            &transport,
            "carlsen",
            &Cancel::new(),
            RetryPolicy::instant(),
        )
        .unwrap();
        assert_eq!(
            ratings,
            vec![
                ("blitz".to_string(), 3200),
                ("rapid".to_string(), 3100),
                ("daily".to_string(), 2900)
            ]
        );
    }

    #[test]
    fn a_month_streams_its_games_in_order() {
        let transport = FakeTransport::new();
        transport.ok(format!(
            r#"{{"games":[{},{}]}}"#,
            game_json(
                "https://www.chess.com/game/live/7",
                "A",
                "B",
                "win",
                "checkmated"
            ),
            game_json(
                "https://www.chess.com/game/live/8",
                "C",
                "D",
                "win",
                "checkmated"
            )
        ));
        let month = ArchiveMonth {
            year: 2024,
            month: 3,
            url: month_url("carlsen", 2024, 3),
        };
        let mut stream =
            month_stream(&transport, &month, &Cancel::new(), RetryPolicy::instant()).unwrap();
        let mut urls = Vec::new();
        while let Some(element) = stream.next_element().unwrap() {
            let game = parse_game(&element, "A").unwrap().unwrap();
            urls.push(game.url);
        }
        assert_eq!(urls.len(), 2);
        assert!(urls[0].ends_with("/7"));
        assert_eq!(
            transport.last_url().as_deref(),
            Some("https://api.chess.com/pub/player/carlsen/games/2024/03")
        );
    }
}
