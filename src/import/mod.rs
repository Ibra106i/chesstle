//! Importing games from Chess.com and Lichess.
//!
//! Everything here is written so the same code runs three ways: inside the
//! app's worker thread against the real network, in tests against a canned
//! transport, and — because the importers stream — over an account far larger
//! than memory should be asked to hold.
//!
//! Two rules shape the module:
//!
//! * A game is identified by its platform URL. Storing it twice is not a UI
//!   mistake to be hidden later; it is a duplicate row, so the database refuses
//!   one and the importer reports it as skipped.
//! * Nothing platform-generated is treated as an evaluation. Imported PGNs are
//!   text; every number the app shows about a move comes from the local
//!   Stockfish review in Step 6.

pub mod chesscom;
pub mod http;
pub mod json;
pub mod lichess;
pub mod sync;
pub mod worker;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use shakmaty::Color;

pub use http::Transport;

/// Which platform a game or a linked account belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Platform {
    ChessCom,
    Lichess,
}

impl Platform {
    pub const ALL: [Platform; 2] = [Platform::ChessCom, Platform::Lichess];

    /// The value stored in the database.
    pub fn key(self) -> &'static str {
        match self {
            Platform::ChessCom => "chesscom",
            Platform::Lichess => "lichess",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Platform::ChessCom => "Chess.com",
            Platform::Lichess => "Lichess",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "chesscom" => Some(Platform::ChessCom),
            "lichess" => Some(Platform::Lichess),
            _ => None,
        }
    }

    /// Characters a username may contain on this platform. The two sites differ
    /// slightly, so the check is per platform rather than shared.
    pub fn username_rules(self) -> (usize, usize) {
        match self {
            // Chess.com usernames are 3–25 characters.
            Platform::ChessCom => (3, 25),
            // Lichess allows 2–30.
            Platform::Lichess => (2, 30),
        }
    }
}

/// Check and normalise a username before it becomes a request URL.
///
/// Returns the trimmed name on success. Rejecting here means a typo never turns
/// into a surprising API call, and a name can never inject path segments.
pub fn validate_username(platform: Platform, name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Enter a username.".into());
    }
    let (min, max) = platform.username_rules();
    let chars = trimmed.chars().count();
    if chars < min || chars > max {
        return Err(format!(
            "{} usernames are {min}–{max} characters long.",
            platform.label()
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err("Usernames use letters, digits, `_` and `-` only.".into());
    }
    Ok(trimmed.to_string())
}

/// The broad time controls both platforms report, for filtering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeClass {
    Bullet,
    Blitz,
    Rapid,
    Classical,
    Correspondence,
}

impl TimeClass {
    pub const ALL: [TimeClass; 5] = [
        TimeClass::Bullet,
        TimeClass::Blitz,
        TimeClass::Rapid,
        TimeClass::Classical,
        TimeClass::Correspondence,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TimeClass::Bullet => "Bullet",
            TimeClass::Blitz => "Blitz",
            TimeClass::Rapid => "Rapid",
            TimeClass::Classical => "Classical",
            TimeClass::Correspondence => "Daily",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            TimeClass::Bullet => "bullet",
            TimeClass::Blitz => "blitz",
            TimeClass::Rapid => "rapid",
            TimeClass::Classical => "classical",
            TimeClass::Correspondence => "correspondence",
        }
    }

    /// Chess.com's `time_class` and Lichess's `speed` both land here.
    pub fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "bullet" | "ultrabullet" => Some(TimeClass::Bullet),
            "blitz" => Some(TimeClass::Blitz),
            "rapid" => Some(TimeClass::Rapid),
            "classical" => Some(TimeClass::Classical),
            "daily" | "correspondence" => Some(TimeClass::Correspondence),
            _ => None,
        }
    }
}

/// One game as a platform describes it, before it reaches the database.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportedGame {
    /// The platform's own id, kept for tracing a row back to its source.
    pub external_id: String,
    /// The canonical URL. This is the identity the database deduplicates on.
    pub url: String,
    pub white: String,
    pub black: String,
    pub white_elo: Option<i64>,
    pub black_elo: Option<i64>,
    /// `1-0`, `0-1`, `1/2-1/2` or `*`.
    pub result: String,
    pub time_control: Option<String>,
    pub eco: Option<String>,
    pub opening: Option<String>,
    /// Unix seconds; `None` when the platform did not say.
    pub played_at: Option<i64>,
    pub rated: bool,
    pub time_class: Option<TimeClass>,
    /// The variant name when it is not standard chess.
    pub variant: Option<String>,
    pub pgn: String,
    /// Which side the linked account played, when the platform said.
    pub player: Option<Color>,
}

