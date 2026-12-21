//! The Game Catalog: every imported platform game for one profile, read in the
//! shape the catalog screen lists it by.
//!
//! The query joins what the rest of the app already stores (the account the
//! game came through, the latest completed review, the queue row), so the
//! catalog never keeps a second copy of anything. What the platforms only put
//! in the PGN header (termination, rating change, opening name) is read from
//! the stored PGN here, once, when the rows are loaded.
//!
//! Filtering and sorting are plain functions over the loaded rows, so the same
//! logic the screen uses is what the tests exercise.

use anyhow::Result;
use rusqlite::params;
use shakmaty::Color;

use super::Db;
use crate::import::{GameFacts, Platform, PlayerResult, TimeClass};

/// One catalog game as the list needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogRow {
    pub id: i64,
    pub platform: Platform,
    pub url: String,
    pub white: String,
    pub black: String,
    pub white_elo: Option<i64>,
    pub black_elo: Option<i64>,
    pub result: String,
    /// The platform's time control tag or column value, e.g. `600` or `300+3`.
    pub time_control: Option<String>,
    pub time_class: Option<TimeClass>,
    pub player_colour: Option<Color>,
    pub rated: bool,
    pub eco: Option<String>,
    /// Human opening name: DB column, `Opening` tag, `ECOUrl` slug, or `ECO x`.
    pub opening: String,
    pub played_at: Option<i64>,
    pub imported_at: i64,
    /// The linked account this game was imported through, if still linked.
    pub account_username: Option<String>,
    /// Accuracy of the most recent completed review, per side.
    pub accuracy_white: Option<f64>,
    pub accuracy_black: Option<f64>,
    /// Latest queue state for this game: pending, running, done, failed, skipped.
    pub queue_state: Option<String>,
    /// Termination as the platform recorded it, mapped to a plain label.
    pub termination: Option<String>,
    pub white_rating_diff: Option<i32>,
    pub black_rating_diff: Option<i32>,
}

impl CatalogRow {
    /// The player's outcome, from the linked side's point of view.
    pub fn player_result(&self) -> PlayerResult {
        match (self.player_colour, self.result.as_str()) {
            (Some(Color::White), "1-0") | (Some(Color::Black), "0-1") => PlayerResult::Win,
            (_, "1/2-1/2") => PlayerResult::Draw,
            (Some(Color::White), "0-1") | (Some(Color::Black), "1-0") => PlayerResult::Loss,
            _ => PlayerResult::Unknown,
        }
    }

    /// How `colour` fared in this game.
    pub fn result_for(&self, colour: Color) -> PlayerResult {
        match (colour, self.result.as_str()) {
            (Color::White, "1-0") | (Color::Black, "0-1") => PlayerResult::Win,
            (_, "1/2-1/2") => PlayerResult::Draw,
            (Color::White, "0-1") | (Color::Black, "1-0") => PlayerResult::Loss,
            _ => PlayerResult::Unknown,
        }
    }

    /// The player's accuracy from the latest completed review, if any.
    pub fn player_accuracy(&self) -> Option<f64> {
        match self.player_colour {
            Some(Color::Black) => self.accuracy_black,
            _ => self.accuracy_white,
        }
    }

    /// A compact clock badge, e.g. `10+0 · Rapid`. Daily games say just
    /// `Daily`: the control and the class would otherwise repeat each other.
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

    fn from_parts(raw: RawRow) -> Self {
        let tags = pgn_tags(&raw.pgn);
        let tag = |name: &str| tag_value(&tags, name);
        let platform = Platform::parse(&raw.platform).unwrap_or(Platform::ChessCom);
        let player_colour = match raw.player_colour.as_deref() {
            Some("white") => Some(Color::White),
            Some("black") => Some(Color::Black),
            _ => None,
        };

        let raw_tc = raw
            .time_control
            .clone()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| tag("TimeControl").map(str::to_string));
        let time_class = raw
            .time_class
            .as_deref()
            .and_then(TimeClass::parse)
            .or_else(|| {
                tag("Event").and_then(|event| {
                    let lower = event.to_ascii_lowercase();
                    ["bullet", "blitz", "rapid", "classical", "daily"]
                        .into_iter()
                        .find(|word| lower.contains(word))
                        .and_then(TimeClass::parse)
                })
            })
            .or_else(|| raw_tc.as_deref().and_then(estimate_time_class));

        let opening = opening_name(raw.opening.as_deref(), &tags, raw.eco.as_deref());

