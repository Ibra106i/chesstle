//! Read-only player analytics for the Insights screen (Step 8, F28 to F31).
//!
//! Everything here is derived from persisted rows: stored games, the latest
//! completed review and its move rows, the linked account rating history, and
//! a replay of each stored PGN for the opening, middlegame and endgame split.
//! No figure is estimated or synthesised. When a source is missing the matching
//! list stays empty and the snapshot records which data was absent so the
//! interface can explain what is needed.
//!
//! The database is read once per visit through [`Db::load_analytics`] on a
//! worker thread. Filtering by platform and date range is then a pure function
//! over the loaded rows, so the screen can switch filters without touching the
//! database again.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::Result;
use rusqlite::params;
use shakmaty::Color;

use super::{Db, StoredReviewMove};
use crate::chess_core::Game;
use crate::import::{PlayerResult, TimeClass};
use crate::learn::options;
use crate::review::Classification;
use crate::review::commentary::Theme;

/// Maximum number of mistakes handed to the future puzzle session (F54).
pub const MISTAKE_PRACTICE_LIMIT: usize = 30;

/// A move counts as an evaluation fall, when its row has no classification,
/// once its stored expected-score loss reaches this value.
pub const EVALUATION_FALL_WIN_LOSS: f64 = 0.05;

/// Minimum number of opening plies used when the game never follows a shipped
/// opening line.
const MIN_OPENING_PLIES: usize = 8;

/// Tactical themes the weakness report groups separately from positional ones.
pub const TACTICAL_THEMES: [Theme; 9] = [
    Theme::HangingPiece,
    Theme::Fork,
    Theme::Pin,
    Theme::Skewer,
    Theme::DiscoveredAttack,
    Theme::BackRank,
    Theme::MateThreat,
    Theme::MissedMate,
    Theme::TrappedPiece,
];

/// Recurring positional themes shown as their own weakness group.
pub const POSITIONAL_THEMES: [Theme; 7] = [
    Theme::WeakKing,
    Theme::DoubledPawns,
    Theme::IsolatedPawn,
    Theme::PassedPawn,
    Theme::BadBishop,
    Theme::OpenFile,
    Theme::DevelopmentLead,
];

/// Which records a game came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GameSource {
    ChessCom,
    Lichess,
    InApp,
}

impl GameSource {
    pub fn parse(raw: &str) -> Self {
        match raw.to_ascii_lowercase().as_str() {
            "chesscom" => GameSource::ChessCom,
            "lichess" => GameSource::Lichess,
            _ => GameSource::InApp,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            GameSource::ChessCom => "chesscom",
            GameSource::Lichess => "lichess",
            GameSource::InApp => "local",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GameSource::ChessCom => "Chess.com",
            GameSource::Lichess => "Lichess",
            GameSource::InApp => "In-app",
        }
    }
}

fn source_rank(source: GameSource) -> u8 {
    match source {
        GameSource::ChessCom => 0,
        GameSource::Lichess => 1,
        GameSource::InApp => 2,
    }
}

/// The platform toggle on the Insights screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlatformFilter {
    #[default]
    Combined,
    ChessCom,
    Lichess,
    InApp,
}

impl PlatformFilter {
    pub const ALL: [PlatformFilter; 4] = [
        PlatformFilter::Combined,
        PlatformFilter::ChessCom,
        PlatformFilter::Lichess,
        PlatformFilter::InApp,
    ];

    #[allow(dead_code)] // stable key for saved filters; exercise by unit tests now.
    pub fn key(self) -> &'static str {
        match self {
            PlatformFilter::Combined => "combined",
            PlatformFilter::ChessCom => "chesscom",
            PlatformFilter::Lichess => "lichess",
            PlatformFilter::InApp => "local",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PlatformFilter::Combined => "Combined",
            PlatformFilter::ChessCom => "Chess.com",
            PlatformFilter::Lichess => "Lichess",
            PlatformFilter::InApp => "In-app",
        }
    }

    #[allow(dead_code)] // paired with key() for saved filters; unit tests exercise it.
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == key)
    }

    pub fn matches(self, source: GameSource) -> bool {
        match self {
            PlatformFilter::Combined => true,
            PlatformFilter::ChessCom => source == GameSource::ChessCom,
            PlatformFilter::Lichess => source == GameSource::Lichess,
            PlatformFilter::InApp => source == GameSource::InApp,
        }
    }
}

/// An inclusive Unix-seconds date range. `None` leaves that end open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DateRange {
    pub from: Option<i64>,
    pub to: Option<i64>,
}

impl DateRange {
    pub fn all() -> Self {
        Self::default()
    }

    pub fn new(from: Option<i64>, to: Option<i64>) -> Self {
        Self { from, to }
    }

    /// Both ends inclusive.
    pub fn contains(&self, at: i64) -> bool {
        self.from.is_none_or(|from| at >= from) && self.to.is_none_or(|to| at <= to)
    }

    pub fn is_all(&self) -> bool {
        self.from.is_none() && self.to.is_none()
    }
}

/// The three phases a reviewed move can belong to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GamePhase {
    Opening,
    Middlegame,
    Endgame,
}

impl GamePhase {
    pub const ALL: [GamePhase; 3] = [
        GamePhase::Opening,
        GamePhase::Middlegame,
        GamePhase::Endgame,
    ];

    #[allow(dead_code)] // stable key for stored phase rows; labels are used by the screen.
    pub fn key(self) -> &'static str {
        match self {
            GamePhase::Opening => "opening",
            GamePhase::Middlegame => "middlegame",
            GamePhase::Endgame => "endgame",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GamePhase::Opening => "Opening",
            GamePhase::Middlegame => "Middlegame",
            GamePhase::Endgame => "Endgame",
        }
    }
}

/// Material signature of a game that reached an endgame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EndgameType {
    Pawn,
    Rook,
    MinorPiece,
    Queen,
    Mixed,
}

impl EndgameType {
    #[allow(dead_code)] // complete enum surface used by analytics tests and later training.
    pub const ALL: [EndgameType; 5] = [
        EndgameType::Pawn,
        EndgameType::Rook,
        EndgameType::MinorPiece,
        EndgameType::Queen,
        EndgameType::Mixed,
    ];

    pub fn key(self) -> &'static str {
        match self {
            EndgameType::Pawn => "pawn",
            EndgameType::Rook => "rook",
            EndgameType::MinorPiece => "minor_piece",
            EndgameType::Queen => "queen",
            EndgameType::Mixed => "mixed",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            EndgameType::Pawn => "Pawn",
            EndgameType::Rook => "Rook",
            EndgameType::MinorPiece => "Minor piece",
            EndgameType::Queen => "Queen",
            EndgameType::Mixed => "Mixed",
        }
    }
}

/// A point in a stored game, plys counted from zero like the review screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovePosition {
    pub ply: usize,
    pub san: String,
}

/// A move link that already names the game it comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveRef {
    pub game_id: i64,
    pub ply: usize,
    pub san: String,
}

/// A source reference for a weakness row: game, position and context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRef {
    pub game_id: i64,
    pub ply: usize,
    pub san: String,
    pub opponent: String,
    pub opening: String,
}

/// What replaying a stored PGN established about its phases and opening.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplayInfo {
    pub plies: usize,
    pub sans: Vec<String>,
    /// One phase per ply, in order.
    pub phases: Vec<GamePhase>,
    pub theory_depth: usize,
    /// The deepest shipped opening line matched by the move order, when any.
    pub recognised_opening: Option<String>,
    /// First player move at or after the theory depth, when the game left the
    /// shipped table on a player move.
    pub theory_exit: Option<MovePosition>,
    /// Zero-based index of the ply after which the endgame condition held.
    pub endgame_start: Option<usize>,
    pub endgame_type: Option<EndgameType>,
}

/// The latest completed review of a game, with its stored moves.
#[derive(Clone, Debug, PartialEq)]
pub struct GameReview {
    pub id: i64,
    pub accuracy_white: Option<f64>,
    pub accuracy_black: Option<f64>,
    pub depth: Option<u32>,
    pub created_at: i64,
    pub moves: Vec<StoredReviewMove>,
}

/// One filtered game with everything analytics needs, loaded once.
#[derive(Clone, Debug, PartialEq)]
pub struct AnalyticsGame {
    pub id: i64,
    pub source: GameSource,
    pub white: String,
    pub black: String,
    pub player_colour: Option<Color>,
    /// Board result: `1-0`, `0-1`, `1/2-1/2` or `*`.
    pub result: String,
    pub time_control: Option<String>,
    pub time_class: Option<TimeClass>,
    pub opening: String,
    pub eco: Option<String>,
    pub played_at: Option<i64>,
    pub imported_at: i64,
    pub termination: Option<String>,
    pub rated: bool,
    pub pgn: String,
    pub review: Option<GameReview>,
    pub replay: Option<ReplayInfo>,
}

impl AnalyticsGame {
    /// The timestamp used for ordering and date filters.
    pub fn effective_at(&self) -> i64 {
        self.played_at.unwrap_or(self.imported_at)
    }

    /// The player's outcome when the player's colour is known.
    pub fn outcome(&self) -> PlayerResult {
        match self.player_colour {
            Some(colour) => outcome_for(self, colour),
            None => PlayerResult::Unknown,
        }
    }

    /// The player's accuracy from the latest completed review, if any.
    pub fn player_accuracy(&self) -> Option<f64> {
        let colour = self.player_colour?;
        self.accuracy_for(colour)
    }

    pub fn accuracy_for(&self, colour: Color) -> Option<f64> {
        let review = self.review.as_ref()?;
        match colour {
            Color::White => review.accuracy_white,
            Color::Black => review.accuracy_black,
        }
    }

    /// The opponent's name for a side, used in source labels.
    pub fn opponent_for(&self, colour: Color) -> String {
        match colour {
            Color::White => self.black.clone(),
            Color::Black => self.white.clone(),
        }
    }
}

/// Outcome row shared by every breakdown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutcomeCounts {
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    /// Games whose player colour or result could not be attributed.
    pub unknown: u32,
}

impl OutcomeCounts {
    pub fn add(&mut self, outcome: PlayerResult) {
        match outcome {
            PlayerResult::Win => self.wins += 1,
            PlayerResult::Draw => self.draws += 1,
            PlayerResult::Loss => self.losses += 1,
            PlayerResult::Unknown => self.unknown += 1,
        }
    }

    pub fn games(&self) -> u32 {
        self.wins + self.draws + self.losses + self.unknown
    }

    /// Games with an attributed result.
    pub fn decided(&self) -> u32 {
        self.wins + self.draws + self.losses
    }

    /// Percentage of available points from attributed games: win 100, draw 50.
    pub fn score_percent(&self) -> Option<f64> {
        let decided = self.decided();
        if decided == 0 {
            return None;
        }
        let points = self.wins as f64 + 0.5 * self.draws as f64;
        Some(points / decided as f64 * 100.0)
    }
}

/// Performance for one colour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColourStats {
    pub outcomes: OutcomeCounts,
    pub average_accuracy: Option<f64>,
    pub accuracy_sample: u32,
}

/// Performance for one time class. Key `unknown` groups games with no class.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeClassStats {
    pub key: String,
    pub label: String,
    pub outcomes: OutcomeCounts,
    pub average_accuracy: Option<f64>,
    pub accuracy_sample: u32,
}

/// Performance for one recognised opening, both colours together.
#[derive(Clone, Debug, PartialEq)]
pub struct OpeningStats {
    pub opening: String,
    pub outcomes: OutcomeCounts,
    pub average_accuracy: Option<f64>,
    pub accuracy_sample: u32,
}

/// One reviewed game plotted on the accuracy trend.
#[derive(Clone, Debug, PartialEq)]
pub struct AccuracyPoint {
    pub game_id: i64,
    pub at: i64,
    pub accuracy: f64,
    pub source: GameSource,
    pub opening: String,
}