impl ImportedGame {
    /// Whether this is a standard-chess game that can be reviewed. Variants are
    /// kept out of the review queue: the local rules engine cannot grade them.
    pub fn is_standard(&self) -> bool {
        self.variant.is_none()
    }
}

/// The facts a filter or a queue decision needs, implemented by both a game
/// just parsed from a platform and a row read back from storage.
///
/// One trait means one filter implementation: the same code decides which games
/// an import stores and which games a review queue is built from.
pub trait GameFacts {
    fn played_at(&self) -> Option<i64>;
    fn rated(&self) -> bool;
    fn time_class(&self) -> Option<TimeClass>;
    /// Which side the profile's account played.
    fn colour(&self) -> Option<Color>;
    /// The board result: `1-0`, `0-1`, `1/2-1/2` or `*`.
    fn result(&self) -> &str;
    fn white_elo(&self) -> Option<i64>;
    fn black_elo(&self) -> Option<i64>;
    fn eco(&self) -> Option<&str>;
    fn opening(&self) -> Option<&str>;

    /// The account's own rating.
    fn player_elo(&self) -> Option<i64> {
        match self.colour() {
            Some(Color::White) => self.white_elo(),
            Some(Color::Black) => self.black_elo(),
            None => None,
        }
    }

    /// The opponent's rating.
    fn opponent_elo(&self) -> Option<i64> {
        match self.colour() {
            Some(Color::White) => self.black_elo(),
            Some(Color::Black) => self.white_elo(),
            None => None,
        }
    }

    /// The result from the linked account's point of view.
    fn player_result(&self) -> PlayerResult {
        let Some(colour) = self.colour() else {
            return PlayerResult::Unknown;
        };
        match self.result() {
            "1-0" if colour == Color::White => PlayerResult::Win,
            "0-1" if colour == Color::Black => PlayerResult::Win,
            "1/2-1/2" => PlayerResult::Draw,
            "1-0" | "0-1" => PlayerResult::Loss,
            _ => PlayerResult::Unknown,
        }
    }
}

impl GameFacts for ImportedGame {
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
        self.player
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
        self.opening.as_deref()
    }
}

/// How one game went for the linked account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerResult {
    Win,
    Draw,
    Loss,
    Unknown,
}

impl PlayerResult {
    pub fn label(self) -> &'static str {
        match self {
            PlayerResult::Win => "Win",
            PlayerResult::Draw => "Draw",
            PlayerResult::Loss => "Loss",
            PlayerResult::Unknown => "—",
        }
    }
}

/// What to import, and what to leave out.
///
/// The same filters decide which games an import stores and which games the
/// review queue is built from, so a player who only wants to study their rapid
/// games does not have to say it twice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportFilters {
    /// Unix seconds, inclusive.
    pub since: Option<i64>,
    pub until: Option<i64>,
    pub max_games: Option<u32>,
    pub rated_only: bool,
    /// A single time control class, when the player narrowed to one.
    pub time_class: Option<TimeClass>,
    pub colour: Option<Color>,
    pub result: Option<PlayerResult>,
    pub min_opponent_elo: Option<i64>,
    pub max_opponent_elo: Option<i64>,
    /// Matched against the ECO code or the opening name, case-insensitively.
    pub opening: Option<String>,
}

impl ImportFilters {
    /// Whether one game passes every filter that is set.
    pub fn matches(&self, game: &impl GameFacts) -> bool {
        if let Some(since) = self.since {
            if game.played_at().is_some_and(|at| at < since) {
                return false;
            }
        }
        if let Some(until) = self.until {
            if game.played_at().is_some_and(|at| at > until) {
                return false;
            }
        }
        if self.rated_only && !game.rated() {
            return false;
        }
        if let Some(class) = self.time_class {
            if game.time_class() != Some(class) {
                return false;
            }
        }
        if let Some(colour) = self.colour {
            if game.colour() != Some(colour) {
                return false;
            }
        }
        if let Some(result) = self.result {
            if game.player_result() != result {
                return false;
            }
        }
        if let Some(min) = self.min_opponent_elo {
            if game.opponent_elo().is_some_and(|elo| elo < min) {
                return false;
            }
        }
        if let Some(max) = self.max_opponent_elo {
            if game.opponent_elo().is_some_and(|elo| elo > max) {
                return false;
            }
        }
        if let Some(needle) = &self.opening {
            let needle = needle.trim().to_ascii_lowercase();
            if !needle.is_empty() {
                let haystack = format!(
                    "{} {}",
                    game.eco().unwrap_or_default(),
                    game.opening().unwrap_or_default()
                )
                .to_ascii_lowercase();
                if !haystack.contains(&needle) {
                    return false;
                }
            }
        }
        true
    }