        Self {
            id: raw.id,
            platform,
            url: raw.url,
            white: raw.white,
            black: raw.black,
            white_elo: raw.white_elo,
            black_elo: raw.black_elo,
            result: raw.result,
            time_control: raw_tc,
            time_class,
            player_colour,
            rated: raw.rated,
            eco: raw.eco,
            opening,
            played_at: raw.played_at,
            imported_at: raw.imported_at,
            account_username: raw.account_username,
            accuracy_white: raw.accuracy_white,
            accuracy_black: raw.accuracy_black,
            queue_state: raw.queue_state,
            termination: tag("Termination")
                .and_then(termination_label)
                .map(str::to_string),
            white_rating_diff: tag("WhiteRatingDiff").and_then(rating_diff),
            black_rating_diff: tag("BlackRatingDiff").and_then(rating_diff),
        }
    }
}

struct RawRow {
    id: i64,
    platform: String,
    url: String,
    white: String,
    black: String,
    white_elo: Option<i64>,
    black_elo: Option<i64>,
    result: String,
    time_control: Option<String>,
    time_class: Option<String>,
    player_colour: Option<String>,
    rated: bool,
    eco: Option<String>,
    opening: Option<String>,
    played_at: Option<i64>,
    imported_at: i64,
    pgn: String,
    account_username: Option<String>,
    accuracy_white: Option<f64>,
    accuracy_black: Option<f64>,
    queue_state: Option<String>,
}

impl GameFacts for CatalogRow {
    fn played_at(&self) -> Option<i64> {
        self.played_at
    }
    fn rated(&self) -> bool {
        self.rated
    }
    fn time_class(&self) -> Option<TimeClass> {
        self.time_class
    }
    fn colour(&self) -> Option<Color> {
        self.player_colour
    }
    fn result(&self) -> &str {
        &self.result
    }
    fn white_elo(&self) -> Option<i64> {
        self.white_elo
    }
    fn black_elo(&self) -> Option<i64> {
        self.black_elo
    }
    fn eco(&self) -> Option<&str> {
        self.eco.as_deref()
    }
    fn opening(&self) -> Option<&str> {
        (!self.opening.is_empty()).then_some(self.opening.as_str())
    }
}

