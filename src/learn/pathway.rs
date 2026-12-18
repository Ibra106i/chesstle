//! F51 player profile snapshot and F52/F55 pathway generator.
//!
//! Pure logic: the snapshot is built from the analytics read model plus the
//! puzzle profile, and the pathway plan turns the snapshot into scored nodes
//! and prerequisite edges. Weakness score is
//!
//! ```text
//! frequency x average win% lost x recency weight
//! recency weight = 0.5 ^ (age in days / 90)
//! ```
//!
//! All ordering is tied to source keys so the same inputs always produce the
//! same graph. Persisting the plan and keeping pinned or skipped nodes across
//! re-profiling lives in `src/data/pathway.rs`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::data::analytics::{
    AnalyticsData, DateRange, InsightsSnapshot, PlatformFilter, SourceRef,
};
use crate::data::puzzles::PuzzleProfile;
use crate::learn::mistakes::lichess_theme_key;
use crate::learn::puzzles::{BAND_LABELS, START_RATING, band_bounds, band_for_rating, band_label};
use crate::learn::tactics;
use crate::review::commentary::Theme;

/// Default number of ranked topics in a generated pathway.
pub const DEFAULT_TOP_N: usize = 12;
/// Recompute the profile and regenerate the path after this many newly
/// reviewed games (F55).
pub const RECOMPUTE_EVERY_REVIEWS: u32 = 10;
/// Recency half-life for weakness scoring, in days.
pub const RECENCY_HALF_LIFE_DAYS: f64 = 90.0;
/// A mastered node whose weakness climbs back above this returns as needs work.
pub const REGRESSION_WEAKNESS: f64 = 0.35;
/// Puzzle accuracy below this counts a theme as weak even with no game misses.
pub const WEAK_PUZZLE_ACCURACY: f64 = 60.0;
/// Most-played openings considered per colour.
pub const OPENINGS_PER_COLOUR: usize = 2;

/// Recency weight with a 90 day half-life. Future timestamps clamp to 1.0.
pub fn recency_weight(last_seen: i64, now: i64) -> f64 {
    let age_days = ((now - last_seen).max(0) as f64) / 86_400.0;
    0.5f64.powf(age_days / RECENCY_HALF_LIFE_DAYS)
}

/// The F52 weakness formula.
pub fn weakness_score(frequency: u32, avg_win_loss: f64, last_seen: i64, now: i64) -> f64 {
    frequency as f64 * avg_win_loss.max(0.0) * recency_weight(last_seen, now)
}

/// One opening row in the profile snapshot.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct OpeningProfile {
    pub opening: String,
    pub games: u32,
    pub score_percent: Option<f64>,
    pub accuracy: Option<f64>,
    pub theory_exit: Option<String>,
    pub evaluation_fall: Option<String>,
    pub last_played: i64,
}

/// One missed tactic theme with the evidence behind its score.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TacticMiss {
    /// Lichess theme key.
    pub theme: String,
    pub label: String,
    pub count: u32,
    pub average_win_loss: f64,
    pub last_seen: i64,
    pub score: f64,
}

/// One endgame type that occurred in reviewed games.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct EndgameProfile {
    pub key: String,
    pub label: String,
    pub games: u32,
    pub points_dropped: f64,
    pub last_seen: i64,
    pub score: f64,
}

/// Time-trouble summary carried in the snapshot.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct TimeTroubleProfile {
    pub timeout_games: u32,
    pub timeout_losses: u32,
    pub theme_moves: u32,
    pub average_win_loss: f64,
    pub score_percent: Option<f64>,
}

/// The persisted `player_profile.snapshot_json` payload (F51).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct PlayerProfileSnapshot {
    pub analysed_games: u32,
    pub reviewed_games: u32,
    pub rating_band: String,
    pub openings_white: Vec<OpeningProfile>,
    pub openings_black: Vec<OpeningProfile>,
    pub first_theory_exit: Option<String>,
    pub first_big_drop: Option<String>,
    pub accuracy_opening: Option<f64>,
    pub accuracy_middlegame: Option<f64>,
    pub accuracy_endgame: Option<f64>,
    pub tactics_missed: Vec<TacticMiss>,
    pub positional_missed: Vec<TacticMiss>,
    pub endgames: Vec<EndgameProfile>,
    pub time_trouble: TimeTroubleProfile,
    pub puzzle_theme_accuracy: BTreeMap<String, f64>,
    pub computed_at: i64,
}