    /// How many filters are set, for the UI's summary line.
    pub fn active_count(&self) -> usize {
        [
            self.since.is_some(),
            self.until.is_some(),
            self.max_games.is_some(),
            self.rated_only,
            self.time_class.is_some(),
            self.colour.is_some(),
            self.result.is_some(),
            self.min_opponent_elo.is_some() || self.max_opponent_elo.is_some(),
            self.opening.as_deref().is_some_and(|s| !s.trim().is_empty()),
        ]
        .iter()
        .filter(|set| **set)
        .count()
    }

    /// The stored form, so a profile's filters survive a restart.
    pub fn to_json(&self) -> String {
        crate::ui_thread_guard!("filters JSON encode");
        let colour = match self.colour {
            Some(Color::White) => "white",
            Some(Color::Black) => "black",
            None => "",
        };
        let result = match self.result {
            Some(PlayerResult::Win) => "win",
            Some(PlayerResult::Draw) => "draw",
            Some(PlayerResult::Loss) => "loss",
            Some(PlayerResult::Unknown) | None => "",
        };
        serde_json::json!({
            "since": self.since,
            "until": self.until,
            "max_games": self.max_games,
            "rated_only": self.rated_only,
            "time_class": self.time_class.map(TimeClass::key),
            "colour": colour,
            "result": result,
            "min_opponent_elo": self.min_opponent_elo,
            "max_opponent_elo": self.max_opponent_elo,
            "opening": self.opening.clone().unwrap_or_default(),
        })
        .to_string()
    }

    /// Read a stored set, falling back to "no filters" for anything unreadable.
    pub fn from_json(text: &str) -> Self {
        crate::ui_thread_guard!("filters JSON parse");
        let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
            return Self::default();
        };
        let int = |key: &str| value.get(key).and_then(serde_json::Value::as_i64);
        let text_of = |key: &str| {
            value
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
                .filter(|s| !s.is_empty())
        };
        Self {
            since: int("since"),
            until: int("until"),
            max_games: int("max_games").map(|n| n.clamp(1, 100_000) as u32),
            rated_only: value
                .get("rated_only")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            time_class: text_of("time_class").as_deref().and_then(TimeClass::parse),
            colour: text_of("colour").as_deref().and_then(|c| match c {
                "white" => Some(Color::White),
                "black" => Some(Color::Black),
                _ => None,
            }),
            result: text_of("result").as_deref().and_then(|r| match r {
                "win" => Some(PlayerResult::Win),
                "draw" => Some(PlayerResult::Draw),
                "loss" => Some(PlayerResult::Loss),
                _ => None,
            }),
            min_opponent_elo: int("min_opponent_elo"),
            max_opponent_elo: int("max_opponent_elo"),
            opening: text_of("opening"),
        }
    }
}

/// Why an import stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportError {
    /// The platform says there is no such player.
    NotFound(String),
    /// The platform asked us to slow down and we ran out of patience.
    RateLimited,
    /// The request never reached the platform, or the reply was cut short.
    Network(String),
    /// The platform replied with something that is not the shape we expect.
    Parse(String),
    /// The player stopped it.
    Cancelled,
    /// A token was rejected.
    Unauthorized,
    /// The local database refused a write.
    Storage(String),
}

impl ImportError {
    pub fn message(&self) -> String {
        match self {
            ImportError::NotFound(name) => format!("No player called {name} on that platform."),
            ImportError::RateLimited => {
                "The platform is rate-limiting requests. Try again in a minute.".into()
            }
            ImportError::Network(e) => format!("Network error: {e}"),
            ImportError::Parse(e) => format!("Unexpected data from the platform: {e}"),
            ImportError::Cancelled => "Import cancelled.".into(),
            ImportError::Unauthorized => {
                "The platform rejected the API token. Check it in Settings.".into()
            }
            ImportError::Storage(e) => format!("Could not save the imported games: {e}"),
        }
    }