/// One stored rating sample, before grouping into labelled series.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RatingSample {
    pub source: GameSource,
    pub username: String,
    pub category: String,
    pub rating: i64,
    pub recorded_at: i64,
}

/// One point on a labelled rating series.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RatingHistoryPoint {
    pub at: i64,
    pub rating: i64,
}

/// One platform, account and category of ratings. Platforms and categories
/// are never merged into a single series.
#[derive(Clone, Debug, PartialEq)]
pub struct RatingSeries {
    pub source: GameSource,
    pub username: String,
    pub category_key: String,
    pub category_label: String,
    pub points: Vec<RatingHistoryPoint>,
}

impl RatingSeries {
    /// The source named on the chart and in the table.
    pub fn source_label(&self) -> String {
        format!(
            "{} ({}) {}",
            self.source.label(),
            self.username,
            self.category_label
        )
    }
}

/// Average accuracy of the moves that fall in one phase.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PhaseStat {
    pub average_accuracy: Option<f64>,
    pub moves: u32,
}

/// Separate accuracy for opening, middlegame and endgame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PhaseAccuracy {
    pub opening: PhaseStat,
    pub middlegame: PhaseStat,
    pub endgame: PhaseStat,
}

impl PhaseAccuracy {
    pub fn get(&self, phase: GamePhase) -> PhaseStat {
        match phase {
            GamePhase::Opening => self.opening,
            GamePhase::Middlegame => self.middlegame,
            GamePhase::Endgame => self.endgame,
        }
    }
}

/// One weakness bucket with source references that open the review screen.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaknessBucket {
    pub key: String,
    pub label: String,
    /// Problem moves for move buckets, or games for endgame buckets.
    pub count: u32,
    /// Sum of stored expected-score loss for move buckets, or points dropped
    /// (win 0, draw 0.5, loss 1) for endgame buckets.
    pub total_win_loss: f64,
    pub sources: Vec<SourceRef>,
}

/// Time-trouble performance from stored timeouts and time-trouble themes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimeTroubleReport {
    pub timeout_games: u32,
    pub timeout_losses: u32,
    /// Record in games that ended on a timeout.
    pub outcomes: OutcomeCounts,
    /// Player problem moves that carry the TimeTrouble theme.
    pub theme_moves: u32,
    pub theme_win_loss: f64,
    pub sources: Vec<SourceRef>,
}

impl TimeTroubleReport {
    pub fn has_data(&self) -> bool {
        self.timeout_games > 0 || self.theme_moves > 0
    }

    pub fn score_percent(&self) -> Option<f64> {
        self.outcomes.score_percent()
    }
}

/// The six weakness categories plus the data-gap counts behind them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeaknessReport {
    pub mistake_classes: Vec<WeaknessBucket>,
    pub tactical_themes: Vec<WeaknessBucket>,
    pub positional_themes: Vec<WeaknessBucket>,
    pub endgame_types: Vec<WeaknessBucket>,
    pub time_trouble: TimeTroubleReport,
    pub phase_accuracy: PhaseAccuracy,
    pub reviewed_problem_moves: u32,
    pub reviewed_games: u32,
    pub games_without_review: u32,
    pub games_without_colour: u32,
    /// Reviewed games whose stored moves had no theme data at all, typically
    /// reviews stored before schema V7.
    pub games_without_theme_data: u32,
}

/// One opening row in a colour repertoire view.
#[derive(Clone, Debug, PartialEq)]
pub struct RepertoireLine {
    pub opening: String,
    pub outcomes: OutcomeCounts,
    pub average_accuracy: Option<f64>,
    pub accuracy_sample: u32,
    /// Earliest theory exit among games that left the shipped table on a
    /// player move. `theory_exit_games` counts every such game.
    pub first_theory_exit: Option<MoveRef>,
    pub theory_exit_games: u32,
    /// Earliest evaluation fall among reviewed games for this opening.
    pub first_evaluation_fall: Option<MoveRef>,
    pub reviewed_games: u32,
}

/// One mistake handed to the future personalised puzzle session (F54).
#[derive(Clone, Debug, PartialEq)]
pub struct MistakePracticeItem {
    pub game_id: i64,
    pub ply: usize,
    pub san: String,
    pub classification: String,
    pub classification_label: String,
    pub theme: Option<Theme>,
    pub theme_label: Option<String>,
    pub win_loss: f64,
}

/// The prepared practice session request. Step 11 F54 consumes this shape;
/// Step 8 only populates it and shows the prepared summary.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MistakePracticeRequest {
    pub profile_id: i64,
    pub filter: PlatformFilter,
    pub range: DateRange,
    pub items: Vec<MistakePracticeItem>,
}

impl MistakePracticeRequest {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Number of distinct source games in the request.
    pub fn source_games(&self) -> usize {
        let mut ids: Vec<i64> = self.items.iter().map(|i| i.game_id).collect();
        ids.sort_unstable();
        ids.dedup();
        ids.len()
    }

    /// Theme counts in the request, most frequent first.
    pub fn theme_counts(&self) -> Vec<(Theme, u32)> {
        let mut counts: BTreeMap<&'static str, (Theme, u32)> = BTreeMap::new();
        for item in &self.items {
            if let Some(theme) = item.theme {
                let entry = counts.entry(theme.key()).or_insert((theme, 0));
                entry.1 += 1;
            }
        }
        let mut list: Vec<(Theme, u32)> = counts.into_values().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.label().cmp(b.0.label())));
        list
    }
}

/// Every figure the Insights screen shows for one profile, filter and range.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InsightsSnapshot {
    pub profile_id: i64,
    pub filter: PlatformFilter,
    pub range: DateRange,
    pub games_total: u32,
    pub outcomes: OutcomeCounts,
    pub white: ColourStats,
    pub black: ColourStats,
    pub by_time_class: Vec<TimeClassStats>,
    pub openings: Vec<OpeningStats>,
    pub accuracy_trend: Vec<AccuracyPoint>,
    pub phase_accuracy: PhaseAccuracy,
    pub rating_series: Vec<RatingSeries>,
    pub repertoire_white: Vec<RepertoireLine>,
    pub repertoire_black: Vec<RepertoireLine>,
    pub weaknesses: WeaknessReport,
    pub mistake_request: MistakePracticeRequest,
    pub games_without_review: u32,
    pub games_without_colour: u32,
}

/// Everything loaded for one profile, before filters are applied.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnalyticsData {
    pub profile_id: i64,
    pub games: Vec<AnalyticsGame>,
    pub ratings: Vec<RatingSample>,
}

impl AnalyticsData {
    /// Apply a platform filter and date range and build every report.
    pub fn snapshot(&self, filter: PlatformFilter, range: DateRange) -> InsightsSnapshot {
        let games: Vec<&AnalyticsGame> = self
            .games
            .iter()
            .filter(|g| filter.matches(g.source) && range.contains(g.effective_at()))
            .collect();

        let mut overall = OutcomeCounts::default();
        let mut white = Acc::default();
        let mut black = Acc::default();
        let mut time_map: BTreeMap<String, (String, Acc)> = BTreeMap::new();
        let mut opening_map: BTreeMap<String, Acc> = BTreeMap::new();
        let mut accuracy_trend = Vec::new();

        for game in &games {
            let outcome = game.outcome();
            overall.add(outcome);
            match game.player_colour {
                Some(Color::White) => white.add(game),
                Some(Color::Black) => black.add(game),
                None => {}
            }
            let (tc_key, tc_label) = match game.time_class {
                Some(class) => (class.key().to_string(), class.label().to_string()),
                None => ("unknown".to_string(), "Unknown".to_string()),
            };
            let entry = time_map
                .entry(tc_key)
                .or_insert_with(|| (tc_label, Acc::default()));
            entry.1.add(game);
            opening_map
                .entry(game.opening.clone())
                .or_default()
                .add(game);
            if let Some(accuracy) = game.player_accuracy() {
                accuracy_trend.push(AccuracyPoint {
                    game_id: game.id,
                    at: game.effective_at(),
                    accuracy,
                    source: game.source,
                    opening: game.opening.clone(),
                });
            }
        }
        accuracy_trend.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.game_id.cmp(&b.game_id)));

        let mut by_time_class: Vec<TimeClassStats> = time_map
            .into_iter()
            .map(|(key, (label, acc))| TimeClassStats {
                key,
                label,
                outcomes: acc.outcomes,
                average_accuracy: acc.average(),
                accuracy_sample: acc.accuracy_count,
            })
            .collect();
        by_time_class.sort_by(|a, b| {
            time_class_rank(&a.key)
                .cmp(&time_class_rank(&b.key))
                .then_with(|| a.label.cmp(&b.label))
        });

        let mut openings: Vec<OpeningStats> = opening_map
            .into_iter()
            .map(|(opening, acc)| OpeningStats {
                opening,
                outcomes: acc.outcomes,
                average_accuracy: acc.average(),
                accuracy_sample: acc.accuracy_count,
            })
            .collect();
        openings.sort_by(|a, b| {
            b.outcomes
                .games()
                .cmp(&a.outcomes.games())
                .then_with(|| a.opening.cmp(&b.opening))
        });

        let (weaknesses, mistakes) = analyze_reviews(&games);
        let phase_accuracy = weaknesses.phase_accuracy;
        let mut mistakes = mistakes;
        mistakes.sort_by(|a, b| {
            b.win_loss
                .total_cmp(&a.win_loss)
                .then_with(|| a.game_id.cmp(&b.game_id))
                .then_with(|| a.ply.cmp(&b.ply))
        });
        mistakes.truncate(MISTAKE_PRACTICE_LIMIT);
        let mistake_request = MistakePracticeRequest {
            profile_id: self.profile_id,
            filter,
            range,
            items: mistakes,
        };

        let games_without_review = games.iter().filter(|g| g.review.is_none()).count() as u32;
        let games_without_colour =
            games.iter().filter(|g| g.player_colour.is_none()).count() as u32;

        InsightsSnapshot {
            profile_id: self.profile_id,
            filter,
            range,
            games_total: games.len() as u32,
            outcomes: overall,
            white: ColourStats {
                outcomes: white.outcomes,
                average_accuracy: white.average(),
                accuracy_sample: white.accuracy_count,
            },
            black: ColourStats {
                outcomes: black.outcomes,
                average_accuracy: black.average(),
                accuracy_sample: black.accuracy_count,
            },
            by_time_class,
            openings,
            accuracy_trend,
            phase_accuracy,
            rating_series: build_rating_series(&self.ratings, filter, range),
            repertoire_white: build_repertoire(&games, Color::White),
            repertoire_black: build_repertoire(&games, Color::Black),
            weaknesses,
            mistake_request,
            games_without_review,
            games_without_colour,
        }
    }
}

#[derive(Default)]
struct Acc {
    outcomes: OutcomeCounts,
    accuracy_sum: f64,
    accuracy_count: u32,
}

impl Acc {
    fn add(&mut self, game: &AnalyticsGame) {
        let colour = game.player_colour;
        match colour {
            Some(colour) => self.outcomes.add(outcome_for(game, colour)),
            None => self.outcomes.add(PlayerResult::Unknown),
        }
        if let Some(accuracy) = game.player_accuracy() {
            self.accuracy_sum += accuracy;
            self.accuracy_count += 1;
        }
    }

    fn average(&self) -> Option<f64> {
        if self.accuracy_count == 0 {
            None
        } else {
            Some(self.accuracy_sum / self.accuracy_count as f64)
        }
    }
}

fn time_class_rank(key: &str) -> u8 {
    match key {
        "bullet" => 0,
        "blitz" => 1,
        "rapid" => 2,
        "classical" => 3,
        "correspondence" => 4,
        _ => 5,
    }
}

fn outcome_for(game: &AnalyticsGame, colour: Color) -> PlayerResult {
    match (colour, game.result.as_str()) {
        (Color::White, "1-0") | (Color::Black, "0-1") => PlayerResult::Win,
        (_, "1/2-1/2") => PlayerResult::Draw,
        (Color::White, "0-1") | (Color::Black, "1-0") => PlayerResult::Loss,
        _ => PlayerResult::Unknown,
    }
}