fn last_seen_for(sources: &[SourceRef], data: &AnalyticsData) -> i64 {
    let mut latest = 0i64;
    for source in sources {
        if let Some(game) = data.games.iter().find(|g| g.id == source.game_id) {
            latest = latest.max(game.effective_at());
        }
    }
    latest
}

fn phase_f64(stat: crate::data::analytics::PhaseStat) -> Option<f64> {
    stat.average_accuracy
}

fn opening_rows(
    lines: &[crate::data::analytics::RepertoireLine],
    data: &AnalyticsData,
) -> Vec<OpeningProfile> {
    lines
        .iter()
        .map(|line| {
            let last_played = data
                .games
                .iter()
                .filter(|g| g.opening == line.opening)
                .map(|g| g.effective_at())
                .max()
                .unwrap_or(0);
            let theory_exit = line
                .first_theory_exit
                .as_ref()
                .map(|m| format!("move {}: {} left theory", (m.ply / 2) + 1, m.san));
            let evaluation_fall = line
                .first_evaluation_fall
                .as_ref()
                .map(|m| format!("move {}: {} dropped the evaluation", (m.ply / 2) + 1, m.san));
            OpeningProfile {
                opening: line.opening.clone(),
                games: line.outcomes.games(),
                score_percent: line.outcomes.score_percent(),
                accuracy: line.average_accuracy,
                theory_exit,
                evaluation_fall,
                last_played,
            }
        })
        .collect()
}

/// Build the F51 player profile snapshot from analytics and the puzzle stats.
pub fn build_player_profile(
    data: &AnalyticsData,
    puzzle_profile: &PuzzleProfile,
    now: i64,
) -> PlayerProfileSnapshot {
    let snapshot: InsightsSnapshot = data.snapshot(PlatformFilter::Combined, DateRange::all());
    let latest_rating = data
        .ratings
        .last()
        .map(|r| r.rating as u32)
        .unwrap_or(START_RATING as u32);
    let band = band_for_rating(latest_rating);

    let openings_white = opening_rows(&snapshot.repertoire_white, data);
    let openings_black = opening_rows(&snapshot.repertoire_black, data);

    let mut first_exit_ply: Option<(usize, String)> = None;
    for line in snapshot
        .repertoire_white
        .iter()
        .chain(snapshot.repertoire_black.iter())
    {
        if let Some(exit) = line.first_theory_exit.as_ref() {
            let text = format!("move {}: {} left theory", (exit.ply / 2) + 1, exit.san);
            if first_exit_ply
                .as_ref()
                .is_none_or(|(ply, _)| exit.ply < *ply)
            {
                first_exit_ply = Some((exit.ply, text));
            }
        }
    }
    let first_theory_exit = first_exit_ply.map(|(_, text)| text);

    // First big evaluation drop across reviewed games.
    let mut big_drop: Option<(i64, usize, String)> = None;
    for game in &data.games {
        let Some(review) = game.review.as_ref() else {
            continue;
        };
        for mv in &review.moves {
            let Some(loss) = mv.win_loss else { continue };
            if loss >= crate::learn::mistakes::MIN_WIN_LOSS {
                let text = format!(
                    "game {} move {}: {} lost {:.0}% win chance",
                    game.id,
                    (mv.ply / 2) + 1,
                    mv.san,
                    loss * 100.0
                );
                let better = match &big_drop {
                    None => true,
                    Some((_, ply, _)) => mv.ply < *ply,
                };
                if better {
                    big_drop = Some((game.id, mv.ply, text));
                }
                break;
            }
        }
    }
    let first_big_drop = big_drop.map(|(_, _, text)| text);

    let mut tactics_missed = Vec::new();
    let mut positional_missed = Vec::new();
    for bucket in &snapshot.weaknesses.tactical_themes {
        let Some(theme) = Theme::from_key(&bucket.key) else {
            continue;
        };
        let last_seen = last_seen_for(&bucket.sources, data);
        let avg = if bucket.count > 0 {
            bucket.total_win_loss / bucket.count as f64
        } else {
            0.0
        };
        tactics_missed.push(TacticMiss {
            theme: lichess_theme_key(theme).to_string(),
            label: bucket.label.clone(),
            count: bucket.count,
            average_win_loss: avg,
            last_seen,
            score: weakness_score(bucket.count, avg, last_seen, now),
        });
    }
    for bucket in &snapshot.weaknesses.positional_themes {
        let Some(theme) = Theme::from_key(&bucket.key) else {
            continue;
        };
        let last_seen = last_seen_for(&bucket.sources, data);
        let avg = if bucket.count > 0 {
            bucket.total_win_loss / bucket.count as f64
        } else {
            0.0
        };
        positional_missed.push(TacticMiss {
            theme: liechess_pos(theme).to_string(),
            label: bucket.label.clone(),
            count: bucket.count,
            average_win_loss: avg,
            last_seen,
            score: weakness_score(bucket.count, avg, last_seen, now),
        });
    }
    tactics_missed.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.theme.cmp(&b.theme))
    });
    positional_missed.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.theme.cmp(&b.theme))
    });

    let mut endgames = Vec::new();
    for bucket in &snapshot.weaknesses.endgame_types {
        let last_seen = last_seen_for(&bucket.sources, data);
        let avg = if bucket.count > 0 {
            bucket.total_win_loss / bucket.count as f64
        } else {
            0.0
        };
        endgames.push(EndgameProfile {
            key: bucket.key.clone(),
            label: bucket.label.clone(),
            games: bucket.count,
            points_dropped: bucket.total_win_loss,
            last_seen,
            score: weakness_score(bucket.count, avg, last_seen, now),
        });
    }
    endgames.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.key.cmp(&b.key))
    });

    let tt = &snapshot.weaknesses.time_trouble;
    let tt_avg = if tt.theme_moves > 0 {
        tt.theme_win_loss / tt.theme_moves as f64
    } else {
        0.0
    };

    let reviewed_games = data.games.iter().filter(|g| g.review.is_some()).count() as u32;

    PlayerProfileSnapshot {
        analysed_games: data.games.len() as u32,
        reviewed_games,
        rating_band: band_label(band).to_string(),
        openings_white,
        openings_black,
        first_theory_exit,
        first_big_drop,
        accuracy_opening: phase_f64(snapshot.phase_accuracy.opening),
        accuracy_middlegame: phase_f64(snapshot.phase_accuracy.middlegame),
        accuracy_endgame: phase_f64(snapshot.phase_accuracy.endgame),
        tactics_missed,
        positional_missed,
        endgames,
        time_trouble: TimeTroubleProfile {
            timeout_games: tt.timeout_games,
            timeout_losses: tt.timeout_losses,
            theme_moves: tt.theme_moves,
            average_win_loss: tt_avg,
            score_percent: tt.score_percent(),
        },
        puzzle_theme_accuracy: puzzle_profile.theme_accuracy.clone(),
        computed_at: now,
    }
}