    /// Whether retrying the same request later could succeed.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            ImportError::Network(_) | ImportError::RateLimited
        )
    }
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

/// A cancellation flag shared with the worker thread.
///
/// Sleeping through a backoff in one long `thread::sleep` would make the
/// Cancel button feel broken, so waits are taken in short slices.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// Sleep, returning `false` if cancellation interrupted the wait.
    pub fn sleep(&self, total: Duration) -> bool {
        let deadline = Instant::now() + total;
        loop {
            if self.is_cancelled() {
                return false;
            }
            let now = Instant::now();
            if now >= deadline {
                return true;
            }
            let slice = (deadline - now).min(Duration::from_millis(100));
            std::thread::sleep(slice);
        }
    }
}

/// One move's worth of progress from a running sync.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncProgress {
    pub account_id: i64,
    /// Games looked at so far, including ones filtered out.
    pub seen: u32,
    pub added: u32,
    pub skipped: u32,
    /// What the importer is doing now, e.g. "2024/03".
    pub stage: String,
}

/// What one sync of one account produced.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncOutcome {
    pub seen: u32,
    pub added: u32,
    /// Already stored, matched by URL.
    pub duplicates: u32,
    /// Read but excluded by the filters, or an unplayable variant.
    pub filtered: u32,
    /// Games the platform described badly enough to skip.
    pub malformed: u32,
    /// Rating history rows recorded during this run.
    pub ratings: u32,
    /// Something worth telling the player that did not stop the import, such as
    /// a ratings request that failed after the games were already stored.
    pub warning: Option<String>,
}

impl SyncOutcome {
    pub fn summary(&self) -> String {
        format!(
            "{} new · {} already stored · {} filtered",
            self.added, self.duplicates, self.filtered
        )
    }
}