impl Db {
    /// Every imported game in a profile, newest first.
    ///
    /// Local games have no URL and are not part of the catalog: it lists what
    /// came from a linked account.
    /// This read is loaded once per catalog visit on a worker and kept by the
    /// screen; it is not cached here, because a cache would hold a second full
    /// copy of a large library for the life of the connection.
    pub fn catalog_rows(&self, profile_id: i64) -> Result<Vec<CatalogRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT g.id, g.platform, COALESCE(g.url, ''), g.white, g.black,
                    g.white_elo, g.black_elo, COALESCE(g.result, ''),
                    g.time_control, g.time_class, g.player_colour, g.rated,
                    g.eco, g.opening, g.played_at, g.imported_at, g.pgn,
                    a.username,
                    (SELECT r.accuracy_white FROM reviews r
                      WHERE r.game_id = g.id AND r.accuracy_white IS NOT NULL
                      ORDER BY r.created_at DESC, r.id DESC LIMIT 1),
                    (SELECT r.accuracy_black FROM reviews r
                      WHERE r.game_id = g.id AND r.accuracy_white IS NOT NULL
                      ORDER BY r.created_at DESC, r.id DESC LIMIT 1),
                    (SELECT q.state FROM review_queue q
                      WHERE q.game_id = g.id AND q.profile_id = g.profile_id
                      ORDER BY q.id DESC LIMIT 1)
             FROM games g
             LEFT JOIN linked_accounts a ON a.id = g.account_id
             WHERE g.profile_id = ?1 AND g.url IS NOT NULL
             ORDER BY COALESCE(g.played_at, g.imported_at) DESC, g.id DESC",
        )?;
        let raw = stmt
            .query_map(params![profile_id], |r| {
                Ok(RawRow {
                    id: r.get(0)?,
                    platform: r.get(1)?,
                    url: r.get(2)?,
                    white: r.get(3)?,
                    black: r.get(4)?,
                    white_elo: r.get(5)?,
                    black_elo: r.get(6)?,
                    result: r.get(7)?,
                    time_control: r.get(8)?,
                    time_class: r.get(9)?,
                    player_colour: r.get(10)?,
                    rated: r.get::<_, i64>(11)? != 0,
                    eco: r.get(12)?,
                    opening: r.get(13)?,
                    played_at: r.get(14)?,
                    imported_at: r.get(15)?,
                    pgn: r.get(16)?,
                    account_username: r.get(17)?,
                    accuracy_white: r.get(18)?,
                    accuracy_black: r.get(19)?,
                    queue_state: r.get(20)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Ok(raw.into_iter().map(CatalogRow::from_parts).collect())
    }
}

/// Read the header tags of a PGN without replaying it.
///
/// The catalog needs `Termination`, `WhiteRatingDiff` and `ECOUrl` for every
/// row; a header-only pass is much cheaper than a full rules replay, which is
/// only done for the rows actually on screen.
pub fn pgn_tags(pgn: &str) -> Vec<(String, String)> {
    let mut tags = Vec::new();
    for line in pgn.lines() {
        let line = line.trim();
        if line.is_empty() {
            if tags.is_empty() {
                continue;
            }
            break;
        }
        if !line.starts_with('[') {
            break;
        }
        let Some(close) = line.rfind(']') else { break };
        let inner = &line[1..close];
        let Some(space) = inner.find(' ') else {
            continue;
        };
        let name = &inner[..space];
        let rest = inner[space + 1..].trim();
        let Some(rest) = rest.strip_prefix('"') else {
            continue;
        };
        let Some(value) = rest.strip_suffix('"') else {
            continue;
        };
        tags.push((
            name.to_string(),
            value.replace("\\\"", "\"").replace("\\\\", "\\"),
        ));
    }
    tags
}

pub fn tag_value<'a>(tags: &'a [(String, String)], name: &str) -> Option<&'a str> {
    tags.iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// Turn a platform termination string into the short label under a game row.
///
/// Returns `None` for Lichess's `Normal` (the tag says the game ended with a
/// board result without saying which; the final position answers that) and
/// for anything unrecognised, so the row does not guess.
pub fn termination_label(raw: &str) -> Option<&'static str> {
    let t = raw.trim().to_ascii_lowercase();
    if t.is_empty() || t == "normal" {
        return None;
    }
    if t.contains("insufficient") {
        return Some(if t.contains("time") {
            "Timeout vs insufficient"
        } else {
            "Insufficient material"
        });
    }
    if t.contains("abandoned") {
        return Some("Abandoned");
    }
    if t.contains("checkmate") {
        return Some("Checkmate");
    }
    if t.contains("resign") {
        return Some("Resignation");
    }
    if t.contains("stalemate") {
        return Some("Stalemate");
    }
    if t.contains("repetition") {
        return Some("Threefold repetition");
    }
    if t.contains("agreement") {
        return Some("Agreement");
    }
    if t.contains("time") {
        return Some("Timeout");
    }
    None
}

/// `WhiteRatingDiff` / `BlackRatingDiff` are signed integers in text (`+5`).
pub fn rating_diff(text: &str) -> Option<i32> {
    text.trim().parse::<i32>().ok()
}

/// A clock tag as `minutes+increment`, e.g. `600` to `10+0`, `300+3` to `5+3`.
/// Lichess correspondence controls are stored as `initial/seconds-per-move`.
pub fn time_control_label(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.contains('/') {
        return Some("Daily".into());
    }
    let (base, inc) = match raw.split_once('+') {
        Some((b, i)) => (b, i),
        None => (raw, "0"),
    };
    let base: f64 = base.parse().ok()?;
    let inc: i64 = inc.parse().ok()?;
    if base <= 0.0 {
        return None;
    }
    let minutes = base / 60.0;
    let mins = if (minutes - minutes.round()).abs() < 0.05 {
        format!("{}", minutes.round() as i64)
    } else {
        format!("{minutes:.1}")
    };
    Some(format!("{mins}+{inc}"))
}

/// Best guess at a time class from a control, used only when neither the
/// imported column nor the PGN tags say which class the game was.
pub fn estimate_time_class(raw: &str) -> Option<TimeClass> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.contains('/') {
        return Some(TimeClass::Correspondence);
    }
    let base: f64 = raw.split('+').next()?.parse().ok()?;
    if base <= 0.0 {
        return None;
    }
    Some(if base < 179.0 {
        TimeClass::Bullet
    } else if base < 599.0 {
        TimeClass::Blitz
    } else if base < 1799.0 {
        TimeClass::Rapid
    } else {
        TimeClass::Classical
    })
}