fn is_player_ply(ply: usize, colour: Color) -> bool {
    match colour {
        Color::White => ply.is_multiple_of(2),
        Color::Black => !ply.is_multiple_of(2),
    }
}

fn build_rating_series(
    samples: &[RatingSample],
    filter: PlatformFilter,
    range: DateRange,
) -> Vec<RatingSeries> {
    let mut map: BTreeMap<(u8, String, String, String), RatingSeries> = BTreeMap::new();
    for sample in samples {
        if !filter.matches(sample.source) || !range.contains(sample.recorded_at) {
            continue;
        }
        let category_label = TimeClass::parse(&sample.category)
            .map(|c| c.label().to_string())
            .unwrap_or_else(|| sample.category.clone());
        let key = (
            source_rank(sample.source),
            sample.source.key().to_string(),
            sample.username.clone(),
            sample.category.clone(),
        );
        let series = map.entry(key).or_insert_with(|| RatingSeries {
            source: sample.source,
            username: sample.username.clone(),
            category_key: sample.category.clone(),
            category_label,
            points: Vec::new(),
        });
        series.points.push(RatingHistoryPoint {
            at: sample.recorded_at,
            rating: sample.rating,
        });
    }
    let mut series: Vec<RatingSeries> = map.into_values().collect();
    for item in &mut series {
        item.points.sort_by_key(|p| p.at);
    }
    series.sort_by(|a, b| {
        source_rank(a.source)
            .cmp(&source_rank(b.source))
            .then_with(|| a.category_label.cmp(&b.category_label))
            .then_with(|| a.username.cmp(&b.username))
    });
    series
}

fn build_repertoire(games: &[&AnalyticsGame], colour: Color) -> Vec<RepertoireLine> {
    struct LineAcc {
        outcomes: OutcomeCounts,
        accuracy_sum: f64,
        accuracy_count: u32,
        theory_exit_games: u32,
        first_theory_exit: Option<MoveRef>,
        reviewed_games: u32,
        first_evaluation_fall: Option<MoveRef>,
    }
    impl Default for LineAcc {
        fn default() -> Self {
            Self {
                outcomes: OutcomeCounts::default(),
                accuracy_sum: 0.0,
                accuracy_count: 0,
                theory_exit_games: 0,
                first_theory_exit: None,
                reviewed_games: 0,
                first_evaluation_fall: None,
            }
        }
    }
    fn earlier(candidate: &MoveRef, current: &Option<MoveRef>) -> bool {
        match current {
            None => true,
            Some(existing) => {
                (candidate.ply, candidate.game_id, candidate.san.as_str())
                    < (existing.ply, existing.game_id, existing.san.as_str())
            }
        }
    }

    let mut map: BTreeMap<String, LineAcc> = BTreeMap::new();
    for game in games {
        if game.player_colour != Some(colour) {
            continue;
        }
        let entry = map.entry(game.opening.clone()).or_default();
        entry.outcomes.add(outcome_for(game, colour));
        if let Some(accuracy) = game.accuracy_for(colour) {
            entry.accuracy_sum += accuracy;
            entry.accuracy_count += 1;
        }
        if let Some(exit) = game.replay.as_ref().and_then(|r| r.theory_exit.as_ref()) {
            entry.theory_exit_games += 1;
            let candidate = MoveRef {
                game_id: game.id,
                ply: exit.ply,
                san: exit.san.clone(),
            };
            if earlier(&candidate, &entry.first_theory_exit) {
                entry.first_theory_exit = Some(candidate);
            }
        }
        if let Some(review) = game.review.as_ref() {
            entry.reviewed_games += 1;
            if let Some(fall) = first_evaluation_fall(review, colour) {
                let candidate = MoveRef {
                    game_id: game.id,
                    ply: fall.ply,
                    san: fall.san,
                };
                if earlier(&candidate, &entry.first_evaluation_fall) {
                    entry.first_evaluation_fall = Some(candidate);
                }
            }
        }
    }

    let mut lines: Vec<RepertoireLine> = map
        .into_iter()
        .map(|(opening, acc)| RepertoireLine {
            opening,
            outcomes: acc.outcomes,
            average_accuracy: if acc.accuracy_count == 0 {
                None
            } else {
                Some(acc.accuracy_sum / acc.accuracy_count as f64)
            },
            accuracy_sample: acc.accuracy_count,
            first_theory_exit: acc.first_theory_exit,
            theory_exit_games: acc.theory_exit_games,
            first_evaluation_fall: acc.first_evaluation_fall,
            reviewed_games: acc.reviewed_games,
        })
        .collect();
    lines.sort_by(|a, b| {
        b.outcomes
            .games()
            .cmp(&a.outcomes.games())
            .then_with(|| a.opening.cmp(&b.opening))
    });
    lines
}

/// The first player move that is classified as a problem, or when the row has
/// no classification, the first player move whose stored expected-score loss
/// reaches [`EVALUATION_FALL_WIN_LOSS`].
fn first_evaluation_fall(review: &GameReview, colour: Color) -> Option<MovePosition> {
    for m in &review.moves {
        if !is_player_ply(m.ply, colour) {
            continue;
        }
        let class = m
            .classification
            .as_deref()
            .and_then(Classification::from_key);
        let falls = match class {
            Some(class) => class.is_problem(),
            None => m
                .win_loss
                .is_some_and(|loss| loss >= EVALUATION_FALL_WIN_LOSS),
        };
        if falls {
            return Some(MovePosition {
                ply: m.ply,
                san: m.san.clone(),
            });
        }
    }
    None
}

struct BucketBuilder {
    key: String,
    label: String,
    count: u32,
    total_win_loss: f64,
    sources: Vec<(f64, SourceRef)>,
}

impl BucketBuilder {
    fn new(key: &str, label: &str) -> Self {
        Self {
            key: key.to_string(),
            label: label.to_string(),
            count: 0,
            total_win_loss: 0.0,
            sources: Vec::new(),
        }
    }

    fn push(&mut self, source: SourceRef, weight: f64) {
        self.count += 1;
        self.total_win_loss += weight;
        self.sources.push((weight, source));
    }

    fn finish(mut self) -> WeaknessBucket {
        self.sources.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| a.1.game_id.cmp(&b.1.game_id))
                .then_with(|| a.1.ply.cmp(&b.1.ply))
        });
        let sources = self
            .sources
            .into_iter()
            .take(5)
            .map(|(_, source)| source)
            .collect();
        WeaknessBucket {
            key: self.key,
            label: self.label,
            count: self.count,
            total_win_loss: self.total_win_loss,
            sources,
        }
    }
}

fn finish_move_buckets(map: BTreeMap<String, BucketBuilder>) -> Vec<WeaknessBucket> {
    let mut buckets: Vec<WeaknessBucket> = map.into_values().map(BucketBuilder::finish).collect();
    buckets.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| b.total_win_loss.total_cmp(&a.total_win_loss))
            .then_with(|| a.label.cmp(&b.label))
    });
    buckets
}

fn finish_weight_buckets(map: BTreeMap<String, BucketBuilder>) -> Vec<WeaknessBucket> {
    let mut buckets: Vec<WeaknessBucket> = map.into_values().map(BucketBuilder::finish).collect();
    buckets.sort_by(|a, b| {
        b.total_win_loss
            .total_cmp(&a.total_win_loss)
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| a.label.cmp(&b.label))
    });
    buckets
}

#[derive(Default)]
struct PhaseAcc {
    opening_sum: f64,
    opening_count: u32,
    middlegame_sum: f64,
    middlegame_count: u32,
    endgame_sum: f64,
    endgame_count: u32,
}

impl PhaseAcc {
    fn add(&mut self, phase: GamePhase, accuracy: f64) {
        match phase {
            GamePhase::Opening => {
                self.opening_sum += accuracy;
                self.opening_count += 1;
            }
            GamePhase::Middlegame => {
                self.middlegame_sum += accuracy;
                self.middlegame_count += 1;
            }
            GamePhase::Endgame => {
                self.endgame_sum += accuracy;
                self.endgame_count += 1;
            }
        }
    }

    fn finish(self) -> PhaseAccuracy {
        let stat = |sum: f64, count: u32| PhaseStat {
            average_accuracy: if count == 0 {
                None
            } else {
                Some(sum / count as f64)
            },
            moves: count,
        };
        PhaseAccuracy {
            opening: stat(self.opening_sum, self.opening_count),
            middlegame: stat(self.middlegame_sum, self.middlegame_count),
            endgame: stat(self.endgame_sum, self.endgame_count),
        }
    }
}

#[derive(Default)]
struct TimeTroubleAcc {
    timeout_games: u32,
    timeout_losses: u32,
    outcomes: OutcomeCounts,
    theme_moves: u32,
    theme_win_loss: f64,
    sources: Vec<(f64, SourceRef)>,
}

impl TimeTroubleAcc {
    fn push_source(&mut self, source: SourceRef, weight: f64) {
        self.sources.push((weight, source));
    }

    fn finish(mut self) -> TimeTroubleReport {
        self.sources.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| a.1.game_id.cmp(&b.1.game_id))
                .then_with(|| a.1.ply.cmp(&b.1.ply))
        });
        let mut seen: HashSet<(i64, usize)> = HashSet::new();
        let mut sources = Vec::new();
        for (_, source) in self.sources {
            if seen.insert((source.game_id, source.ply)) {
                sources.push(source);
                if sources.len() >= 5 {
                    break;
                }
            }
        }
        TimeTroubleReport {
            timeout_games: self.timeout_games,
            timeout_losses: self.timeout_losses,
            outcomes: self.outcomes,
            theme_moves: self.theme_moves,
            theme_win_loss: self.theme_win_loss,
            sources,
        }
    }
}