/// Read a PGN header without parsing the moves.
pub fn pgn_tag(pgn: &str, name: &str) -> Option<String> {
    let prefix = format!("[{name} \"");
    for line in pgn.lines() {
        if let Some(rest) = line.trim().strip_prefix(&prefix) {
            if let Some(value) = rest.strip_suffix("\"]") {
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

/// The result token a PGN's own headers declare, if any.
pub fn pgn_result(pgn: &str) -> Option<String> {
    pgn_tag(pgn, "Result")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(player: Color, result: &str) -> ImportedGame {
        ImportedGame {
            external_id: "1".into(),
            url: "https://example/game/1".into(),
            white: "Me".into(),
            black: "Them".into(),
            white_elo: Some(1500),
            black_elo: Some(1700),
            result: result.into(),
            time_control: Some("600".into()),
            eco: Some("B10".into()),
            opening: Some("Caro-Kann Defence".into()),
            played_at: Some(1_700_000_000),
            rated: true,
            time_class: Some(TimeClass::Rapid),
            variant: None,
            pgn: String::new(),
            player: Some(player),
        }
    }

    #[test]
    fn usernames_are_checked_per_platform() {
        assert_eq!(
            validate_username(Platform::Lichess, "  DrNykterstein "),
            Ok("DrNykterstein".into())
        );
        // Too short for Chess.com, which requires three characters.
        assert!(validate_username(Platform::ChessCom, "ab").is_err());
        assert!(validate_username(Platform::Lichess, "ab").is_ok());
        // Path separators and dots are never allowed.
        assert!(validate_username(Platform::Lichess, "a/b").is_err());
        assert!(validate_username(Platform::Lichess, "a.b").is_err());
        assert!(validate_username(Platform::ChessCom, "").is_err());
    }

    #[test]
    fn results_are_read_from_the_linked_accounts_side() {
        let mut g = game(Color::White, "1-0");
        assert_eq!(g.player_result(), PlayerResult::Win);
        g.result = "0-1".into();
        assert_eq!(g.player_result(), PlayerResult::Loss);
        g.result = "1/2-1/2".into();
        assert_eq!(g.player_result(), PlayerResult::Draw);

        // The same score reads the other way round for the black account.
        let mut g = game(Color::Black, "1-0");
        assert_eq!(g.player_result(), PlayerResult::Loss);
        g.result = "0-1".into();
        assert_eq!(g.player_result(), PlayerResult::Win);
    }

    #[test]
    fn ratings_are_read_from_the_right_side() {
        let white = game(Color::White, "1-0");
        assert_eq!(white.player_elo(), Some(1500));
        assert_eq!(white.opponent_elo(), Some(1700));
        let black = game(Color::Black, "1-0");
        assert_eq!(black.player_elo(), Some(1700));
        assert_eq!(black.opponent_elo(), Some(1500));
    }

    #[test]
    fn a_filter_only_rejects_what_it_is_set_for() {
        let g = game(Color::White, "1-0");
        let empty = ImportFilters::default();
        assert!(empty.matches(&g), "no filters means everything passes");
        assert_eq!(empty.active_count(), 0);

        let mut f = ImportFilters {
            rated_only: true,
            time_class: Some(TimeClass::Rapid),
            colour: Some(Color::White),
            result: Some(PlayerResult::Win),
            min_opponent_elo: Some(1600),
            max_opponent_elo: Some(1800),
            opening: Some("caro".into()),
            ..Default::default()
        };
        assert!(f.matches(&g));
        assert_eq!(f.active_count(), 6);

        // Each filter, alone, can reject.
        let mut miss = g.clone();
        miss.rated = false;
        assert!(!f.matches(&miss));
        let mut miss = g.clone();
        miss.time_class = Some(TimeClass::Blitz);
        assert!(!f.matches(&miss));
        let mut miss = g.clone();
        miss.player = Some(Color::Black);
        assert!(!f.matches(&miss));
        let mut miss = g.clone();
        miss.result = "0-1".into();
        assert!(!f.matches(&miss));
        let mut miss = g.clone();
        miss.black_elo = Some(2000);
        assert!(!f.matches(&miss));
        let mut miss = g.clone();
        miss.opening = Some("Sicilian Defence".into());
        miss.eco = Some("B20".into());
        assert!(!f.matches(&miss));

        // A date range compares against the game's own timestamp.
        f = ImportFilters {
            since: Some(1_700_000_001),
            ..Default::default()
        };
        assert!(!f.matches(&g));
        f = ImportFilters {
            until: Some(1_699_999_999),
            ..Default::default()
        };
        assert!(!f.matches(&g));
    }

    #[test]
    fn stored_filters_come_back_unchanged() {
        let f = ImportFilters {
            since: Some(100),
            until: Some(200),
            max_games: Some(50),
            rated_only: true,
            time_class: Some(TimeClass::Blitz),
            colour: Some(Color::Black),
            result: Some(PlayerResult::Draw),
            min_opponent_elo: Some(1200),
            max_opponent_elo: Some(1900),
            opening: Some("B10".into()),
        };
        assert_eq!(ImportFilters::from_json(&f.to_json()), f);
        // Garbage falls back to the default rather than failing a load.
        assert_eq!(ImportFilters::from_json("{"), ImportFilters::default());
    }

    #[test]
    fn a_backoff_wait_can_be_cut_short() {
        let cancel = Cancel::new();
        let started = Instant::now();
        assert!(cancel.sleep(Duration::from_millis(150)));
        assert!(started.elapsed() >= Duration::from_millis(140));

        let cancel = Cancel::new();
        cancel.cancel();
        let started = Instant::now();
        assert!(!cancel.sleep(Duration::from_secs(5)));
        assert!(started.elapsed() < Duration::from_millis(400));
    }

    #[test]
    fn pgn_headers_can_be_read_without_parsing_moves() {
        let pgn = "[Event \"Rated Rapid game\"]\n[ECO \"B10\"]\n[Opening \"Caro-Kann Defence\"]\n[Result \"1-0\"]\n\n1. e4 c6 1-0";
        assert_eq!(pgn_tag(pgn, "ECO").as_deref(), Some("B10"));
        assert_eq!(
            pgn_tag(pgn, "Opening").as_deref(),
            Some("Caro-Kann Defence")
        );
        assert_eq!(pgn_result(pgn).as_deref(), Some("1-0"));
        assert_eq!(pgn_tag(pgn, "White"), None);
    }

    #[test]
    fn time_classes_cover_both_platforms_vocabularies() {
        assert_eq!(TimeClass::parse("ultraBullet"), Some(TimeClass::Bullet));
        assert_eq!(TimeClass::parse("daily"), Some(TimeClass::Correspondence));
        assert_eq!(TimeClass::parse("correspondence"), Some(TimeClass::Correspondence));
        assert_eq!(TimeClass::parse("rapid"), Some(TimeClass::Rapid));
        assert_eq!(TimeClass::parse("banana"), None);
    }
}