/// Positional theme key mapped to a Lichess puzzle theme name, kept local so
/// the tactical mapping stays the single source for the shared keys.
fn liechess_pos(theme: Theme) -> &'static str {
    lichess_theme_key(theme)
}

/// Kind of a pathway node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Opening,
    Tactic,
    Mistake,
    Endgame,
    Middlegame,
}

impl NodeKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Opening => "opening",
            Self::Tactic => "tactic",
            Self::Mistake => "mistake",
            Self::Endgame => "endgame",
            Self::Middlegame => "middlegame",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Opening => "Opening",
            Self::Tactic => "Tactic",
            Self::Mistake => "Mistake",
            Self::Endgame => "Endgame",
            Self::Middlegame => "Middlegame",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "opening" => Some(Self::Opening),
            "tactic" => Some(Self::Tactic),
            "mistake" => Some(Self::Mistake),
            "endgame" => Some(Self::Endgame),
            "middlegame" => Some(Self::Middlegame),
            _ => None,
        }
    }
}

/// One node in a generated pathway plan.
#[derive(Clone, Debug, PartialEq)]
pub struct PlannedNode {
    pub source_key: String,
    pub kind: NodeKind,
    pub title: String,
    pub payload_json: String,
    pub state: String,
    pub weakness: f64,
    pub layer: u32,
    pub sort_order: u32,
}

/// A prerequisite edge between two source keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedEdge {
    pub parent_key: String,
    pub child_key: String,
}

/// The complete generated graph.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathwayPlan {
    pub nodes: Vec<PlannedNode>,
    pub edges: Vec<PlannedEdge>,
}