fn analyze_reviews(games: &[&AnalyticsGame]) -> (WeaknessReport, Vec<MistakePracticeItem>) {
    let mut reviewed_games = 0u32;
    let mut games_without_review = 0u32;
    let mut games_without_colour = 0u32;
    let mut games_without_theme_data = 0u32;
    let mut reviewed_problem_moves = 0u32;
    let mut class_buckets: BTreeMap<String, BucketBuilder> = BTreeMap::new();
    let mut tactical: BTreeMap<String, BucketBuilder> = BTreeMap::new();
    let mut positional: BTreeMap<String, BucketBuilder> = BTreeMap::new();
    let mut endgame_buckets: BTreeMap<String, BucketBuilder> = BTreeMap::new();
    let mut phase_acc = PhaseAcc::default();
    let mut time_trouble = TimeTroubleAcc::default();
    let mut mistakes: Vec<MistakePracticeItem> = Vec::new();

    for game in games {
        if game.review.is_none() {
            games_without_review += 1;
        }
        if game.player_colour.is_none() {
            games_without_colour += 1;
        }
    }

    // Endgame type buckets: games that reached an endgame, weighted by points
    // dropped from the player's point of view.
    for game in games {
        let Some(colour) = game.player_colour else {
            continue;
        };
        let Some(replay) = game.replay.as_ref() else {
            continue;
        };
        let Some(kind) = replay.endgame_type else {
            continue;
        };
        let dropped = match outcome_for(game, colour) {
            PlayerResult::Win => 0.0,
            PlayerResult::Draw => 0.5,
            PlayerResult::Loss => 1.0,
            PlayerResult::Unknown => continue,
        };
        let start = replay.endgame_start.unwrap_or(0);
        let source = SourceRef {
            game_id: game.id,
            ply: start,
            san: replay.sans.get(start).cloned().unwrap_or_default(),
            opponent: game.opponent_for(colour),
            opening: game.opening.clone(),
        };
        endgame_buckets
            .entry(kind.key().to_string())
            .or_insert_with(|| BucketBuilder::new(kind.key(), kind.label()))
            .push(source, dropped);
    }

    // Review-derived weaknesses: classifications, themes, phase accuracy and
    // the mistake practice list.
    for game in games {
        let Some(review) = game.review.as_ref() else {
            continue;
        };
        let Some(colour) = game.player_colour else {
            continue;
        };
        reviewed_games += 1;
        let player_moves: Vec<&StoredReviewMove> = review
            .moves
            .iter()
            .filter(|m| is_player_ply(m.ply, colour))
            .collect();
        let has_problem_move = player_moves.iter().any(|m| {
            m.classification
                .as_deref()
                .and_then(Classification::from_key)
                .is_some_and(Classification::is_problem)
        });
        if has_problem_move && review.moves.iter().all(|m| m.themes.is_empty()) {
            games_without_theme_data += 1;
        }
        if let Some(replay) = game.replay.as_ref() {
            for m in &review.moves {
                if !is_player_ply(m.ply, colour) {
                    continue;
                }
                if let (Some(accuracy), Some(phase)) = (m.accuracy, replay.phases.get(m.ply)) {
                    phase_acc.add(*phase, accuracy);
                }
            }
        }
        for m in &review.moves {
            if !is_player_ply(m.ply, colour) {
                continue;
            }
            let Some(class) = m
                .classification
                .as_deref()
                .and_then(Classification::from_key)
            else {
                continue;
            };
            if !class.is_problem() {
                continue;
            }
            reviewed_problem_moves += 1;
            let weight = m.win_loss.unwrap_or(0.0);
            let source = SourceRef {
                game_id: game.id,
                ply: m.ply,
                san: m.san.clone(),
                opponent: game.opponent_for(colour),
                opening: game.opening.clone(),
            };
            class_buckets
                .entry(class.key().to_string())
                .or_insert_with(|| BucketBuilder::new(class.key(), class.label()))
                .push(source.clone(), weight);

            let mut seen: HashSet<Theme> = HashSet::new();
            for theme in &m.themes {
                if !seen.insert(*theme) {
                    continue;
                }
                if *theme == Theme::TimeTrouble {
                    time_trouble.theme_moves += 1;
                    time_trouble.theme_win_loss += weight;
                    time_trouble.push_source(source.clone(), weight);
                } else if TACTICAL_THEMES.contains(theme) {
                    tactical
                        .entry(theme.key().to_string())
                        .or_insert_with(|| BucketBuilder::new(theme.key(), theme.label()))
                        .push(source.clone(), weight);
                } else if POSITIONAL_THEMES.contains(theme) {
                    positional
                        .entry(theme.key().to_string())
                        .or_insert_with(|| BucketBuilder::new(theme.key(), theme.label()))
                        .push(source.clone(), weight);
                }
            }
            let primary = m.themes.first().copied();
            mistakes.push(MistakePracticeItem {
                game_id: game.id,
                ply: m.ply,
                san: m.san.clone(),
                classification: class.key().to_string(),
                classification_label: class.label().to_string(),
                theme: primary,
                theme_label: primary.map(|t| t.label().to_string()),
                win_loss: weight,
            });
        }
    }

    // Time trouble from stored timeout terminations, attributed like results.
    for game in games {
        let Some(termination) = game.termination.as_deref() else {
            continue;
        };
        if !termination.starts_with("Timeout") {
            continue;
        }
        let Some(colour) = game.player_colour else {
            continue;
        };
        let outcome = outcome_for(game, colour);
        time_trouble.timeout_games += 1;
        if outcome == PlayerResult::Loss {
            time_trouble.timeout_losses += 1;
        }
        time_trouble.outcomes.add(outcome);
        let (ply, san) = match game.replay.as_ref() {
            Some(replay) => {
                let ply = replay.plies.saturating_sub(1);
                (ply, replay.sans.get(ply).cloned().unwrap_or_default())
            }
            None => (0, String::new()),
        };
        let dropped = match outcome {
            PlayerResult::Win => 0.0,
            PlayerResult::Draw => 0.5,
            PlayerResult::Loss => 1.0,
            PlayerResult::Unknown => 0.0,
        };
        time_trouble.push_source(
            SourceRef {
                game_id: game.id,
                ply,
                san,
                opponent: game.opponent_for(colour),
                opening: game.opening.clone(),
            },
            dropped,
        );
    }

    let report = WeaknessReport {
        mistake_classes: finish_move_buckets(class_buckets),
        tactical_themes: finish_move_buckets(tactical),
        positional_themes: finish_move_buckets(positional),
        endgame_types: finish_weight_buckets(endgame_buckets),
        time_trouble: time_trouble.finish(),
        phase_accuracy: phase_acc.finish(),
        reviewed_problem_moves,
        reviewed_games,
        games_without_review,
        games_without_colour,
        games_without_theme_data,
    };
    (report, mistakes)
}

/// Whether the position has no queens and at most 12 points of combined
/// non-pawn, non-king material (queen 9, rook 5, bishop or knight 3).
fn is_endgame_board(board: &shakmaty::Board) -> bool {
    let mut queen = false;
    let mut non_pawn = 0;
    for sq in shakmaty::Square::ALL {
        let Some(piece) = board.piece_at(sq) else {
            continue;
        };
        match piece.role {
            shakmaty::Role::Queen => {
                queen = true;
                non_pawn += 9;
            }
            shakmaty::Role::Rook => non_pawn += 5,
            shakmaty::Role::Bishop | shakmaty::Role::Knight => non_pawn += 3,
            shakmaty::Role::Pawn | shakmaty::Role::King => {}
        }
    }
    !queen && non_pawn <= 12
}

/// Material signature of the final position: Pawn, Rook, Minor piece, Queen
/// or Mixed when more than one of those kinds is present.
fn classify_endgame(board: &shakmaty::Board) -> EndgameType {
    let mut queens = false;
    let mut rooks = false;
    let mut minors = false;
    let mut pawns = false;
    for sq in shakmaty::Square::ALL {
        let Some(piece) = board.piece_at(sq) else {
            continue;
        };
        match piece.role {
            shakmaty::Role::Queen => queens = true,
            shakmaty::Role::Rook => rooks = true,
            shakmaty::Role::Bishop | shakmaty::Role::Knight => minors = true,
            shakmaty::Role::Pawn => pawns = true,
            shakmaty::Role::King => {}
        }
    }
    let kinds = u8::from(queens) + u8::from(rooks) + u8::from(minors);
    if kinds == 0 {
        return if pawns {
            EndgameType::Pawn
        } else {
            EndgameType::Mixed
        };
    }
    if kinds > 1 {
        return EndgameType::Mixed;
    }
    if queens {
        EndgameType::Queen
    } else if rooks {
        EndgameType::Rook
    } else {
        EndgameType::MinorPiece
    }
}

/// Replay a stored PGN once for its phases, opening exit and endgame type.
fn build_replay(pgn: &str, player_colour: Option<Color>) -> Option<ReplayInfo> {
    let parsed = crate::chess_core::parse_pgn(pgn).ok()?;
    let first = parsed.first()?;
    let (model, _) = crate::chess_core::game_from_parsed(first).ok()?;
    let ucis = model.uci_history();
    let sans: Vec<String> = model.entries().iter().map(|e| e.san.clone()).collect();
    let plies = ucis.len();
    let theory_depth = if plies == 0 {
        0
    } else {
        options::theory_depth(&ucis)
    };
    let recognised_opening = options::identify(&ucis).map(|o| o.name.to_string());
    let opening_plies = if theory_depth == 0 {
        MIN_OPENING_PLIES.min(plies)
    } else {
        theory_depth.min(plies)
    };
    let mut walk = match &first.start_fen {
        Some(fen) => Game::from_fen(fen).ok()?,
        None => Game::new(),
    };
    let mut phases = Vec::with_capacity(plies);
    let mut endgame_start: Option<usize> = None;
    for (i, uci) in ucis.iter().enumerate() {
        walk.play_uci(uci).ok()?;
        if endgame_start.is_none() && is_endgame_board(walk.board()) {
            endgame_start = Some(i);
        }
        let phase = if i < opening_plies {
            GamePhase::Opening
        } else if endgame_start.is_some() {
            GamePhase::Endgame
        } else {
            GamePhase::Middlegame
        };
        phases.push(phase);
    }
    let endgame_type = endgame_start.map(|_| classify_endgame(walk.board()));
    let theory_exit = player_colour.and_then(|colour| {
        if plies == 0 || theory_depth >= plies {
            return None;
        }
        (theory_depth..plies)
            .find(|&i| is_player_ply(i, colour))
            .map(|i| MovePosition {
                ply: i,
                san: sans.get(i).cloned().unwrap_or_default(),
            })
    });
    Some(ReplayInfo {
        plies,
        sans,
        phases,
        theory_depth,
        recognised_opening,
        theory_exit,
        endgame_start,
        endgame_type,
    })
}

struct RawAnalyticsGame {
    id: i64,
    platform: String,
    white: String,
    black: String,
    result: String,
    time_control: Option<String>,
    time_class: Option<String>,
    player_colour: Option<String>,
    eco: Option<String>,
    opening: Option<String>,
    played_at: Option<i64>,
    imported_at: i64,
    rated: bool,
    pgn: String,
    account_username: Option<String>,
}