/// A readable opening name from Chess.com's `ECOUrl` tag, which is the only
/// place the opening is recorded in some archives:
/// `https://www.chess.com/openings/Sicilian-Defense-Open-Najdorf...` becomes
/// `Sicilian Defense Open Najdorf...`.
pub fn opening_from_eco_url(url: &str) -> Option<String> {
    let slug = url.rsplit('/').next()?.split(['?', '#']).next()?.trim();
    if slug.is_empty() {
        return None;
    }
    let name = slug.replace('-', " ");
    if name.trim().is_empty() {
        None
    } else {
        Some(name)
    }
}

/// The opening name a row shows: the stored column, the `Opening` tag, the
/// `ECOUrl` slug, then the bare ECO code. Never empty.
pub fn opening_name(opening: Option<&str>, tags: &[(String, String)], eco: Option<&str>) -> String {
    if let Some(o) = opening.map(str::trim).filter(|s| !s.is_empty()) {
        return o.to_string();
    }
    if let Some(o) = tag_value(tags, "Opening")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return o.to_string();
    }
    if let Some(name) = tag_value(tags, "ECOUrl").and_then(opening_from_eco_url) {
        return name;
    }
    match eco.map(str::trim).filter(|s| !s.is_empty()) {
        Some(code) => format!("ECO {code}"),
        None => "Unknown opening".into(),
    }
}

/// The final position of a stored PGN and how many plies were actually played.
#[derive(Clone)]
pub struct Replay {
    pub board: shakmaty::Board,
    pub plies: usize,
    pub checkmate: bool,
    pub stalemate: bool,
}

/// Replay a PGN to its final position. `None` when the game cannot be parsed.
pub fn replay_final(pgn: &str) -> Option<Replay> {
    use shakmaty::Position;
    let games = crate::chess_core::parse_pgn(pgn).ok()?;
    let first = games.first()?;
    // A document with no tags and no moves is not a game: the reader accepts
    // arbitrary text as an empty movetext, so refuse it rather than drawing a
    // start position as if it were the final one.
    if first.sans.is_empty() && first.tags.is_empty() {
        return None;
    }
    let (game, _skipped) = crate::chess_core::game_from_parsed(first).ok()?;
    let position = game.position();
    Some(Replay {
        board: game.board().clone(),
        plies: game.ply(),
        checkmate: position.is_checkmate(),
        stalemate: position.is_stalemate(),
    })
}

/// `61 moves` for 122 plies, `1 move` for a single ply.
pub fn move_count_label(plies: usize) -> String {
    let moves = plies.div_ceil(2);
    if moves == 1 {
        "1 move".into()
    } else {
        format!("{moves} moves")
    }
}

/// Top-of-screen tabs on the catalog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CatalogTab {
    #[default]
    All,
    Favourites,
    Bullet,
    Blitz,
    Rapid,
    Classical,
    Daily,
}

impl CatalogTab {
    pub const ALL: [CatalogTab; 7] = [
        CatalogTab::All,
        CatalogTab::Favourites,
        CatalogTab::Bullet,
        CatalogTab::Blitz,
        CatalogTab::Rapid,
        CatalogTab::Classical,
        CatalogTab::Daily,
    ];

    pub fn label_in(self, locale: crate::locale::Locale) -> &'static str {
        match self {
            CatalogTab::All => "All",
            CatalogTab::Favourites => locale.pick("Favourites", "Favorites"),
            CatalogTab::Bullet => "Bullet",
            CatalogTab::Blitz => "Blitz",
            CatalogTab::Rapid => "Rapid",
            CatalogTab::Classical => "Classical",
            CatalogTab::Daily => "Daily",
        }
    }

    pub fn time_class(self) -> Option<TimeClass> {
        match self {
            CatalogTab::Bullet => Some(TimeClass::Bullet),
            CatalogTab::Blitz => Some(TimeClass::Blitz),
            CatalogTab::Rapid => Some(TimeClass::Rapid),
            CatalogTab::Classical => Some(TimeClass::Classical),
            CatalogTab::Daily => Some(TimeClass::Correspondence),
            CatalogTab::All | CatalogTab::Favourites => None,
        }
    }
}

/// Date order of the catalog list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogSort {
    Newest,
    Oldest,
}

impl CatalogSort {
    pub const ALL: [CatalogSort; 2] = [CatalogSort::Newest, CatalogSort::Oldest];