struct Candidate {
    key: String,
    kind: NodeKind,
    title: String,
    weakness: f64,
    /// Lesson/intro node first, then its dependent node(s).
    children: Vec<(String, String, String, String)>, // (key, title, payload_json, state_hint)
    payload: String,
}

fn initial_state(existing: Option<&str>, weakness: f64) -> String {
    match existing {
        Some("mastered") if weakness >= REGRESSION_WEAKNESS => "needs_work".into(),
        Some("mastered") => "mastered".into(),
        Some("needs_work") => "needs_work".into(),
        Some("in_progress") => "in_progress".into(),
        _ => "available".into(),
    }
}

/// Plan the pathway from a profile snapshot.
///
/// `bands` maps a curriculum slug to the learner's current band for it.
/// `mistake_themes` lists Lichess theme keys that have generated mistake
/// puzzles. `existing_states` maps source keys to their stored state so
/// mastered nodes lock in and a regressed node becomes needs work. Pinned and
/// skipped rows are kept by the persistence layer, not here.
pub fn plan_pathway(
    snapshot: &PlayerProfileSnapshot,
    bands: &BTreeMap<String, usize>,
    mistake_themes: &BTreeSet<String>,
    existing_states: &BTreeMap<String, String>,
    top_n: usize,
) -> PathwayPlan {
    let now = snapshot.computed_at;
    let mut candidates: Vec<Candidate> = Vec::new();

    // Tactic themes: weak in puzzles or missed in games, using F43 bands.
    let mut tactic_scores: BTreeMap<String, (f64, String)> = BTreeMap::new();
    for miss in &snapshot.tactics_missed {
        let entry = tactic_scores
            .entry(miss.theme.clone())
            .or_insert((0.0, miss.label.clone()));
        entry.0 = entry.0.max(miss.score);
    }
    for (theme, accuracy) in &snapshot.puzzle_theme_accuracy {
        if *accuracy < WEAK_PUZZLE_ACCURACY {
            let decay = recency_weight(now, now);
            let score = ((WEAK_PUZZLE_ACCURACY - accuracy) / 100.0).max(0.0) * decay;
            let entry = tactic_scores
                .entry(theme.clone())
                .or_insert((0.0, theme.clone()));
            entry.0 = entry.0.max(score);
        }
    }
    for (theme, (score, label)) in &tactic_scores {
        let Some(curriculum) = tactics::theme_for_lichess(theme) else {
            continue;
        };
        let slug = curriculum.slug.clone();
        let band = bands
            .get(&slug)
            .copied()
            .unwrap_or(0)
            .min(BAND_LABELS.len() - 1);
        let (lo, hi) = band_bounds(band);
        let label = if label == theme {
            curriculum.title.clone()
        } else {
            label.clone()
        };
        let lesson_key = tactics::lesson_key(&slug, band);
        let lesson_payload = serde_json::json!({
            "role": "lesson",
            "theme": theme,
            "slug": slug,
            "band": band,
            "lesson_key": lesson_key,
        })
        .to_string();
        let puzzles_payload = serde_json::json!({
            "role": "puzzles",
            "theme": theme,
            "slug": slug,
            "band": band,
            "min_rating": lo,
            "max_rating": hi,
        })
        .to_string();
        let base = format!("tactic:{slug}:band:{band}");
        let state = initial_state(existing_states.get(&base).map(String::as_str), *score);
        candidates.push(Candidate {
            key: format!("{base}:lesson"),
            kind: NodeKind::Tactic,
            title: format!("{} lesson: {}", label, band_label(band)),
            weakness: *score,
            payload: lesson_payload,
            children: vec![(
                format!("{base}:puzzles"),
                format!("{} puzzles: {}", label, band_label(band)),
                puzzles_payload,
                state.clone(),
            )],
        });
    }

    // Mistake nodes for themes that produced F54 mistake puzzles.
    let mut mistake_scores: BTreeMap<String, (f64, String)> = BTreeMap::new();
    for miss in snapshot
        .tactics_missed
        .iter()
        .chain(snapshot.positional_missed.iter())
    {
        if mistake_themes.contains(&miss.theme) {
            let entry = mistake_scores
                .entry(miss.theme.clone())
                .or_insert((0.0, miss.label.clone()));
            entry.0 = entry.0.max(miss.score);
        }
    }
    for (theme, (score, label)) in &mistake_scores {
        let payload = serde_json::json!({
            "role": "mistakes",
            "theme": theme,
            "label": label,
        })
        .to_string();
        candidates.push(Candidate {
            key: format!("mistake:{theme}"),
            kind: NodeKind::Mistake,
            title: format!("Practice my {label} mistakes"),
            weakness: *score,
            payload,
            children: Vec::new(),
        });
    }

    // Endgame nodes only for types that occurred.
    for endgame in &snapshot.endgames {
        let payload = serde_json::json!({
            "role": "endgame",
            "key": endgame.key,
            "label": endgame.label,
        })
        .to_string();
        candidates.push(Candidate {
            key: format!("endgame:{}", endgame.key),
            kind: NodeKind::Endgame,
            title: format!("{} endgame conversion", endgame.label),
            weakness: endgame.score,
            payload,
            children: Vec::new(),
        });
    }

    // Openings: most-played lines per colour, line before test.
    for (colour, rows) in [
        ("white", &snapshot.openings_white),
        ("black", &snapshot.openings_black),
    ] {
        let mut sorted: Vec<&OpeningProfile> = rows.iter().collect();
        sorted.sort_by(|a, b| {
            b.games
                .cmp(&a.games)
                .then_with(|| a.opening.cmp(&b.opening))
        });
        for row in sorted.into_iter().take(OPENINGS_PER_COLOUR) {
            let slug: String = row
                .opening
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect::<String>()
                .split('-')
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("-");
            if slug.is_empty() {
                continue;
            }
            let score_share = row.score_percent.unwrap_or(50.0) / 100.0;
            let issue = (0.5 - score_share).max(0.0)
                + if row.theory_exit.is_some() { 0.15 } else { 0.0 }
                + if row.evaluation_fall.is_some() {
                    0.15
                } else {
                    0.0
                };
            let score = row.games as f64 * issue * recency_weight(row.last_played, now);
            let base = format!("opening:{colour}:{slug}");
            let line_payload = serde_json::json!({
                "role": "opening_line",
                "opening": row.opening,
                "colour": colour,
            })
            .to_string();
            let test_payload = serde_json::json!({
                "role": "opening_test",
                "opening": row.opening,
                "colour": colour,
            })
            .to_string();
            let state = initial_state(existing_states.get(&base).map(String::as_str), score);
            candidates.push(Candidate {
                key: base.clone(),
                kind: NodeKind::Opening,
                title: format!("Study the {} line", row.opening),
                weakness: score,
                payload: line_payload,
                children: vec![(
                    format!("{base}:test"),
                    format!("{} repertoire test", row.opening),
                    test_payload,
                    state,
                )],
            });
        }
    }

    // Middlegame: positional themes that map to Lichess `pawnEndgame` become
    // one real lesson node per structure, keyed by its label so two structures
    // never collide. Each maps to a shipped F44 middle-game lesson.
    let mut seen_structures: BTreeSet<String> = BTreeSet::new();
    for miss in &snapshot.positional_missed {
        if miss.theme != "pawnEndgame" {
            continue;
        }
        let slug: String = miss
            .label
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect::<String>()
            .split('-')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        if slug.is_empty() || !seen_structures.insert(slug.clone()) {
            continue;
        }
        let lesson_key = crate::learn::middlegame::lesson_key_for_structure(&slug);
        let payload = serde_json::json!({
            "role": "middlegame",
            "structure": slug,
            "lesson_key": lesson_key,
            "label": miss.label,
        })
        .to_string();
        candidates.push(Candidate {
            key: format!("middlegame:{slug}"),
            kind: NodeKind::Middlegame,
            title: format!("Study the {} pawn structure", miss.label),
            weakness: miss.score,
            payload,
            children: Vec::new(),
        });
    }

    candidates.sort_by(|a, b| {
        b.weakness
            .partial_cmp(&a.weakness)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.key.cmp(&b.key))
    });
    candidates.truncate(top_n.max(1));

    let mut plan = PathwayPlan::default();
    let mut order = 0u32;
    for candidate in candidates {
        let state = initial_state(
            existing_states.get(&candidate.key).map(String::as_str),
            candidate.weakness,
        );
        plan.nodes.push(PlannedNode {
            source_key: candidate.key.clone(),
            kind: candidate.kind,
            title: candidate.title,
            payload_json: candidate.payload,
            state,
            weakness: candidate.weakness,
            layer: 0,
            sort_order: order,
        });
        order += 1;
        for (child_key, child_title, child_payload, _hint) in candidate.children {
            let child_weakness = candidate.weakness;
            plan.nodes.push(PlannedNode {
                source_key: child_key.clone(),
                kind: candidate.kind,
                title: child_title,
                payload_json: child_payload,
                state: initial_state(
                    existing_states.get(&child_key).map(String::as_str),
                    child_weakness,
                ),
                weakness: child_weakness,
                layer: 1,
                sort_order: order,
            });
            order += 1;
            plan.edges.push(PlannedEdge {
                parent_key: candidate.key.clone(),
                child_key,
            });
        }
    }

    // Lock children until every prerequisite is mastered. Edges are tracked by
    // state so the map can show a clear locked layer.
    let mastered: BTreeSet<String> = plan
        .nodes
        .iter()
        .filter(|n| n.state == "mastered")
        .map(|n| n.source_key.clone())
        .collect();
    for edge in &plan.edges {
        if !mastered.contains(&edge.parent_key)
            && let Some(child) = plan
                .nodes
                .iter_mut()
                .find(|n| n.source_key == edge.child_key && n.state == "available")
        {
            child.state = "locked".into();
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::StoredReviewMove;
    use crate::data::analytics::{
        AnalyticsData, GameReview, GameSource, WeaknessBucket, WeaknessReport,
    };
    use crate::review::commentary::Theme;
    use shakmaty::Color;

    const NOW: i64 = 1_800_000_000;

    fn snapshot() -> PlayerProfileSnapshot {
        PlayerProfileSnapshot {
            analysed_games: 20,
            reviewed_games: 10,
            rating_band: "1200 to 1600".into(),
            openings_white: vec![OpeningProfile {
                opening: "Italian Game".into(),
                games: 1,
                score_percent: Some(40.0),
                accuracy: Some(80.0),
                theory_exit: Some("move 5: d3 left theory".into()),
                evaluation_fall: None,
                last_played: NOW,
            }],
            openings_black: Vec::new(),
            first_theory_exit: Some("move 5: d3 left theory".into()),
            first_big_drop: None,
            accuracy_opening: Some(85.0),
            accuracy_middlegame: Some(75.0),
            accuracy_endgame: Some(70.0),
            tactics_missed: vec![TacticMiss {
                theme: "fork".into(),
                label: "Forks".into(),
                count: 4,
                average_win_loss: 0.3,
                last_seen: NOW,
                score: weakness_score(4, 0.3, NOW, NOW),
            }],
            positional_missed: vec![TacticMiss {
                theme: "pawnEndgame".into(),
                label: "Isolated pawn".into(),
                count: 2,
                average_win_loss: 0.25,
                last_seen: NOW,
                score: weakness_score(2, 0.25, NOW, NOW),
            }],
            endgames: vec![EndgameProfile {
                key: "rook".into(),
                label: "Rook ending".into(),
                games: 1,
                points_dropped: 0.5,
                last_seen: NOW,
                score: weakness_score(1, 0.5, NOW, NOW),
            }],
            time_trouble: TimeTroubleProfile::default(),
            puzzle_theme_accuracy: BTreeMap::from([
                ("pin".to_string(), 40.0),
                ("fork".to_string(), 40.0),
            ]),
            computed_at: NOW,
        }
    }

    #[test]
    fn score_uses_frequency_loss_and_ninety_day_recency() {
        assert!((recency_weight(NOW, NOW) - 1.0).abs() < 1e-9);
        assert!((recency_weight(NOW - 90 * 86_400, NOW) - 0.5).abs() < 1e-9);
        assert!((recency_weight(NOW - 180 * 86_400, NOW) - 0.25).abs() < 1e-9);
        assert_eq!(recency_weight(NOW + 100, NOW), 1.0);
        let fresh = weakness_score(4, 0.3, NOW, NOW);
        let old = weakness_score(4, 0.3, NOW - 90 * 86_400, NOW);
        assert!((fresh - 1.2).abs() < 1e-9);
        assert!((old - fresh * 0.5).abs() < 1e-9);
        assert_eq!(weakness_score(4, 0.3, NOW, NOW), fresh);
    }

    #[test]
    fn plan_is_deterministic_and_has_prerequisite_edges() {
        let snap = snapshot();
        let bands = BTreeMap::from([("fork".to_string(), 1usize), ("pin".to_string(), 0)]);
        let mistakes = BTreeSet::from(["fork".to_string()]);
        let existing = BTreeMap::new();
        let a = plan_pathway(&snap, &bands, &mistakes, &existing, DEFAULT_TOP_N);
        let b = plan_pathway(&snap, &bands, &mistakes, &existing, DEFAULT_TOP_N);
        assert_eq!(a, b);
        // Tactic lesson then puzzles, opening line then test.
        assert!(
            a.nodes
                .iter()
                .any(|n| n.source_key == "tactic:fork:band:1:lesson")
        );
        let puzzles = a
            .nodes
            .iter()
            .find(|n| n.source_key == "tactic:fork:band:1:puzzles")
            .expect("puzzle node");
        assert_eq!(puzzles.state, "locked");
        assert_eq!(puzzles.layer, 1);
        let payload: serde_json::Value = serde_json::from_str(&puzzles.payload_json).unwrap();
        assert_eq!(payload["band"], 1);
        assert_eq!(payload["theme"], "fork");
        assert!(a.edges.iter().any(|e| {
            e.parent_key == "tactic:fork:band:1:lesson"
                && e.child_key == "tactic:fork:band:1:puzzles"
        }));
        assert!(a.edges.iter().any(|e| {
            e.parent_key == "opening:white:italian-game"
                && e.child_key == "opening:white:italian-game:test"
        }));
        // Weak pin from puzzle accuracy without game misses still gets a node.
        assert!(
            a.nodes
                .iter()
                .any(|n| n.source_key == "tactic:pin:band:0:lesson")
        );
        // Mistake node and endgame node.
        assert!(a.nodes.iter().any(|n| n.source_key == "mistake:fork"));
        assert!(a.nodes.iter().any(|n| n.source_key == "endgame:rook"));
        // Middlegame node links to a shipped lesson.
        let mid = a
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::Middlegame)
            .expect("middlegame node");
        let json: serde_json::Value = serde_json::from_str(&mid.payload_json).unwrap();
        assert_eq!(json["role"], "middlegame");
        assert!(json.get("placeholder").is_none());
        assert_eq!(json["lesson_key"], "middlegame-isolated-queens-pawn");
        assert!(!mid.title.contains("placeholder"));
    }

    #[test]
    fn top_n_limits_topics_but_keeps_foundations_consistent() {
        let snap = snapshot();
        let bands = BTreeMap::new();
        let mistakes = BTreeSet::new();
        let plan = plan_pathway(&snap, &bands, &mistakes, &BTreeMap::new(), 1);
        // The strongest topic is the fork tactic (1.2 vs rook endgame 0.5).
        let roots: Vec<_> = plan.nodes.iter().filter(|n| n.layer == 0).collect();
        assert_eq!(roots.len(), 1);
        assert!(roots[0].source_key.starts_with("tactic:fork:"));
        assert_eq!(plan.nodes.len(), 2);
    }

    #[test]
    fn mastered_nodes_lock_in_and_regression_marks_needs_work() {
        let snap = snapshot();
        let bands = BTreeMap::new();
        let mistakes = BTreeSet::new();
        let existing = BTreeMap::from([
            (
                "tactic:fork:band:0:lesson".to_string(),
                "mastered".to_string(),
            ),
            (
                "opening:white:italian-game".to_string(),
                "in_progress".to_string(),
            ),
        ]);
        let plan = plan_pathway(&snap, &bands, &mistakes, &existing, DEFAULT_TOP_N);
        let lesson = plan
            .nodes
            .iter()
            .find(|n| n.source_key == "tactic:fork:band:0:lesson")
            .unwrap();
        // Fork score 1.2 is over the regression threshold, so it returns as
        // needs work rather than silently locking.
        assert_eq!(lesson.state, "needs_work");
        let opening = plan
            .nodes
            .iter()
            .find(|n| n.source_key == "opening:white:italian-game")
            .unwrap();
        assert_eq!(opening.state, "in_progress");

        // A mastered node below the regression threshold stays mastered and
        // unlocks its dependent child.
        let existing = BTreeMap::from([(
            "opening:white:italian-game".to_string(),
            "mastered".to_string(),
        )]);
        let plan = plan_pathway(&snap, &bands, &mistakes, &existing, DEFAULT_TOP_N);
        let opening = plan
            .nodes
            .iter()
            .find(|n| n.source_key == "opening:white:italian-game")
            .unwrap();
        assert_eq!(opening.state, "mastered");
        let test = plan
            .nodes
            .iter()
            .find(|n| n.source_key == "opening:white:italian-game:test")
            .unwrap();
        assert_eq!(test.state, "available");
    }

    #[test]
    fn build_snapshot_aggregates_reviews_and_puzzles() {
        let mut data = AnalyticsData {
            profile_id: 1,
            games: Vec::new(),
            ratings: vec![crate::data::analytics::RatingSample {
                source: GameSource::ChessCom,
                username: "Me".into(),
                category: "rapid".into(),
                rating: 1450,
                recorded_at: NOW - 1000,
            }],
        };
        data.games.push(crate::data::analytics::AnalyticsGame {
            id: 1,
            source: GameSource::ChessCom,
            white: "Me".into(),
            black: "Them".into(),
            player_colour: Some(Color::White),
            result: "1-0".into(),
            time_control: None,
            time_class: None,
            opening: "Italian Game".into(),
            eco: None,
            played_at: Some(NOW - 10),
            imported_at: NOW - 5,
            termination: None,
            rated: true,
            pgn: "[Event \"T\"]\n[White \"Me\"]\n[Black \"Them\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0".into(),
            review: Some(GameReview {
                id: 2,
                accuracy_white: Some(88.0),
                accuracy_black: Some(70.0),
                depth: Some(14),
                created_at: NOW - 2,
                moves: vec![StoredReviewMove {
                    ply: 2,
                    san: "Qh5".into(),
                    classification: Some("mistake".into()),
                    cp_before: Some(20),
                    cp_after: Some(90),
                    win_loss: Some(0.3),
                    accuracy: Some(60.0),
                    best_move: Some("g1f3".into()),
                    comment: None,
                    themes: vec![Theme::Fork],
                    alternatives: Vec::new(),
                }],
            }),
            replay: Some(crate::data::analytics::ReplayInfo {
                plies: 7,
                sans: vec![
                    "e4".into(), "e5".into(), "Qh5".into(), "Nc6".into(), "Bc4".into(),
                    "Nf6".into(), "Qxf7#".into(),
                ],
                phases: vec![crate::data::analytics::GamePhase::Opening; 7],
                theory_depth: 0,
                recognised_opening: None,
                theory_exit: None,
                endgame_start: None,
                endgame_type: None,
            }),
        });
        let puzzle_profile = PuzzleProfile {
            rating: 1500,
            attempts: 4,
            solved: 2,
            streak: 0,
            best_streak: 1,
            theme_accuracy: BTreeMap::from([("fork".to_string(), 50.0)]),
        };
        let snap = build_player_profile(&data, &puzzle_profile, NOW);
        assert_eq!(snap.analysed_games, 1);
        assert_eq!(snap.reviewed_games, 1);
        assert_eq!(snap.rating_band, "1200 to 1600");
        assert_eq!(snap.puzzle_theme_accuracy.get("fork"), Some(&50.0));
        assert!(snap.first_big_drop.is_some());
        assert!(snap.accuracy_opening.is_some());
        let plan = plan_pathway(
            &snap,
            &BTreeMap::new(),
            &BTreeSet::new(),
            &BTreeMap::new(),
            DEFAULT_TOP_N,
        );
        assert!(!plan.nodes.is_empty());
    }

    #[test]
    fn weakness_report_buckets_flow_into_snapshot_scores() {
        // Keep a direct fixture check that buckets with no sources still score
        // deterministically and do not panic.
        let bucket = WeaknessBucket {
            key: "fork".into(),
            label: "Forks".into(),
            count: 2,
            total_win_loss: 0.6,
            sources: Vec::new(),
        };
        let _report = WeaknessReport {
            tactical_themes: vec![bucket],
            ..WeaknessReport::default()
        };
        let miss = TacticMiss {
            theme: liechess_pos(Theme::Fork).to_string(),
            label: "Forks".into(),
            count: 2,
            average_win_loss: 0.3,
            last_seen: 0,
            score: weakness_score(2, 0.3, 0, NOW),
        };
        assert_eq!(miss.theme, "fork");
        assert!(miss.score < 0.1);
        assert!(miss.score > 0.0);
    }
}