impl Db {
    /// Load every game, its latest completed review and the profile's stored
    /// rating samples. Run this on a worker; the screen keeps the result and
    /// filters it locally.
    pub fn load_analytics(&self, profile_id: i64) -> Result<AnalyticsData> {
        let mut game_stmt = self.conn.prepare(
            "SELECT g.id, g.platform, g.white, g.black, COALESCE(g.result, ''),
                    g.time_control, g.time_class, g.player_colour, g.eco, g.opening,
                    g.played_at, g.imported_at, g.rated, g.pgn, a.username
             FROM games g
             LEFT JOIN linked_accounts a ON a.id = g.account_id
             WHERE g.profile_id = ?1
             ORDER BY COALESCE(g.played_at, g.imported_at), g.id",
        )?;
        let raw_games: Vec<RawAnalyticsGame> = game_stmt
            .query_map(params![profile_id], |r| {
                Ok(RawAnalyticsGame {
                    id: r.get(0)?,
                    platform: r.get(1)?,
                    white: r.get(2)?,
                    black: r.get(3)?,
                    result: r.get(4)?,
                    time_control: r.get(5)?,
                    time_class: r.get(6)?,
                    player_colour: r.get(7)?,
                    eco: r.get(8)?,
                    opening: r.get(9)?,
                    played_at: r.get(10)?,
                    imported_at: r.get(11)?,
                    rated: r.get::<_, i64>(12)? != 0,
                    pgn: r.get(13)?,
                    account_username: r.get(14)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut review_stmt = self.conn.prepare(
            "SELECT r.game_id, r.id, r.accuracy_white, r.accuracy_black, r.depth, r.created_at
             FROM reviews r JOIN games g ON g.id = r.game_id
             WHERE g.profile_id = ?1 AND r.accuracy_white IS NOT NULL
               AND r.id = (SELECT r2.id FROM reviews r2
                           WHERE r2.game_id = r.game_id
                             AND r2.accuracy_white IS NOT NULL
                           ORDER BY r2.created_at DESC, r2.id DESC LIMIT 1)",
        )?;
        let mut reviews: HashMap<i64, GameReview> = HashMap::new();
        {
            let rows = review_stmt.query_map(params![profile_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    GameReview {
                        id: r.get(1)?,
                        accuracy_white: r.get(2)?,
                        accuracy_black: r.get(3)?,
                        depth: r.get::<_, Option<i64>>(4)?.map(|d| d as u32),
                        created_at: r.get(5)?,
                        moves: Vec::new(),
                    },
                ))
            })?;
            for row in rows {
                let (game_id, review) = row?;
                reviews.insert(game_id, review);
            }
        }

        let mut move_stmt = self.conn.prepare(
            "SELECT r.game_id, m.ply, m.san, m.classification, m.cp_before, m.cp_after,
                    m.win_loss, m.accuracy, m.best_move, m.comment, m.themes, m.alternatives
             FROM review_moves m
             JOIN reviews r ON r.id = m.review_id
             JOIN games g ON g.id = r.game_id
             WHERE g.profile_id = ?1 AND r.accuracy_white IS NOT NULL
               AND r.id = (SELECT r2.id FROM reviews r2
                           WHERE r2.game_id = r.game_id
                             AND r2.accuracy_white IS NOT NULL
                           ORDER BY r2.created_at DESC, r2.id DESC LIMIT 1)
             ORDER BY r.game_id, m.ply",
        )?;
        {
            let rows = move_stmt.query_map(params![profile_id], |r| {
                let stored_themes: Option<String> = r.get(10)?;
                let stored_alternatives: Option<String> = r.get(11)?;
                Ok((
                    r.get::<_, i64>(0)?,
                    StoredReviewMove {
                        ply: r.get::<_, i64>(1)? as usize,
                        san: r.get(2)?,
                        classification: r.get(3)?,
                        cp_before: r.get(4)?,
                        cp_after: r.get(5)?,
                        win_loss: r.get(6)?,
                        accuracy: r.get(7)?,
                        best_move: r.get(8)?,
                        comment: r.get(9)?,
                        themes: super::parse_themes(stored_themes.as_deref()),
                        alternatives: super::parse_alternatives(stored_alternatives.as_deref()),
                    },
                ))
            })?;
            for row in rows {
                let (game_id, m) = row?;
                if let Some(review) = reviews.get_mut(&game_id) {
                    review.moves.push(m);
                }
            }
        }

        let mut games = Vec::with_capacity(raw_games.len());
        for raw in raw_games {
            let tags = super::catalog::pgn_tags(&raw.pgn);
            let tag = |name: &str| super::catalog::tag_value(&tags, name);
            let source = GameSource::parse(&raw.platform);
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
                .or_else(|| {
                    raw_tc
                        .as_deref()
                        .and_then(super::catalog::estimate_time_class)
                });
            let player_colour = match raw.player_colour.as_deref() {
                Some("white") => Some(Color::White),
                Some("black") => Some(Color::Black),
                _ => raw.account_username.as_deref().and_then(|username| {
                    if raw.white.eq_ignore_ascii_case(username) {
                        Some(Color::White)
                    } else if raw.black.eq_ignore_ascii_case(username) {
                        Some(Color::Black)
                    } else {
                        None
                    }
                }),
            };
            let termination = tag("Termination")
                .and_then(super::catalog::termination_label)
                .map(str::to_string);
            let review = reviews.remove(&raw.id);
            let replay = build_replay(&raw.pgn, player_colour);
            let opening = replay
                .as_ref()
                .and_then(|r| r.recognised_opening.clone())
                .unwrap_or_else(|| {
                    super::catalog::opening_name(raw.opening.as_deref(), &tags, raw.eco.as_deref())
                });
            games.push(AnalyticsGame {
                id: raw.id,
                source,
                white: raw.white,
                black: raw.black,
                player_colour,
                result: raw.result,
                time_control: raw_tc,
                time_class,
                opening,
                eco: raw.eco,
                played_at: raw.played_at,
                imported_at: raw.imported_at,
                termination,
                rated: raw.rated,
                pgn: raw.pgn,
                review,
                replay,
            });
        }

        let mut rating_stmt = self.conn.prepare(
            "SELECT a.platform, a.username, r.category, r.rating, r.recorded_at
             FROM account_ratings r
             JOIN linked_accounts a ON a.id = r.account_id
             WHERE a.profile_id = ?1 AND r.rating IS NOT NULL
             ORDER BY r.recorded_at, r.id",
        )?;
        let ratings: Vec<RatingSample> = rating_stmt
            .query_map(params![profile_id], |r| {
                let platform: String = r.get(0)?;
                Ok(RatingSample {
                    source: GameSource::parse(&platform),
                    username: r.get(1)?,
                    category: r.get(2)?,
                    rating: r.get(3)?,
                    recorded_at: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Ok(AnalyticsData {
            profile_id,
            games,
            ratings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::library::InsertOutcome;
    use crate::data::{NewGame, ReviewInput, ReviewMoveInput};
    use crate::import::{ImportedGame, Platform};

    const PGN_REVIEWED: &str = "[White \"Me\"]\n[Black \"Them\"]\n[Result \"1-0\"]\n[Termination \"Me won on time\"]\n\n1. a3 a6 2. b3 b6 3. a4 a5 4. h3 h6 5. h4 h5 1-0";
    const PGN_ENDGAME: &str = "[White \"Me\"]\n[Black \"Them\"]\n[Result \"0-1\"]\n[Termination \"Them won on time\"]\n[SetUp \"1\"]\n[FEN \"4k3/8/8/8/8/8/4P3/4K3 w - - 0 1\"]\n\n1. e3 Kd7 2. Ke2 Ke6 3. Kf3 Kf5 4. Kg3 Kg5 5. Kh3 Kh5 0-1";
    const PGN_ITALIAN: &str = "[White \"Me\"]\n[Black \"Them\"]\n[Result \"1-0\"]\n[TimeControl \"600\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. c3 Nf6 5. d4 exd4 6. cxd4 Bb4+ 7. Nc3 Nxe4 8. O-O Bxc3 9. d5 1-0";
    const PGN_PLAIN: &str = "[White \"Me\"]\n[Black \"Them\"]\n[Result \"1-0\"]\n\n1. a3 a6 2. b3 b6 3. a4 a5 4. h3 h6 5. h4 h5 1-0";

    fn db() -> Db {
        Db::open_in_memory().expect("in-memory db")
    }

    fn profile(db: &Db, name: &str) -> i64 {
        db.create_profile(name, "pawn").expect("profile")
    }

    fn imported(
        url: &str,
        player: Option<Color>,
        pgn: &str,
        result: &str,
        played_at: i64,
        time_class: TimeClass,
        opening: Option<&str>,
    ) -> ImportedGame {
        ImportedGame {
            external_id: url.rsplit('/').next().unwrap_or("x").to_string(),
            url: url.to_string(),
            white: "Me".into(),
            black: "Them".into(),
            white_elo: Some(1500),
            black_elo: Some(1500),
            result: result.into(),
            time_control: Some("600".into()),
            eco: None,
            opening: opening.map(str::to_string),
            played_at: Some(played_at),
            rated: true,
            time_class: Some(time_class),
            variant: None,
            pgn: pgn.to_string(),
            player,
        }
    }

    fn add_imported(
        db: &Db,
        profile_id: i64,
        account: i64,
        platform: Platform,
        game: &ImportedGame,
    ) -> i64 {
        match db
            .insert_imported_game(profile_id, account, platform, game)
            .expect("insert imported game")
        {
            InsertOutcome::Added(id) => id,
            other => panic!("unexpected insert outcome: {other:?}"),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add_local(
        db: &Db,
        profile_id: i64,
        white: &str,
        black: &str,
        pgn: &str,
        result: &str,
        played_at: i64,
        time_class: Option<&str>,
        player_colour: Option<&str>,
    ) -> i64 {
        let game = NewGame {
            white,
            black,
            white_elo: None,
            black_elo: None,
            result,
            time_control: Some("600"),
            eco: None,
            opening: None,
            played_at,
            pgn,
            time_class,
            player_colour,
        };
        db.save_game(profile_id, &game).expect("save local game")
    }

    struct MoveSpec {
        ply: usize,
        san: &'static str,
        classification: &'static str,
        win_loss: Option<f64>,
        accuracy: Option<f64>,
        themes: Option<&'static str>,
    }

    fn spec(
        ply: usize,
        san: &'static str,
        classification: &'static str,
        win_loss: Option<f64>,
        accuracy: Option<f64>,
        themes: Option<&'static str>,
    ) -> MoveSpec {
        MoveSpec {
            ply,
            san,
            classification,
            win_loss,
            accuracy,
            themes,
        }
    }

    fn save_review(
        db: &mut Db,
        profile_id: i64,
        game_id: i64,
        accuracy_white: f64,
        accuracy_black: f64,
        specs: &[MoveSpec],
    ) {
        let moves: Vec<ReviewMoveInput> = specs
            .iter()
            .map(|s| ReviewMoveInput {
                ply: s.ply,
                san: s.san,
                classification: s.classification,
                cp_before: None,
                cp_after: None,
                win_loss: s.win_loss,
                accuracy: s.accuracy,
                best_move: None,
                comment: None,
                themes: s.themes,
                alternatives: None,
            })
            .collect();
        let input = ReviewInput {
            engine_name: "Stockfish",
            engine_version: "17",
            nnue: None,
            settings_hash: "test-settings",
            accuracy_white: Some(accuracy_white),
            accuracy_black: Some(accuracy_black),
            depth: Some(12),
            thresholds: None,
            accuracy_config: None,
            moves,
        };
        db.save_review(profile_id, game_id, &input)
            .expect("save review");
    }

    fn approx(actual: Option<f64>, expected: f64) {
        let value = actual.expect("missing value");
        assert!(
            (value - expected).abs() < 1e-9,
            "expected {expected}, got {value}"
        );
    }

    fn reviewed_move(
        ply: usize,
        san: &str,
        classification: &str,
        win_loss: f64,
        accuracy: f64,
        themes: Vec<Theme>,
    ) -> StoredReviewMove {
        StoredReviewMove {
            ply,
            san: san.to_string(),
            classification: Some(classification.to_string()),
            cp_before: None,
            cp_after: None,
            win_loss: Some(win_loss),
            accuracy: Some(accuracy),
            best_move: None,
            comment: None,
            themes,
            alternatives: Vec::new(),
        }
    }

    fn game_with_moves(id: i64, opening: &str, moves: Vec<StoredReviewMove>) -> AnalyticsGame {
        AnalyticsGame {
            id,
            source: GameSource::ChessCom,
            white: "Me".into(),
            black: "Them".into(),
            player_colour: Some(Color::White),
            result: "1-0".into(),
            time_control: Some("600".into()),
            time_class: Some(TimeClass::Rapid),
            opening: opening.into(),
            eco: None,
            played_at: Some(1000 + id),
            imported_at: 1,
            termination: None,
            rated: true,
            pgn: String::new(),
            review: Some(GameReview {
                id,
                accuracy_white: Some(80.0),
                accuracy_black: Some(80.0),
                depth: Some(12),
                created_at: 1,
                moves,
            }),
            replay: None,
        }
    }

    #[test]
    fn platform_filters_and_date_ranges_parse_and_match() {
        assert_eq!(GameSource::parse("chesscom"), GameSource::ChessCom);
        assert_eq!(GameSource::parse("Lichess"), GameSource::Lichess);
        assert_eq!(GameSource::parse("local"), GameSource::InApp);
        assert_eq!(GameSource::parse("anything else"), GameSource::InApp);

        for filter in PlatformFilter::ALL {
            assert_eq!(PlatformFilter::parse(filter.key()), Some(filter));
            assert!(!filter.label().is_empty());
        }
        assert_eq!(PlatformFilter::parse("nope"), None);
        assert!(PlatformFilter::Combined.matches(GameSource::ChessCom));
        assert!(PlatformFilter::Combined.matches(GameSource::Lichess));
        assert!(PlatformFilter::Combined.matches(GameSource::InApp));
        assert!(PlatformFilter::InApp.matches(GameSource::InApp));
        assert!(!PlatformFilter::InApp.matches(GameSource::Lichess));
        assert!(PlatformFilter::ChessCom.matches(GameSource::ChessCom));
        assert!(!PlatformFilter::ChessCom.matches(GameSource::InApp));
        assert!(PlatformFilter::Lichess.matches(GameSource::Lichess));

        let range = DateRange::new(Some(100), Some(200));
        assert!(!range.is_all());
        assert!(DateRange::all().is_all());
        assert!(range.contains(100));
        assert!(range.contains(150));
        assert!(range.contains(200));
        assert!(!range.contains(99));
        assert!(!range.contains(201));
        assert!(DateRange::new(None, Some(50)).contains(0));
        assert!(DateRange::new(Some(50), None).contains(i64::MAX));

        let mut counts = OutcomeCounts::default();
        counts.add(PlayerResult::Win);
        counts.add(PlayerResult::Draw);
        counts.add(PlayerResult::Unknown);
        assert_eq!(counts.games(), 3);
        assert_eq!(counts.decided(), 2);
        approx(counts.score_percent(), 75.0);
        assert_eq!(OutcomeCounts::default().score_percent(), None);
    }

    #[test]
    fn empty_profile_snapshot_reports_absent_data_without_guessing() {
        let db = db();
        let pid = profile(&db, "Empty");
        let data = db.load_analytics(pid).expect("load analytics");
        let snap = data.snapshot(PlatformFilter::Combined, DateRange::all());
        assert_eq!(snap.profile_id, pid);
        assert_eq!(snap.filter, PlatformFilter::Combined);
        assert_eq!(snap.range, DateRange::all());
        assert_eq!(snap.games_total, 0);
        assert_eq!(snap.outcomes.games(), 0);
        assert_eq!(snap.outcomes.score_percent(), None);
        assert_eq!(snap.white.outcomes.games(), 0);
        assert_eq!(snap.white.average_accuracy, None);
        assert_eq!(snap.black.outcomes.games(), 0);
        assert!(snap.by_time_class.is_empty());
        assert!(snap.openings.is_empty());
        assert!(snap.accuracy_trend.is_empty());
        assert!(snap.rating_series.is_empty());
        assert!(snap.repertoire_white.is_empty());
        assert!(snap.repertoire_black.is_empty());
        assert!(snap.weaknesses.mistake_classes.is_empty());
        assert!(snap.weaknesses.tactical_themes.is_empty());
        assert!(snap.weaknesses.positional_themes.is_empty());
        assert!(snap.weaknesses.endgame_types.is_empty());
        assert!(!snap.weaknesses.time_trouble.has_data());
        assert_eq!(snap.weaknesses.reviewed_games, 0);
        assert_eq!(snap.weaknesses.reviewed_problem_moves, 0);
        assert_eq!(snap.weaknesses.phase_accuracy.opening.moves, 0);
        assert_eq!(
            snap.weaknesses.phase_accuracy.opening.average_accuracy,
            None
        );
        assert!(snap.mistake_request.is_empty());
        assert_eq!(snap.mistake_request.profile_id, pid);
        assert_eq!(snap.games_without_review, 0);
        assert_eq!(snap.games_without_colour, 0);
    }

    #[test]
    fn snapshot_applies_platform_and_inclusive_date_filters_per_profile() {
        let db = db();
        let one = profile(&db, "One");
        let two = profile(&db, "Two");
        let account_one = db.link_account(one, Platform::ChessCom, "Me").unwrap();
        let account_one_li = db.link_account(one, Platform::Lichess, "Me").unwrap();
        let account_two = db.link_account(two, Platform::ChessCom, "Other").unwrap();

        let cc = imported(
            "https://www.chess.com/game/live/1",
            Some(Color::White),
            "[White \"Me\"]\n[Black \"Them\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0",
            "1-0",
            1000,
            TimeClass::Rapid,
            None,
        );
        add_imported(&db, one, account_one, Platform::ChessCom, &cc);
        let li = imported(
            "https://lichess.org/abc12345",
            Some(Color::Black),
            "[White \"Them\"]\n[Black \"Me\"]\n[Result \"1-0\"]\n\n1. d4 d5 2. c4 e6 1-0",
            "1-0",
            2000,
            TimeClass::Blitz,
            None,
        );
        add_imported(&db, one, account_one_li, Platform::Lichess, &li);
        add_local(
            &db,
            one,
            "Me",
            "Stockfish",
            "[White \"Me\"]\n[Black \"Stockfish\"]\n[Result \"1/2-1/2\"]\n\n1. c4 c5 2. Nc3 Nc6 1/2-1/2",
            "1/2-1/2",
            3000,
            Some("blitz"),
            Some("white"),
        );
        let other = imported(
            "https://www.chess.com/game/live/2",
            Some(Color::White),
            "[White \"Other\"]\n[Black \"Opp\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0",
            "1-0",
            1500,
            TimeClass::Rapid,
            None,
        );
        add_imported(&db, two, account_two, Platform::ChessCom, &other);

        let data_one = db.load_analytics(one).expect("load profile one");
        assert_eq!(data_one.games.len(), 3);
        assert_eq!(
            data_one
                .games
                .iter()
                .filter(|g| g.source == GameSource::InApp)
                .count(),
            1
        );
        let data_two = db.load_analytics(two).expect("load profile two");
        assert_eq!(data_two.games.len(), 1);
        assert_eq!(
            data_two
                .snapshot(PlatformFilter::Combined, DateRange::all())
                .games_total,
            1
        );

        let all = data_one.snapshot(PlatformFilter::Combined, DateRange::all());
        assert_eq!(all.games_total, 3);
        assert_eq!(all.outcomes.wins, 1);
        assert_eq!(all.outcomes.draws, 1);
        assert_eq!(all.outcomes.losses, 1);
        assert_eq!(all.outcomes.unknown, 0);
        approx(all.outcomes.score_percent(), 50.0);
        assert_eq!(all.white.outcomes.wins, 1);
        assert_eq!(all.white.outcomes.draws, 1);
        assert_eq!(all.black.outcomes.losses, 1);
        assert_eq!(all.white.accuracy_sample, 0);
        assert_eq!(all.accuracy_trend.len(), 0);
        assert!(all.mistake_request.is_empty());
        assert_eq!(
            all.by_time_class
                .iter()
                .map(|t| t.key.as_str())
                .collect::<Vec<_>>(),
            vec!["blitz", "rapid"]
        );
        assert_eq!(all.by_time_class[0].label, "Blitz");
        assert_eq!(all.by_time_class[0].outcomes.games(), 2);
        assert_eq!(all.by_time_class[1].outcomes.games(), 1);
        let opening_games: u32 = all.openings.iter().map(|o| o.outcomes.games()).sum();
        assert_eq!(opening_games, 3);
        assert_eq!(all.games_without_review, 3);
        assert_eq!(all.games_without_colour, 0);

        let chesscom = data_one.snapshot(PlatformFilter::ChessCom, DateRange::all());
        assert_eq!(chesscom.games_total, 1);
        assert_eq!(chesscom.outcomes.wins, 1);
        let lichess = data_one.snapshot(PlatformFilter::Lichess, DateRange::all());
        assert_eq!(lichess.games_total, 1);
        assert_eq!(lichess.outcomes.losses, 1);
        let in_app = data_one.snapshot(PlatformFilter::InApp, DateRange::all());
        assert_eq!(in_app.games_total, 1);
        assert_eq!(in_app.outcomes.draws, 1);

        let first_two = data_one.snapshot(
            PlatformFilter::Combined,
            DateRange::new(Some(1000), Some(2000)),
        );
        assert_eq!(first_two.games_total, 2);
        assert_eq!(first_two.outcomes.wins, 1);
        assert_eq!(first_two.outcomes.losses, 1);
        assert_eq!(first_two.outcomes.draws, 0);
        let last_two = data_one.snapshot(
            PlatformFilter::Combined,
            DateRange::new(Some(2000), Some(3000)),
        );
        assert_eq!(last_two.games_total, 2);
        assert_eq!(last_two.outcomes.losses, 1);
        assert_eq!(last_two.outcomes.draws, 1);
        approx(last_two.outcomes.score_percent(), 25.0);
        let single = data_one.snapshot(
            PlatformFilter::ChessCom,
            DateRange::new(Some(1000), Some(1000)),
        );
        assert_eq!(single.games_total, 1);
        let after = data_one.snapshot(PlatformFilter::Combined, DateRange::new(Some(1001), None));
        assert_eq!(after.games_total, 2);
        let before = data_one.snapshot(PlatformFilter::Combined, DateRange::new(None, Some(999)));
        assert_eq!(before.games_total, 0);
    }

    #[test]
    fn rating_series_stay_separate_by_platform_account_and_category() {
        let db = db();
        let pid = profile(&db, "Rated");
        let chess = db.link_account(pid, Platform::ChessCom, "Alice").unwrap();
        let lichess = db.link_account(pid, Platform::Lichess, "Alice").unwrap();
        db.record_ratings(
            pid,
            chess,
            &[("blitz".into(), 1500), ("rapid".into(), 1600)],
        )
        .unwrap();
        db.conn()
            .execute(
                "UPDATE account_ratings SET recorded_at = 100 WHERE account_id = ?1",
                rusqlite::params![chess],
            )
            .unwrap();
        db.record_ratings(pid, chess, &[("blitz".into(), 1550)])
            .unwrap();
        db.conn()
            .execute(
                "UPDATE account_ratings SET recorded_at = 300 WHERE account_id = ?1 AND recorded_at <> 100",
                rusqlite::params![chess],
            )
            .unwrap();
        db.record_ratings(pid, lichess, &[("blitz".into(), 1700)])
            .unwrap();
        db.conn()
            .execute(
                "UPDATE account_ratings SET recorded_at = 200 WHERE account_id = ?1",
                rusqlite::params![lichess],
            )
            .unwrap();

        let data = db.load_analytics(pid).unwrap();
        assert_eq!(data.ratings.len(), 4);

        let combined = data.snapshot(PlatformFilter::Combined, DateRange::all());
        assert_eq!(combined.rating_series.len(), 3);
        let labels: Vec<String> = combined
            .rating_series
            .iter()
            .map(RatingSeries::source_label)
            .collect();
        assert!(labels.contains(&"Chess.com (Alice) Blitz".to_string()));
        assert!(labels.contains(&"Chess.com (Alice) Rapid".to_string()));
        assert!(labels.contains(&"Lichess (Alice) Blitz".to_string()));

        let chess_blitz = combined
            .rating_series
            .iter()
            .find(|s| s.source == GameSource::ChessCom && s.category_key == "blitz")
            .expect("chess.com blitz series");
        assert_eq!(chess_blitz.username, "Alice");
        assert_eq!(chess_blitz.category_label, "Blitz");
        assert_eq!(
            chess_blitz.points,
            vec![
                RatingHistoryPoint {
                    at: 100,
                    rating: 1500
                },
                RatingHistoryPoint {
                    at: 300,
                    rating: 1550
                },
            ]
        );
        let lichess_blitz = combined
            .rating_series
            .iter()
            .find(|s| s.source == GameSource::Lichess)
            .expect("lichess series");
        assert_eq!(lichess_blitz.points.len(), 1);
        assert_eq!(lichess_blitz.points[0].rating, 1700);
        let chess_rapid = combined
            .rating_series
            .iter()
            .find(|s| s.category_key == "rapid")
            .expect("rapid series");
        assert_eq!(chess_rapid.points[0].rating, 1600);

        let chess_only = data.snapshot(PlatformFilter::ChessCom, DateRange::all());
        assert_eq!(chess_only.rating_series.len(), 2);
        assert!(
            chess_only
                .rating_series
                .iter()
                .all(|s| s.source == GameSource::ChessCom)
        );
        let lichess_only = data.snapshot(PlatformFilter::Lichess, DateRange::all());
        assert_eq!(lichess_only.rating_series.len(), 1);
        assert_eq!(lichess_only.rating_series[0].source, GameSource::Lichess);
        let local_only = data.snapshot(PlatformFilter::InApp, DateRange::all());
        assert!(local_only.rating_series.is_empty());

        let window = data.snapshot(
            PlatformFilter::Combined,
            DateRange::new(Some(100), Some(200)),
        );
        assert_eq!(window.rating_series.len(), 3);
        let chess_blitz_window = window
            .rating_series
            .iter()
            .find(|s| s.source == GameSource::ChessCom && s.category_key == "blitz")
            .expect("window chess.com blitz");
        assert_eq!(
            chess_blitz_window.points,
            vec![RatingHistoryPoint {
                at: 100,
                rating: 1500
            }]
        );
        let after = data.snapshot(PlatformFilter::Combined, DateRange::new(Some(201), None));
        assert_eq!(after.rating_series.len(), 1);
        assert_eq!(after.rating_series[0].source, GameSource::ChessCom);
        assert_eq!(after.rating_series[0].category_key, "blitz");
        assert_eq!(after.rating_series[0].points.len(), 1);
        assert_eq!(after.rating_series[0].points[0].rating, 1550);
    }

    #[test]
    fn reviewed_games_split_phases_and_build_weakness_sources() {
        let mut db = db();
        let pid = profile(&db, "Analyst");
        let account = db.link_account(pid, Platform::ChessCom, "Me").unwrap();
        let first = imported(
            "https://www.chess.com/game/live/10",
            Some(Color::White),
            PGN_REVIEWED,
            "1-0",
            1000,
            TimeClass::Rapid,
            Some("Test Opening"),
        );
        let id1 = add_imported(&db, pid, account, Platform::ChessCom, &first);
        let second = imported(
            "https://www.chess.com/game/live/11",
            None,
            PGN_ENDGAME,
            "0-1",
            2000,
            TimeClass::Blitz,
            Some("Test Endgame"),
        );
        let id2 = add_imported(&db, pid, account, Platform::ChessCom, &second);

        save_review(
            &mut db,
            pid,
            id1,
            75.0,
            95.0,
            &[
                spec(
                    0,
                    "a3",
                    "blunder",
                    Some(0.40),
                    Some(50.0),
                    Some("hanging_piece,weak_king"),
                ),
                spec(1, "a6", "best", Some(0.0), Some(99.0), None),
                spec(
                    2,
                    "b3",
                    "mistake",
                    Some(0.20),
                    Some(70.0),
                    Some("fork,time_trouble"),
                ),
                spec(3, "b6", "good", Some(0.0), Some(95.0), None),
                spec(4, "a4", "good", Some(0.0), Some(80.0), None),
                spec(5, "a5", "best", Some(0.0), Some(95.0), None),
                spec(
                    6,
                    "h3",
                    "inaccuracy",
                    Some(0.08),
                    Some(90.0),
                    Some("isolated_pawn"),
                ),
                spec(7, "h6", "good", Some(0.0), Some(95.0), None),
                spec(8, "h4", "best", Some(0.0), Some(85.0), None),
                spec(9, "h5", "best", Some(0.0), Some(90.0), None),
            ],
        );
        save_review(
            &mut db,
            pid,
            id2,
            80.0,
            95.0,
            &[
                spec(0, "e3", "good", Some(0.0), Some(60.0), None),
                spec(1, "Kd7", "best", Some(0.0), Some(95.0), None),
                spec(2, "Ke2", "good", Some(0.0), Some(70.0), None),
                spec(3, "Ke6", "best", Some(0.0), Some(95.0), None),
                spec(4, "Kf3", "good", Some(0.0), Some(80.0), None),
                spec(5, "Kf5", "best", Some(0.0), Some(95.0), None),
                spec(6, "Kg3", "good", Some(0.0), Some(90.0), None),
                spec(7, "Kg5", "best", Some(0.0), Some(95.0), None),
                spec(8, "Kh3", "best", Some(0.0), Some(100.0), None),
                spec(9, "Kh5", "best", Some(0.0), Some(95.0), None),
            ],
        );

        let data = db.load_analytics(pid).unwrap();
        assert_eq!(data.games.len(), 2);
        let loaded_one = data.games.iter().find(|g| g.id == id1).unwrap();
        assert_eq!(loaded_one.player_colour, Some(Color::White));
        assert_eq!(loaded_one.opening, "Test Opening");
        let replay_one = loaded_one.replay.as_ref().expect("replay one");
        assert_eq!(replay_one.plies, 10);
        assert_eq!(replay_one.sans[0], "a3");
        assert_eq!(replay_one.sans[9], "h5");
        assert_eq!(replay_one.theory_depth, 0);
        assert_eq!(replay_one.recognised_opening, None);
        assert_eq!(
            replay_one.theory_exit,
            Some(MovePosition {
                ply: 0,
                san: "a3".into()
            })
        );
        assert_eq!(replay_one.endgame_start, None);
        assert_eq!(replay_one.endgame_type, None);
        assert_eq!(
            replay_one.phases,
            vec![
                GamePhase::Opening,
                GamePhase::Opening,
                GamePhase::Opening,
                GamePhase::Opening,
                GamePhase::Opening,
                GamePhase::Opening,
                GamePhase::Opening,
                GamePhase::Opening,
                GamePhase::Middlegame,
                GamePhase::Middlegame,
            ]
        );

        let loaded_two = data.games.iter().find(|g| g.id == id2).unwrap();
        assert_eq!(loaded_two.player_colour, Some(Color::White));
        assert_eq!(loaded_two.opening, "Test Endgame");
        let replay_two = loaded_two.replay.as_ref().expect("replay two");
        assert_eq!(replay_two.plies, 10);
        assert_eq!(replay_two.sans[0], "e3");
        assert_eq!(replay_two.sans[8], "Kh3");
        assert_eq!(replay_two.endgame_start, Some(0));
        assert_eq!(replay_two.endgame_type, Some(EndgameType::Pawn));
        assert_eq!(
            replay_two.theory_exit,
            Some(MovePosition {
                ply: 0,
                san: "e3".into()
            })
        );
        assert_eq!(replay_two.phases[7], GamePhase::Opening);
        assert_eq!(replay_two.phases[8], GamePhase::Endgame);
        assert_eq!(replay_two.phases[9], GamePhase::Endgame);

        let snap = data.snapshot(PlatformFilter::Combined, DateRange::all());
        assert_eq!(snap.games_total, 2);
        assert_eq!(snap.weaknesses.reviewed_games, 2);
        assert_eq!(snap.weaknesses.reviewed_problem_moves, 3);
        assert_eq!(snap.weaknesses.games_without_review, 0);
        assert_eq!(snap.weaknesses.games_without_colour, 0);
        assert_eq!(snap.weaknesses.games_without_theme_data, 0);
        assert_eq!(snap.games_without_review, 0);
        assert_eq!(snap.games_without_colour, 0);

        approx(snap.white.average_accuracy, 77.5);
        assert_eq!(snap.white.accuracy_sample, 2);
        assert_eq!(snap.white.outcomes.wins, 1);
        assert_eq!(snap.white.outcomes.losses, 1);
        assert_eq!(snap.black.outcomes.games(), 0);

        let trend: Vec<(i64, f64, GameSource, &str)> = snap
            .accuracy_trend
            .iter()
            .map(|p| (p.game_id, p.accuracy, p.source, p.opening.as_str()))
            .collect();
        assert_eq!(
            trend,
            vec![
                (id1, 75.0, GameSource::ChessCom, "Test Opening"),
                (id2, 80.0, GameSource::ChessCom, "Test Endgame"),
            ]
        );

        let classes = &snap.weaknesses.mistake_classes;
        assert_eq!(
            classes.iter().map(|b| b.key.as_str()).collect::<Vec<_>>(),
            vec!["blunder", "mistake", "inaccuracy"]
        );
        assert_eq!(classes[0].label, "Blunder");
        assert_eq!(classes[0].count, 1);
        assert!((classes[0].total_win_loss - 0.40).abs() < 1e-9);
        assert_eq!(
            classes[0].sources,
            vec![SourceRef {
                game_id: id1,
                ply: 0,
                san: "a3".into(),
                opponent: "Them".into(),
                opening: "Test Opening".into(),
            }]
        );
        assert_eq!(classes[1].sources[0].ply, 2);
        assert_eq!(classes[1].sources[0].san, "b3");
        assert_eq!(classes[2].sources[0].ply, 6);
        assert_eq!(classes[2].sources[0].san, "h3");

        let tactical = &snap.weaknesses.tactical_themes;
        assert_eq!(
            tactical.iter().map(|b| b.key.as_str()).collect::<Vec<_>>(),
            vec!["hanging_piece", "fork"]
        );
        assert_eq!(tactical[0].count, 1);
        assert!((tactical[0].total_win_loss - 0.40).abs() < 1e-9);
        assert_eq!(tactical[0].sources[0].ply, 0);
        assert_eq!(tactical[1].sources[0].ply, 2);

        let positional = &snap.weaknesses.positional_themes;
        assert_eq!(
            positional
                .iter()
                .map(|b| b.key.as_str())
                .collect::<Vec<_>>(),
            vec!["weak_king", "isolated_pawn"]
        );
        assert_eq!(positional[0].sources[0].ply, 0);
        assert_eq!(positional[1].sources[0].ply, 6);

        let endgames = &snap.weaknesses.endgame_types;
        assert_eq!(endgames.len(), 1);
        assert_eq!(endgames[0].key, "pawn");
        assert_eq!(endgames[0].label, "Pawn");
        assert_eq!(endgames[0].count, 1);
        assert!((endgames[0].total_win_loss - 1.0).abs() < 1e-9);
        assert_eq!(
            endgames[0].sources,
            vec![SourceRef {
                game_id: id2,
                ply: 0,
                san: "e3".into(),
                opponent: "Them".into(),
                opening: "Test Endgame".into(),
            }]
        );

        let trouble = &snap.weaknesses.time_trouble;
        assert!(trouble.has_data());
        assert_eq!(trouble.timeout_games, 2);
        assert_eq!(trouble.timeout_losses, 1);
        assert_eq!(trouble.outcomes.wins, 1);
        assert_eq!(trouble.outcomes.losses, 1);
        approx(trouble.score_percent(), 50.0);
        assert_eq!(trouble.theme_moves, 1);
        assert!((trouble.theme_win_loss - 0.20).abs() < 1e-9);
        assert_eq!(trouble.sources.len(), 3);
        assert_eq!(trouble.sources[0].game_id, id2);
        assert_eq!(trouble.sources[0].ply, 9);
        assert_eq!(trouble.sources[0].san, "Kh5");
        assert_eq!(trouble.sources[1].game_id, id1);
        assert_eq!(trouble.sources[1].ply, 2);
        assert_eq!(trouble.sources[1].san, "b3");
        assert_eq!(trouble.sources[2].game_id, id1);
        assert_eq!(trouble.sources[2].ply, 9);
        assert_eq!(trouble.sources[2].san, "h5");

        let phases = &snap.weaknesses.phase_accuracy;
        let opening = phases.get(GamePhase::Opening);
        approx(opening.average_accuracy, 73.75);
        assert_eq!(opening.moves, 8);
        let middlegame = phases.get(GamePhase::Middlegame);
        approx(middlegame.average_accuracy, 85.0);
        assert_eq!(middlegame.moves, 1);
        let endgame = phases.get(GamePhase::Endgame);
        approx(endgame.average_accuracy, 100.0);
        assert_eq!(endgame.moves, 1);

        let request = &snap.mistake_request;
        assert_eq!(request.profile_id, pid);
        assert_eq!(request.filter, PlatformFilter::Combined);
        assert_eq!(request.range, DateRange::all());
        assert_eq!(request.len(), 3);
        assert_eq!(request.source_games(), 1);
        let plies: Vec<usize> = request.items.iter().map(|i| i.ply).collect();
        assert_eq!(plies, vec![0, 2, 6]);
        assert_eq!(request.items[0].san, "a3");
        assert_eq!(request.items[0].classification, "blunder");
        assert_eq!(request.items[0].classification_label, "Blunder");
        assert_eq!(request.items[0].theme, Some(Theme::HangingPiece));
        assert_eq!(
            request.items[0].theme_label.as_deref(),
            Some("Hanging piece")
        );
        assert!((request.items[0].win_loss - 0.40).abs() < 1e-9);
        assert_eq!(request.items[1].theme, Some(Theme::Fork));
        assert_eq!(request.items[2].theme, Some(Theme::IsolatedPawn));
        assert_eq!(
            request.theme_counts(),
            vec![
                (Theme::Fork, 1),
                (Theme::HangingPiece, 1),
                (Theme::IsolatedPawn, 1),
            ]
        );

        let opening_row = snap
            .openings
            .iter()
            .find(|o| o.opening == "Test Opening")
            .expect("opening row");
        assert_eq!(opening_row.outcomes.wins, 1);
        approx(opening_row.average_accuracy, 75.0);
        assert_eq!(opening_row.accuracy_sample, 1);
        let endgame_row = snap
            .openings
            .iter()
            .find(|o| o.opening == "Test Endgame")
            .expect("endgame opening row");
        assert_eq!(endgame_row.outcomes.losses, 1);
        approx(endgame_row.average_accuracy, 80.0);
    }

    #[test]
    fn missing_theme_data_is_counted_without_inventing_themes() {
        let mut db = db();
        let pid = profile(&db, "Legacy");
        let reviewed = add_local(
            &db,
            pid,
            "Me",
            "Stockfish",
            PGN_PLAIN,
            "1-0",
            1000,
            Some("blitz"),
            Some("white"),
        );
        save_review(
            &mut db,
            pid,
            reviewed,
            70.0,
            80.0,
            &[
                spec(0, "a3", "blunder", Some(0.25), Some(50.0), None),
                spec(1, "a6", "best", Some(0.0), Some(95.0), None),
            ],
        );
        let unknown = add_local(
            &db,
            pid,
            "Other",
            "Someone",
            "[White \"Other\"]\n[Black \"Someone\"]\n[Result \"1-0\"]\n\n1. a3 a6 1-0",
            "1-0",
            2000,
            None,
            None,
        );
        db.conn()
            .execute(
                "UPDATE games SET time_control = NULL WHERE id = ?1",
                rusqlite::params![unknown],
            )
            .unwrap();

        let data = db.load_analytics(pid).unwrap();
        let snap = data.snapshot(PlatformFilter::InApp, DateRange::all());
        assert_eq!(snap.games_total, 2);
        assert_eq!(snap.outcomes.wins, 1);
        assert_eq!(snap.outcomes.unknown, 1);
        assert_eq!(snap.outcomes.decided(), 1);
        approx(snap.outcomes.score_percent(), 100.0);
        assert_eq!(snap.weaknesses.reviewed_games, 1);
        assert_eq!(snap.weaknesses.reviewed_problem_moves, 1);
        assert_eq!(snap.weaknesses.games_without_review, 1);
        assert_eq!(snap.weaknesses.games_without_colour, 1);
        assert_eq!(snap.weaknesses.games_without_theme_data, 1);
        assert_eq!(snap.games_without_review, 1);
        assert_eq!(snap.games_without_colour, 1);

        let request = &snap.mistake_request;
        assert_eq!(request.len(), 1);
        assert_eq!(request.items[0].classification, "blunder");
        assert_eq!(request.items[0].theme, None);
        assert_eq!(request.items[0].theme_label, None);
        assert!(request.theme_counts().is_empty());
        assert!(snap.weaknesses.tactical_themes.is_empty());
        assert!(snap.weaknesses.positional_themes.is_empty());
        assert_eq!(snap.weaknesses.mistake_classes.len(), 1);
        assert_eq!(snap.weaknesses.mistake_classes[0].key, "blunder");
        assert_eq!(snap.weaknesses.mistake_classes[0].sources.len(), 1);

        assert_eq!(snap.by_time_class.len(), 2);
        assert_eq!(snap.by_time_class[0].key, "blitz");
        assert_eq!(snap.by_time_class[1].key, "unknown");
        assert_eq!(snap.by_time_class[1].label, "Unknown");
        assert_eq!(snap.by_time_class[1].outcomes.unknown, 1);

        let opening = snap.weaknesses.phase_accuracy.opening;
        approx(opening.average_accuracy, 50.0);
        assert_eq!(opening.moves, 1);
    }

    #[test]
    fn mistake_request_orders_by_win_loss_caps_and_summarises() {
        let mut moves = Vec::new();
        for i in 0..31 {
            let theme = if i % 2 == 0 {
                Theme::Fork
            } else {
                Theme::HangingPiece
            };
            moves.push(reviewed_move(
                2 * i,
                &format!("m{i}"),
                "blunder",
                (i as f64 + 1.0) * 0.01,
                50.0,
                vec![theme],
            ));
        }
        let data = AnalyticsData {
            profile_id: 9,
            games: vec![
                game_with_moves(1, "Opening A", moves),
                game_with_moves(
                    2,
                    "Opening B",
                    vec![reviewed_move(
                        2,
                        "Bb5",
                        "mistake",
                        0.99,
                        20.0,
                        vec![Theme::Fork],
                    )],
                ),
            ],
            ratings: Vec::new(),
        };
        let snap = data.snapshot(PlatformFilter::Combined, DateRange::all());
        assert_eq!(MISTAKE_PRACTICE_LIMIT, 30);
        let request = &snap.mistake_request;
        assert_eq!(request.profile_id, 9);
        assert_eq!(request.len(), 30);
        assert_eq!(request.source_games(), 2);
        assert_eq!(request.items.len(), 30);

        let first = &request.items[0];
        assert_eq!(first.game_id, 2);
        assert_eq!(first.ply, 2);
        assert_eq!(first.san, "Bb5");
        assert_eq!(first.classification, "mistake");
        assert_eq!(first.classification_label, "Mistake");
        assert!((first.win_loss - 0.99).abs() < 1e-9);
        assert_eq!(first.theme, Some(Theme::Fork));
        assert_eq!(first.theme_label.as_deref(), Some("Fork"));

        for pair in request.items.windows(2) {
            assert!(pair[0].win_loss >= pair[1].win_loss);
        }
        let last = request.items.last().expect("last item");
        assert_eq!(last.game_id, 1);
        assert_eq!(last.ply, 4);
        assert_eq!(last.san, "m2");
        assert!((last.win_loss - 0.03).abs() < 1e-9);

        assert_eq!(
            request.theme_counts(),
            vec![(Theme::Fork, 16), (Theme::HangingPiece, 14)]
        );
        assert_eq!(snap.weaknesses.mistake_classes[0].key, "blunder");
        assert_eq!(snap.weaknesses.mistake_classes[0].count, 31);
        assert_eq!(snap.weaknesses.mistake_classes[1].key, "mistake");
        assert_eq!(snap.weaknesses.mistake_classes[1].count, 1);
    }

    #[test]
    fn repertoire_metrics_for_both_colours_use_recorded_reviews() {
        let mut db = db();
        let pid = profile(&db, "Repertoire");
        let account = db.link_account(pid, Platform::ChessCom, "Me").unwrap();
        let white_game = imported(
            "https://www.chess.com/game/live/20",
            Some(Color::White),
            PGN_ITALIAN,
            "1-0",
            1000,
            TimeClass::Rapid,
            None,
        );
        let white_id = add_imported(&db, pid, account, Platform::ChessCom, &white_game);
        let black_pgn = PGN_ITALIAN.replace("1-0", "0-1");
        let black_game = imported(
            "https://www.chess.com/game/live/21",
            Some(Color::Black),
            &black_pgn,
            "0-1",
            2000,
            TimeClass::Blitz,
            None,
        );
        let black_id = add_imported(&db, pid, account, Platform::ChessCom, &black_game);

        save_review(
            &mut db,
            pid,
            white_id,
            80.0,
            85.0,
            &[
                spec(0, "e4", "best", Some(0.0), Some(95.0), None),
                spec(2, "Nf3", "good", Some(0.0), Some(90.0), None),
                spec(4, "Bc4", "good", Some(0.0), Some(88.0), None),
                spec(6, "c3", "mistake", Some(0.20), Some(60.0), None),
                spec(8, "d4", "blunder", Some(0.35), Some(40.0), None),
                spec(10, "cxd4", "good", Some(0.0), Some(85.0), None),
                spec(12, "Nc3", "good", Some(0.0), Some(85.0), None),
                spec(14, "O-O", "good", Some(0.0), Some(82.0), None),
                spec(16, "d5", "good", Some(0.0), Some(80.0), None),
            ],
        );
        save_review(
            &mut db,
            pid,
            black_id,
            82.0,
            90.0,
            &[
                spec(1, "e5", "best", Some(0.0), Some(95.0), None),
                spec(3, "Nc6", "best", Some(0.0), Some(95.0), None),
                spec(5, "Bc5", "best", Some(0.0), Some(95.0), None),
                spec(7, "Nf6", "mistake", Some(0.15), Some(65.0), None),
                spec(9, "exd4", "good", Some(0.0), Some(85.0), None),
                spec(11, "Bb4+", "good", Some(0.0), Some(85.0), None),
                spec(13, "Nxe4", "good", Some(0.0), Some(85.0), None),
                spec(15, "Bxc3", "good", Some(0.0), Some(80.0), None),
            ],
        );

        let data = db.load_analytics(pid).unwrap();
        let white_loaded = data.games.iter().find(|g| g.id == white_id).unwrap();
        let white_replay = white_loaded.replay.as_ref().unwrap();
        assert_eq!(
            white_replay.recognised_opening.as_deref(),
            Some("Giuoco Piano")
        );
        assert_eq!(white_replay.theory_depth, 6);
        assert_eq!(white_replay.endgame_type, None);
        assert_eq!(white_loaded.opening, "Giuoco Piano");

        let snap = data.snapshot(PlatformFilter::Combined, DateRange::all());
        assert_eq!(snap.repertoire_white.len(), 1);
        assert_eq!(snap.repertoire_black.len(), 1);
        let white_line = &snap.repertoire_white[0];
        assert_eq!(white_line.opening, "Giuoco Piano");
        assert_eq!(white_line.outcomes.wins, 1);
        assert_eq!(white_line.outcomes.games(), 1);
        approx(white_line.average_accuracy, 80.0);
        assert_eq!(white_line.accuracy_sample, 1);
        assert_eq!(white_line.theory_exit_games, 1);
        assert_eq!(
            white_line.first_theory_exit,
            Some(MoveRef {
                game_id: white_id,
                ply: 6,
                san: "c3".into()
            })
        );
        assert_eq!(
            white_line.first_evaluation_fall,
            Some(MoveRef {
                game_id: white_id,
                ply: 6,
                san: "c3".into()
            })
        );
        assert_eq!(white_line.reviewed_games, 1);

        let black_line = &snap.repertoire_black[0];
        assert_eq!(black_line.opening, "Giuoco Piano");
        assert_eq!(black_line.outcomes.wins, 1);
        assert_eq!(black_line.outcomes.games(), 1);
        approx(black_line.average_accuracy, 90.0);
        assert_eq!(black_line.accuracy_sample, 1);
        assert_eq!(black_line.theory_exit_games, 1);
        assert_eq!(
            black_line.first_theory_exit,
            Some(MoveRef {
                game_id: black_id,
                ply: 7,
                san: "Nf6".into()
            })
        );
        assert_eq!(
            black_line.first_evaluation_fall,
            Some(MoveRef {
                game_id: black_id,
                ply: 7,
                san: "Nf6".into()
            })
        );
        assert_eq!(black_line.reviewed_games, 1);

        assert_eq!(snap.openings.len(), 1);
        assert_eq!(snap.openings[0].opening, "Giuoco Piano");
        assert_eq!(snap.openings[0].outcomes.games(), 2);
        assert_eq!(snap.openings[0].outcomes.wins, 2);
        approx(snap.openings[0].average_accuracy, 85.0);
        assert_eq!(snap.openings[0].accuracy_sample, 2);

        let trend: Vec<(i64, f64)> = snap
            .accuracy_trend
            .iter()
            .map(|p| (p.game_id, p.accuracy))
            .collect();
        assert_eq!(trend, vec![(white_id, 80.0), (black_id, 90.0)]);

        let only_white = data.snapshot(
            PlatformFilter::ChessCom,
            DateRange::new(Some(1000), Some(1000)),
        );
        assert_eq!(only_white.repertoire_white.len(), 1);
        assert!(only_white.repertoire_black.is_empty());
        assert_eq!(only_white.openings.len(), 1);
        assert_eq!(only_white.openings[0].outcomes.games(), 1);
    }
}