    pub fn label(self) -> &'static str {
        match self {
            CatalogSort::Newest => "Date: Latest First",
            CatalogSort::Oldest => "Date: Oldest First",
        }
    }
}

/// Whether `row` passes the platform, tab and search filters (ignoring sort).
pub fn row_matches(
    row: &CatalogRow,
    tab: CatalogTab,
    platform: Option<Platform>,
    query_lower: &str,
    favourites: &std::collections::HashSet<i64>,
) -> bool {
    if let Some(platform) = platform
        && row.platform != platform
    {
        return false;
    }
    match tab {
        CatalogTab::All => {}
        CatalogTab::Favourites => {
            if !favourites.contains(&row.id) {
                return false;
            }
        }
        other => {
            if row.time_class != other.time_class() {
                return false;
            }
        }
    }
    if query_lower.is_empty() {
        return true;
    }
    let haystack = format!(
        "{} {} {} {} {}",
        row.white,
        row.black,
        row.opening,
        row.eco.as_deref().unwrap_or(""),
        row.account_username.as_deref().unwrap_or("")
    )
    .to_lowercase();
    haystack.contains(query_lower)
}

/// Which rows a tab, platform filter and search leave visible, in sort order.
///
/// `rows` may arrive in any order; the result is sorted by date explicitly so
/// switching to "Oldest First" and back is exact.
pub fn visible_indices(
    rows: &[CatalogRow],
    tab: CatalogTab,
    platform: Option<Platform>,
    sort: CatalogSort,
    search: &str,
    favourites: &std::collections::HashSet<i64>,
) -> Vec<usize> {
    let query = search.trim().to_lowercase();
    let mut indices: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row_matches(row, tab, platform, &query, favourites))
        .map(|(i, _)| i)
        .collect();

    let key = |row: &CatalogRow| (row.played_at.unwrap_or(row.imported_at), row.id);
    match sort {
        CatalogSort::Newest => indices.sort_by(|&a, &b| key(&rows[b]).cmp(&key(&rows[a]))),
        CatalogSort::Oldest => indices.sort_by(|&a, &b| key(&rows[a]).cmp(&key(&rows[b]))),
    }
    indices
}

/// Counts for every tab in [`CatalogTab::ALL`] order under the current
/// platform and search filters. One pass; independent of sort order.
pub fn filter_counts(
    rows: &[CatalogRow],
    platform: Option<Platform>,
    search: &str,
    favourites: &std::collections::HashSet<i64>,
) -> [usize; 7] {
    let query = search.trim().to_lowercase();
    let mut counts = [0usize; 7];
    for row in rows {
        for (i, tab) in CatalogTab::ALL.into_iter().enumerate() {
            if row_matches(row, tab, platform, &query, favourites) {
                counts[i] += 1;
            }
        }
    }
    counts
}

/// The profile setting that stores favourite catalog games as a JSON id list.
pub const FAVOURITES_KEY: &str = "catalog.favourites";

pub fn parse_favourites(text: Option<&str>) -> std::collections::HashSet<i64> {
    crate::ui_thread_guard!("favourites JSON parse");
    text.and_then(|t| serde_json::from_str::<Vec<i64>>(t).ok())
        .map(|ids| ids.into_iter().collect())
        .unwrap_or_default()
}

