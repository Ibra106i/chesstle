//! Lichess's games export.
//!
//! One request per account, one game per line (newline-delimited JSON) or one
//! game per chunk of PGN text. Either way the reply is consumed incrementally,
//! so a 50 000-game account is imported with the memory of a single game.
//!
//! An optional personal token raises the rate limit. It travels in the
//! `Authorization` header only, is stored per profile, and is never written to
//! a log line or an error message.

use serde_json::Value;
use shakmaty::Color;

use super::{ImportFilters, ImportedGame, TimeClass, pgn_tag};

pub const API: &str = "https://lichess.org";

/// How the export is being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StreamFormat {
    /// One JSON object per line: keeps Lichess's ratings, speed and opening.
    #[default]
    NdJson,
    /// Standard PGN text, one game after another.
    Pgn,
}

impl StreamFormat {
    /// The name shown in the importer's format picker.
    pub fn label(self) -> &'static str {
        match self {
            StreamFormat::NdJson => "NDJSON",
            StreamFormat::Pgn => "PGN",
        }
    }

    pub fn accept(self) -> &'static str {
        match self {
            StreamFormat::NdJson => "application/x-ndjson",
            StreamFormat::Pgn => "application/x-chess-pgn",
        }
    }
}

/// The export URL for one account and one set of filters.
///
/// Filters the server understands are pushed into the query so the reply is
/// smaller; every filter is also applied locally, so a server that ignores one
/// cannot let a game through that the player excluded.
pub fn export_url(username: &str, filters: &ImportFilters) -> String {
    let mut query: Vec<String> = vec![
        "moves=true".into(),
        "tags=true".into(),
        "clocks=false".into(),
        "evals=false".into(),
        "opening=true".into(),
        "pgnInJson=true".into(),
        "sort=dateAsc".into(),
    ];
    if let Some(max) = filters.max_games {
        query.push(format!("max={max}"));
    }
    if let Some(since) = filters.since {
        query.push(format!("since={}", since.max(0) * 1000));
    }
    if let Some(until) = filters.until {
        query.push(format!("until={}", until.max(0) * 1000));
    }
    if filters.rated_only {
        query.push("rated=true".into());
    }
    if let Some(class) = filters.time_class {
        // Lichess calls correspondence "correspondence" and the rest by name.
        query.push(format!("perfType={}", class.key()));
    }
    if let Some(colour) = filters.colour {
        let side = match colour {
            Color::White => "white",
            Color::Black => "black",
        };
        query.push(format!("color={side}"));
    }
    if let Some(opening) = filters.opening.as_deref().filter(|s| !s.trim().is_empty()) {
        // The API expects a URL-encoded opening query; keep it to one token so a
        // stray `&` cannot change the request.
        let token = opening.trim().replace([' ', '&', '#', '?'], "_");
        query.push(format!("opening={token}"));
    }
    format!("{API}/api/games/user/{username}?{}", query.join("&"))
}

/// One line of the NDJSON export.
pub fn parse_game(line: &str, player: &str) -> Result<Option<ImportedGame>, String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value: Value = serde_json::from_str(trimmed).map_err(|e| format!("game record: {e}"))?;
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("the game has no id")?;
    let url = format!("{API}/{id}");

    let white = player_name(&value, "white").ok_or("the white player is missing")?;
    let black = player_name(&value, "black").ok_or("the black player is missing")?;
    let white_lower = white.to_ascii_lowercase();
    let black_lower = black.to_ascii_lowercase();
    let player_lower = player.to_ascii_lowercase();
    let colour = if white_lower == player_lower {
        Some(Color::White)
    } else if black_lower == player_lower {
        Some(Color::Black)
    } else {
        None
    };

    let result = match value.get("winner").and_then(Value::as_str) {
        Some("white") => "1-0".to_string(),
        Some("black") => "0-1".to_string(),
        _ => "1/2-1/2".to_string(),
    };

    let variant = value
        .get("variant")
        .and_then(Value::as_str)
        .filter(|v| *v != "standard" && !v.is_empty())
        .map(str::to_string);

    let opening = value.get("opening");
    let eco = opening
        .and_then(|o| o.get("eco"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let opening_name = opening
        .and_then(|o| o.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string);

    // The platform's own PGN is preferred; when the reply omits it, the SAN
    // moves are enough to rebuild a self-contained game.
    let pgn = value
        .get("pgn")
        .and_then(Value::as_str)
        .filter(|p| !p.trim().is_empty())
        .map(str::to_string)
        .or_else(|| {
            value
                .get("moves")
                .and_then(Value::as_str)
                .filter(|m| !m.trim().is_empty())
                .map(|moves| {
                    synthesize_pgn(
                        &white,
                        &black,
                        &result,
                        moves,
                        eco.as_deref(),
                        opening_name.as_deref(),
                    )
                })
        });

    let played_at = value
        .get("lastMoveAt")
        .or_else(|| value.get("createdAt"))
        .and_then(Value::as_i64)
        .map(|ms| ms / 1000);

    Ok(Some(ImportedGame {
        external_id: id.to_string(),
        url,
        white,
        black,
        white_elo: rating(&value, "white"),
        black_elo: rating(&value, "black"),
        result,
        time_control: None,
        eco,
        opening: opening_name,
        played_at,
        rated: value.get("rated").and_then(Value::as_bool).unwrap_or(false),
        time_class: value
            .get("speed")
            .and_then(Value::as_str)
            .and_then(TimeClass::parse),
        variant,
        pgn: pgn.unwrap_or_default(),
        player: colour,
    }))
}

fn player_name(value: &Value, side: &str) -> Option<String> {
    let player = value.get("players")?.get(side)?;
    if let Some(name) = player
        .get("user")
        .and_then(|u| u.get("name"))
        .and_then(Value::as_str)
    {
        return Some(name.to_string());
    }
    // An engine opponent is described by its level instead of a user.
    player
        .get("aiLevel")
        .and_then(Value::as_i64)
        .map(|level| format!("Stockfish level {level}"))
}

fn rating(value: &Value, side: &str) -> Option<i64> {
    value
        .get("players")?
        .get(side)?
        .get("rating")
        .and_then(Value::as_i64)
}

/// Build a PGN from SAN moves when the reply carries no PGN text.
///
/// The move text is numbered by ply: a game that starts from the standard
/// position always begins with White's move.
fn synthesize_pgn(
    white: &str,
    black: &str,
    result: &str,
    moves: &str,
    eco: Option<&str>,
    opening: Option<&str>,
) -> String {
    let mut out = String::new();
    out.push_str("[Event \"Lichess game\"]\n[Site \"Lichess\"]\n");
    out.push_str(&format!("[White \"{white}\"]\n[Black \"{black}\"]\n"));
    out.push_str(&format!("[Result \"{result}\"]\n"));
    if let Some(eco) = eco {
        out.push_str(&format!("[ECO \"{eco}\"]\n"));
    }
    if let Some(opening) = opening {
        out.push_str(&format!("[Opening \"{opening}\"]\n"));
    }
    out.push('\n');

    // Comments (with clocks or evals) are removed before tokenising: the
    // export is requested without them, but a comment must never be mistaken
    // for a move if one appears anyway.
    let mut plain = String::with_capacity(moves.len());
    let mut in_comment = false;
    for ch in moves.chars() {
        match ch {
            '{' => in_comment = true,
            '}' => in_comment = false,
            c if !in_comment => plain.push(c),
            _ => {}
        }
    }
    let sans: Vec<&str> = plain
        .split_whitespace()
        .filter(|token| {
            // A `%clk` annotation, a stray result token or a move number is not
            // a move.
            !token.starts_with('%')
                && !matches!(*token, "1-0" | "0-1" | "1/2-1/2" | "*")
                && !token.ends_with('.')
        })
        .collect();

    // Numbered by ply: White's move opens each pair, so an odd final move
    // (White moved last) still reads `12. Qg6`.
    let mut movetext = String::new();
    for (ply, san) in sans.iter().enumerate() {
        if ply % 2 == 0 {
            if ply > 0 {
                movetext.push(' ');
            }
            movetext.push_str(&format!("{}. ", ply / 2 + 1));
        } else {
            movetext.push(' ');
        }
        movetext.push_str(san);
    }
    out.push_str(&movetext);
    if !movetext.is_empty() {
        out.push(' ');
    }
    out.push_str(result);
    out.push('\n');
    out
}

/// Split a streamed PGN file into one game at a time.
pub struct PgnSplitter<R: std::io::BufRead> {
    reader: R,
    headers: Vec<String>,
    body: String,
    pending: Option<String>,
    done: bool,
}

impl<R: std::io::BufRead> PgnSplitter<R> {
    pub fn new(reader: R) -> Self {
        Self {
            reader,
            headers: Vec::new(),
            body: String::new(),
            pending: None,
            done: false,
        }
    }

    /// The next game's PGN text, or `None` when the stream is finished.
    pub fn next_game(&mut self) -> Result<Option<String>, String> {
        if let Some(game) = self.pending.take() {
            return Ok(Some(game));
        }
        if self.done {
            return Ok(None);
        }
        loop {
            let mut line = String::new();
            let read = self
                .reader
                .read_line(&mut line)
                .map_err(|e| format!("read failed: {e}"))?;
            if read == 0 {
                self.done = true;
                if self.headers.is_empty() && self.body.trim().is_empty() {
                    return Ok(None);
                }
                return Ok(Some(self.take_game()));
            }
            let trimmed = line.trim_end();
            if trimmed.starts_with('[') {
                if !self.body.trim().is_empty() {
                    // Headers of the next game after a finished one.
                    let finished = self.take_game();
                    self.headers.push(trimmed.to_string());
                    return Ok(Some(finished));
                }
                self.headers.push(trimmed.to_string());
            } else if trimmed.is_empty() {
                // The blank line between headers and moves, or between games.
            } else {
                self.body.push_str(trimmed);
                self.body.push('\n');
            }
        }
    }

    fn take_game(&mut self) -> String {
        let mut out = self.headers.join("\n");
        out.push_str("\n\n");
        out.push_str(self.body.trim_end());
        out.push('\n');
        self.headers.clear();
        self.body.clear();
        out
    }
}

/// Read one PGN game's header values from a finished stream record.
pub fn parse_pgn_game(pgn: &str, player: &str) -> Option<ImportedGame> {
    let site = pgn_tag(pgn, "Site");
    let url = site
        .as_deref()
        .and_then(|site| {
            let id = site.trim_end_matches('/').rsplit('/').next()?;
            (id.len() >= 8).then(|| format!("{API}/{id}"))
        })
        .or({
            // A Lichess export always carries `[Site "https://lichess.org/ID"]`;
            // without it there is no stable identity, so the game cannot be
            // deduplicated and is not imported.
            None
        })?;
    let white = pgn_tag(pgn, "White")?;
    let black = pgn_tag(pgn, "Black")?;
    let result = super::pgn_result(pgn).unwrap_or_else(|| "*".into());
    let player_lower = player.to_ascii_lowercase();
    let colour = if white.to_ascii_lowercase() == player_lower {
        Some(Color::White)
    } else if black.to_ascii_lowercase() == player_lower {
        Some(Color::Black)
    } else {
        None
    };
    let variant = pgn_tag(pgn, "Variant").filter(|v| v != "Standard");
    let elo = |name: &str| pgn_tag(pgn, name).and_then(|v| v.parse::<i64>().ok());
    let external_id = url.rsplit('/').next().unwrap_or_default().to_string();
    Some(ImportedGame {
        external_id,
        url,
        white,
        black,
        white_elo: elo("WhiteElo"),
        black_elo: elo("BlackElo"),
        result,
        time_control: pgn_tag(pgn, "TimeControl"),
        eco: pgn_tag(pgn, "ECO"),
        opening: pgn_tag(pgn, "Opening"),
        played_at: pgn_tag(pgn, "UTCDate")
            .or_else(|| pgn_tag(pgn, "Date"))
            .and_then(|d| parse_pgn_date(&d)),
        rated: pgn_tag(pgn, "Event")
            .map(|e| e.to_ascii_lowercase().contains("rated"))
            .unwrap_or(false),
        time_class: None,
        variant,
        pgn: pgn.to_string(),
        player: colour,
    })
}

/// `2024.03.02` to Unix seconds at midnight UTC.
fn parse_pgn_date(text: &str) -> Option<i64> {
    let mut parts = text.split('.');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(crate::data::days_from_civil(year, month, day) * 86_400)
}

/// Nothing here logs the token; this is the only header it is put into.
pub fn auth_headers(token: Option<&str>, format: StreamFormat) -> Vec<(&'static str, String)> {
    let mut headers = vec![("Accept", format.accept().to_string())];
    if let Some(token) = token.map(str::trim).filter(|t| !t.is_empty()) {
        headers.push(("Authorization", format!("Bearer {token}")));
    }
    headers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::{GameFacts, ImportError, PlayerResult};

    fn game_line(white: &str, black: &str, winner: Option<&str>) -> String {
        serde_json::json!({
            "id": "abcd1234",
            "rated": true,
            "variant": "standard",
            "speed": "blitz",
            "perf": "blitz",
            "createdAt": 1_709_366_400_000i64,
            "lastMoveAt": 1_709_366_600_000i64,
            "status": "resign",
            "players": {
                "white": {"user": {"name": white}, "rating": 2100},
                "black": {"user": {"name": black}, "rating": 2050}
            },
            "winner": winner,
            "opening": {"eco": "B10", "name": "Caro-Kann Defense"},
            "moves": "e4 c6 d4 d5",
            "pgn": "[Event \"Rated Blitz game\"]\n[Site \"https://lichess.org/abcd1234\"]\n\
                    [White \"Player\"]\n[Black \"Opponent\"]\n[Result \"1-0\"]\n\
                    [ECO \"B10\"]\n[Opening \"Caro-Kann Defense\"]\n\n1. e4 c6 2. d4 d5 1-0"
        })
        .to_string()
    }

    #[test]
    fn a_line_becomes_an_importable_game() {
        let game = parse_game(&game_line("Player", "Opponent", Some("white")), "Player")
            .unwrap()
            .unwrap();
        assert_eq!(game.url, "https://lichess.org/abcd1234");
        assert_eq!(game.external_id, "abcd1234");
        assert_eq!(game.result, "1-0");
        assert_eq!(game.player, Some(Color::White));
        assert_eq!(game.player_result(), PlayerResult::Win);
        assert_eq!(game.eco.as_deref(), Some("B10"));
        assert_eq!(game.opening.as_deref(), Some("Caro-Kann Defense"));
        assert_eq!(game.time_class, Some(TimeClass::Blitz));
        assert_eq!(game.played_at, Some(1_709_366_600));
        assert!(game.rated);
        assert_eq!(game.opponent_elo(), Some(2050));
        assert!(game.is_standard());
    }

    #[test]
    fn a_draw_has_no_winner() {
        let game = parse_game(&game_line("Player", "Opponent", None), "Player")
            .unwrap()
            .unwrap();
        assert_eq!(game.result, "1/2-1/2");
        assert_eq!(game.player_result(), PlayerResult::Draw);
    }

    #[test]
    fn a_variant_is_marked_and_not_standard() {
        let mut value: Value = serde_json::from_str(&game_line("A", "B", Some("white"))).unwrap();
        value["variant"] = Value::String("chess960".into());
        let game = parse_game(&value.to_string(), "A").unwrap().unwrap();
        assert_eq!(game.variant.as_deref(), Some("chess960"));
        assert!(!game.is_standard());
    }

    #[test]
    fn an_engine_opponent_is_named_by_its_level() {
        let value = serde_json::json!({
            "id": "efgh5678",
            "variant": "standard",
            "speed": "rapid",
            "players": {
                "white": {"user": {"name": "Player"}, "rating": 1500},
                "black": {"aiLevel": 4}
            },
            "winner": "white",
            "moves": "e4 e5"
        });
        let game = parse_game(&value.to_string(), "Player").unwrap().unwrap();
        assert_eq!(game.black, "Stockfish level 4");
        assert_eq!(game.black_elo, None);
    }

    #[test]
    fn a_game_without_a_pgn_is_rebuilt_from_its_moves() {
        let mut value: Value =
            serde_json::from_str(&game_line("Player", "Opponent", Some("white"))).unwrap();
        value.as_object_mut().unwrap().remove("pgn");
        let game = parse_game(&value.to_string(), "Player").unwrap().unwrap();
        assert!(game.pgn.contains("[White \"Player\"]"), "{}", game.pgn);
        assert!(game.pgn.contains("1. e4 c6"), "{}", game.pgn);
        assert!(game.pgn.trim_end().ends_with("1-0"));
        // And the rebuilt text parses as a real game.
        let parsed = crate::chess_core::parse_pgn(&game.pgn).unwrap();
        assert_eq!(parsed[0].sans, vec!["e4", "c6", "d4", "d5"]);
    }

    #[test]
    fn a_line_without_an_id_is_rejected() {
        let value = serde_json::json!({"winner": "white", "moves": "e4"});
        assert!(parse_game(&value.to_string(), "Player").is_err());
        // A blank line in the stream is simply not a game.
        assert_eq!(parse_game("", "Player").unwrap(), None);
    }

    #[test]
    fn the_export_url_carries_the_filters_the_server_understands() {
        let filters = ImportFilters {
            since: Some(1_700_000_000),
            until: Some(1_700_100_000),
            max_games: Some(200),
            rated_only: true,
            time_class: Some(TimeClass::Blitz),
            colour: Some(Color::Black),
            opening: Some("Caro Kann".into()),
            ..Default::default()
        };
        let url = export_url("Player", &filters);
        assert!(url.starts_with("https://lichess.org/api/games/user/Player?"));
        assert!(url.contains("since=1700000000000"), "{url}");
        assert!(url.contains("until=1700100000000"), "{url}");
        assert!(url.contains("max=200"), "{url}");
        assert!(url.contains("rated=true"), "{url}");
        assert!(url.contains("perfType=blitz"), "{url}");
        assert!(url.contains("color=black"), "{url}");
        assert!(url.contains("opening=Caro_Kann"), "{url}");
        assert!(url.contains("sort=dateAsc"), "{url}");
        assert!(url.contains("pgnInJson=true"), "{url}");

        // No filters, no narrowing parameters.
        let bare = export_url("Player", &ImportFilters::default());
        assert!(!bare.contains("since="), "{bare}");
        assert!(!bare.contains("rated=true"), "{bare}");
    }

    #[test]
    fn the_token_is_only_ever_a_header() {
        let headers = auth_headers(Some("lip_secret"), StreamFormat::NdJson);
        assert_eq!(headers[0].1, "application/x-ndjson");
        assert_eq!(headers[1].0, "Authorization");
        assert_eq!(headers[1].1, "Bearer lip_secret");
        // An empty token is not sent at all.
        let headers = auth_headers(Some("  "), StreamFormat::NdJson);
        assert_eq!(headers.len(), 1);
        // And the error text for a rejected token never echoes it.
        assert!(!ImportError::Unauthorized.message().contains("lip_"));
    }

    #[test]
    fn a_pgn_stream_is_split_into_games() {
        let stream = "[Event \"Rated Blitz game\"]\n[Site \"https://lichess.org/aaaaaaaa\"]\n\
                      [White \"A\"]\n[Black \"B\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n\n\
                      [Event \"Rated Blitz game\"]\n[Site \"https://lichess.org/bbbbbbbb\"]\n\
                      [White \"C\"]\n[Black \"D\"]\n[Result \"0-1\"]\n\n1. d4 d5 0-1\n";
        let mut splitter = PgnSplitter::new(stream.as_bytes());
        let first = splitter.next_game().unwrap().unwrap();
        let second = splitter.next_game().unwrap().unwrap();
        assert!(first.contains("[White \"A\"]"));
        assert!(first.contains("1. e4 e5"));
        assert!(second.contains("[White \"C\"]"));
        assert_eq!(splitter.next_game().unwrap(), None);

        let game = parse_pgn_game(&first, "A").unwrap();
        assert_eq!(game.url, "https://lichess.org/aaaaaaaa");
        assert_eq!(game.result, "1-0");
        assert_eq!(game.player, Some(Color::White));
    }

    #[test]
    fn pgn_dates_become_timestamps() {
        assert_eq!(parse_pgn_date("1970.01.01"), Some(0));
        assert_eq!(parse_pgn_date("2024.03.02"), Some(1_709_337_600));
        assert_eq!(parse_pgn_date("????.??.??"), None);
    }
}