pub fn encode_favourites(set: &std::collections::HashSet<i64>) -> String {
    crate::ui_thread_guard!("favourites JSON encode");
    let mut ids: Vec<i64> = set.iter().copied().collect();
    ids.sort_unstable();
    serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::ImportedGame;
    use std::collections::HashSet;

    fn row(
        id: i64,
        platform: Platform,
        class: Option<TimeClass>,
        day: i64,
        opening: &str,
    ) -> CatalogRow {
        CatalogRow {
            id,
            platform,
            url: format!("https://example.test/{id}"),
            white: format!("White{id}"),
            black: format!("Black{id}"),
            white_elo: Some(1500),
            black_elo: Some(1500),
            result: "1-0".into(),
            time_control: Some("600".into()),
            time_class: class,
            player_colour: Some(Color::White),
            rated: true,
            eco: Some("B22".into()),
            opening: opening.into(),
            played_at: Some(day),
            imported_at: day,
            account_username: Some("me".into()),
            accuracy_white: None,
            accuracy_black: None,
            queue_state: None,
            termination: None,
            white_rating_diff: Some(5),
            black_rating_diff: Some(-5),
        }
    }

    #[test]
    fn termination_labels_cover_both_platforms() {
        assert_eq!(
            termination_label("Ibra won by resignation"),
            Some("Resignation")
        );
        assert_eq!(
            termination_label("White won by checkmate"),
            Some("Checkmate")
        );
        assert_eq!(termination_label("White won on time"), Some("Timeout"));
        assert_eq!(termination_label("Time forfeit"), Some("Timeout"));
        assert_eq!(
            termination_label("Game drawn by stalemate"),
            Some("Stalemate")
        );
        assert_eq!(
            termination_label("Game drawn by agreement"),
            Some("Agreement")
        );
        assert_eq!(
            termination_label("Game drawn by repetition"),
            Some("Threefold repetition")
        );
        assert_eq!(
            termination_label("Game drawn by insufficient material"),
            Some("Insufficient material")
        );
        assert_eq!(
            termination_label("Game drawn by timeout vs insufficient material"),
            Some("Timeout vs insufficient")
        );
        assert_eq!(
            termination_label("Alice won - game abandoned"),
            Some("Abandoned")
        );
        // "Normal" only says the game ended by a board result; the tag alone
        // cannot tell which one, so it is not guessed here.
        assert_eq!(termination_label("Normal"), None);
        assert_eq!(termination_label(""), None);
        assert_eq!(termination_label("Something else"), None);
    }

    #[test]
    fn opening_falls_back_from_column_to_tags_to_eco() {
        let tags =
            pgn_tags("[Opening \"Sicilian Defense: Alapin Variation\"]\n[ECO \"B22\"]\n\n1. e4 c5");
        assert_eq!(
            opening_name(Some("Stored Name"), &tags, Some("B22")),
            "Stored Name"
        );
        assert_eq!(
            opening_name(None, &tags, Some("B22")),
            "Sicilian Defense: Alapin Variation"
        );

        let eco_url = pgn_tags(
            "[ECOUrl \"https://www.chess.com/openings/Sicilian-Defense-Open-Najdorf-Variation-6.Bd3-e5\"]\n\n1. e4",
        );
        assert_eq!(
            opening_name(None, &eco_url, Some("B90")),
            "Sicilian Defense Open Najdorf Variation 6.Bd3 e5"
        );
        assert_eq!(opening_name(None, &[], Some("D00")), "ECO D00");
        assert_eq!(opening_name(None, &[], None), "Unknown opening");
    }

    #[test]
    fn rating_diffs_parse_signed_text() {
        assert_eq!(rating_diff("+5"), Some(5));
        assert_eq!(rating_diff("-6"), Some(-6));
        assert_eq!(rating_diff("0"), Some(0));
        assert_eq!(rating_diff("n/a"), None);
    }

    #[test]
    fn time_controls_render_as_minutes_plus_increment() {
        assert_eq!(time_control_label("600").as_deref(), Some("10+0"));
        assert_eq!(time_control_label("60").as_deref(), Some("1+0"));
        assert_eq!(time_control_label("180+2").as_deref(), Some("3+2"));
        assert_eq!(time_control_label("300+3").as_deref(), Some("5+3"));
        assert_eq!(time_control_label("1/259200").as_deref(), Some("Daily"));
        assert_eq!(time_control_label("bogus"), None);
        assert_eq!(time_control_label(""), None);
    }

    #[test]
    fn estimated_time_classes_follow_the_base_clock() {
        assert_eq!(estimate_time_class("60"), Some(TimeClass::Bullet));
        assert_eq!(estimate_time_class("180+2"), Some(TimeClass::Blitz));
        assert_eq!(estimate_time_class("600"), Some(TimeClass::Rapid));
        assert_eq!(estimate_time_class("1800"), Some(TimeClass::Classical));
        assert_eq!(
            estimate_time_class("1/259200"),
            Some(TimeClass::Correspondence)
        );
        assert_eq!(estimate_time_class(""), None);
    }

    #[test]
    fn move_count_rounds_up_pairs_of_plies() {
        assert_eq!(move_count_label(0), "0 moves");
        assert_eq!(move_count_label(1), "1 move");
        assert_eq!(move_count_label(2), "1 move");
        assert_eq!(move_count_label(122), "61 moves");
    }

    #[test]
    fn pgn_tags_read_header_only_and_handle_quotes() {
        let tags = pgn_tags(
            "[Event \"rated blitz game\"]\n[White \"O'Brien, Pat\"]\n[Termination \"Normal\"]\n\n1. e4 c5",
        );
        assert_eq!(tag_value(&tags, "Event"), Some("rated blitz game"));
        assert_eq!(tag_value(&tags, "White"), Some("O'Brien, Pat"));
        assert_eq!(tag_value(&tags, "Termination"), Some("Normal"));
        assert_eq!(tag_value(&tags, "Missing"), None);
    }

    #[test]
    fn replay_reaches_the_final_position_and_counts_plies() {
        let pgn = "[Result \"1-0\"]\n\n1. e4 e5 2. Bc4 Nc6 3. Qh5 Nf6 4. Qxf7# 1-0";
        let replay = replay_final(pgn).expect("replay");
        assert_eq!(replay.plies, 7);
        assert!(replay.checkmate);
        assert!(!replay.stalemate);
        // Scholar's mate: the white queen has landed on f7.
        assert_eq!(
            crate::chess_core::piece_at(&replay.board, shakmaty::Square::F7),
            Some((Color::White, shakmaty::Role::Queen))
        );
        assert!(replay_final("not a pgn at all").is_none());
    }

    #[test]
    fn favourites_round_trip_as_json() {
        let set: HashSet<i64> = [3, 1, 7].into_iter().collect();
        let encoded = encode_favourites(&set);
        assert_eq!(encoded, "[1,3,7]");
        assert_eq!(parse_favourites(Some(&encoded)), set);
        assert!(parse_favourites(Some("nonsense")).is_empty());
        assert!(parse_favourites(None).is_empty());
    }

    #[test]
    fn tabs_filters_and_search_narrow_the_list_in_date_order() {
        let rows = vec![
            row(
                1,
                Platform::ChessCom,
                Some(TimeClass::Blitz),
                100,
                "Sicilian Defense",
            ),
            row(
                2,
                Platform::Lichess,
                Some(TimeClass::Rapid),
                200,
                "Caro-Kann Defense",
            ),
            row(
                3,
                Platform::ChessCom,
                Some(TimeClass::Rapid),
                300,
                "Italian Game",
            ),
        ];
        let favourites: HashSet<i64> = [2].into_iter().collect();

        let all_newest = visible_indices(
            &rows,
            CatalogTab::All,
            None,
            CatalogSort::Newest,
            "",
            &favourites,
        );
        assert_eq!(all_newest, vec![2, 1, 0]);
        let all_oldest = visible_indices(
            &rows,
            CatalogTab::All,
            None,
            CatalogSort::Oldest,
            "",
            &favourites,
        );
        assert_eq!(all_oldest, vec![0, 1, 2]);

        let rapid = visible_indices(
            &rows,
            CatalogTab::Rapid,
            None,
            CatalogSort::Newest,
            "",
            &favourites,
        );
        assert_eq!(rapid, vec![2, 1]);
        let fav = visible_indices(
            &rows,
            CatalogTab::Favourites,
            None,
            CatalogSort::Newest,
            "",
            &favourites,
        );
        assert_eq!(fav, vec![1]);
        let lichess = visible_indices(
            &rows,
            CatalogTab::All,
            Some(Platform::Lichess),
            CatalogSort::Newest,
            "",
            &favourites,
        );
        assert_eq!(lichess, vec![1]);
        let search = visible_indices(
            &rows,
            CatalogTab::All,
            None,
            CatalogSort::Newest,
            "caro",
            &favourites,
        );
        assert_eq!(search, vec![1]);
        let by_player = visible_indices(
            &rows,
            CatalogTab::All,
            None,
            CatalogSort::Newest,
            "WHITE3",
            &favourites,
        );
        assert_eq!(by_player, vec![2]);
        let none = visible_indices(
            &rows,
            CatalogTab::Blitz,
            Some(Platform::Lichess),
            CatalogSort::Newest,
            "",
            &favourites,
        );
        assert!(none.is_empty());

        // Tab counts come from one pass and must agree with each tab's list.
        for (platform, search) in [
            (None, ""),
            (Some(Platform::Lichess), ""),
            (None, "caro"),
            (None, "WHITE3"),
        ] {
            let counts = filter_counts(&rows, platform, search, &favourites);
            for (i, tab) in CatalogTab::ALL.into_iter().enumerate() {
                let expected = visible_indices(
                    &rows,
                    tab,
                    platform,
                    CatalogSort::Newest,
                    search,
                    &favourites,
                );
                assert_eq!(counts[i], expected.len(), "count mismatch for {:?}", tab);
            }
        }
    }

    fn db_with_profile() -> (Db, i64) {
        let db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("Player", "pawn").unwrap();
        (db, profile)
    }

    fn platform_game(url: &str, white_diff: &str, black_diff: &str) -> ImportedGame {
        ImportedGame {
            external_id: url.rsplit('/').next().unwrap_or("x").to_string(),
            url: url.to_string(),
            white: "Me".into(),
            black: "Them".into(),
            white_elo: Some(1520),
            black_elo: Some(1490),
            result: "1-0".into(),
            time_control: Some("600".into()),
            time_class: Some(TimeClass::Rapid),
            rated: true,
            eco: Some("B22".into()),
            opening: None,
            played_at: Some(1_700_000_000),
            variant: None,
            pgn: format!(
                "[Event \"Live Chess\"]\n[White \"Me\"]\n[Black \"Them\"]\n[Result \"1-0\"]\n[TimeControl \"600\"]\n[ECO \"B22\"]\n[ECOUrl \"https://www.chess.com/openings/Sicilian-Defense-Alapin-Variation\"]\n[Termination \"Me won by resignation\"]\n[WhiteRatingDiff \"{white_diff}\"]\n[BlackRatingDiff \"{black_diff}\"]\n\n1. e4 c5 2. c3 1-0"
            ),
            player: Some(Color::White),
        }
    }

    #[test]
    fn catalog_reads_imported_games_with_account_review_and_queue_state() {
        use super::super::library::InsertOutcome;
        let (db, profile) = db_with_profile();
        let account = db.link_account(profile, Platform::ChessCom, "Me").unwrap();
        let game = platform_game("https://www.chess.com/game/live/1", "+7", "-7");
        let id = match db
            .insert_imported_game(profile, account, Platform::ChessCom, &game)
            .unwrap()
        {
            InsertOutcome::Added(id) => id,
            other => panic!("unexpected insert outcome: {other:?}"),
        };
        // A local game (no URL) never appears in the catalog.
        db.conn()
            .execute(
                "INSERT INTO games (profile_id, platform, white, black, result, pgn, imported_at)
                 VALUES (?1, 'local', 'Me', 'Stockfish', '1-0', '1. e4 e5 1-0', 1)",
                params![profile],
            )
            .unwrap();

        let rows = db.catalog_rows(profile).unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.id, id);
        assert_eq!(row.platform, Platform::ChessCom);
        assert_eq!(row.account_username.as_deref(), Some("Me"));
        assert_eq!(row.opening, "Sicilian Defense Alapin Variation");
        assert_eq!(row.termination.as_deref(), Some("Resignation"));
        assert_eq!(row.white_rating_diff, Some(7));
        assert_eq!(row.black_rating_diff, Some(-7));
        assert_eq!(row.clock_label(), "10+0 · Rapid");
        assert_eq!(row.player_result(), PlayerResult::Win);
        assert!(row.accuracy_white.is_none());

        // A completed review shows its accuracy; the queue state shows too.
        db.conn()
            .execute(
                "INSERT INTO reviews (game_id, engine_name, engine_version, settings_hash,
                                      accuracy_white, accuracy_black, depth, created_at)
                 VALUES (?1, 'Stockfish', '19', 'h', 88.5, 74.0, 12, 1)",
                params![id],
            )
            .unwrap();
        db.enqueue_games(profile, &[id]).unwrap();
        let row = &db.catalog_rows(profile).unwrap()[0];
        assert_eq!(row.accuracy_white, Some(88.5));
        assert_eq!(row.accuracy_black, Some(74.0));
        assert_eq!(row.player_accuracy(), Some(88.5));
        assert_eq!(row.queue_state.as_deref(), Some("pending"));
    }

    #[test]
    fn catalog_is_isolated_per_profile() {
        let db = Db::open_in_memory().unwrap();
        let one = db.create_profile("One", "").unwrap();
        let two = db.create_profile("Two", "").unwrap();
        let account = db.link_account(one, Platform::Lichess, "Me").unwrap();
        let game = platform_game("https://lichess.org/abcd1234", "+3", "-3");
        db.insert_imported_game(one, account, Platform::Lichess, &game)
            .unwrap();
        assert_eq!(db.catalog_rows(one).unwrap().len(), 1);
        assert!(db.catalog_rows(two).unwrap().is_empty());
    }
}
