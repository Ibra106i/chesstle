//! Persistence for the F51 player profile snapshot and the F52/F53/F55
//! pathway graph.
//!
//! `player_profile` stores the last snapshot JSON plus the reviewed-game count
//! that produced it, so the app can wait for ten newly reviewed games before
//! re-profiling. `pathway_nodes` and `pathway_edges` store the current plan.
//! Regenerating the plan updates nodes in place by `source_key`, so a node's
//! pinned and skipped flags, its state and its edges survive re-profiling;
//! pinned or skipped nodes that drop out of the top N are kept until the user
//! clears the flag.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use super::Db;
use crate::learn::mistakes::build_mistake_puzzles;
use crate::learn::pathway::{
    PathwayPlan, PlayerProfileSnapshot, build_player_profile, plan_pathway,
};

/// One stored pathway node.
#[derive(Clone, Debug, PartialEq)]
pub struct PathwayNodeRow {
    pub id: i64,
    pub source_key: String,
    pub kind: String,
    pub title: String,
    pub payload_json: Option<String>,
    pub state: String,
    pub pinned: bool,
    pub skipped: bool,
    pub weakness: f64,
    pub layer: u32,
    pub sort_order: u32,
    pub updated_at: i64,
}

/// The current graph for one profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathwayGraph {
    pub nodes: Vec<PathwayNodeRow>,
    /// `(parent id, child id)` pairs.
    pub edges: Vec<(i64, i64)>,
}

impl PathwayGraph {
    pub fn node(&self, id: i64) -> Option<&PathwayNodeRow> {
        self.nodes.iter().find(|n| n.id == id)
    }

    #[cfg(test)]
    pub fn node_by_key(&self, key: &str) -> Option<&PathwayNodeRow> {
        self.nodes.iter().find(|n| n.source_key == key)
    }
}

/// What one F55 re-profile pass did.
#[derive(Clone, Debug, PartialEq)]
pub struct RecomputeOutcome {
    pub recomputed: bool,
    pub reviewed_games: u32,
    pub mistake_puzzles: usize,
    pub pathway_nodes: usize,
    pub snapshot: Option<PlayerProfileSnapshot>,
}

impl Db {
    /// Run the full F51/F52/F54/F55 worker pass for one profile.
    ///
    /// The snapshot, mistake puzzles and pathway are only rewritten when
    /// `force` is set, no snapshot exists yet, the reviewed-game count went
    /// backwards, or at least `min_new_reviews` games were reviewed since the
    /// stored snapshot. This method does database, PGN and JSON work, so it
    /// must run on a worker thread.
    pub fn recompute_profile_and_pathway(
        &self,
        profile_id: i64,
        now: i64,
        top_n: usize,
        force: bool,
        min_new_reviews: u32,
    ) -> Result<RecomputeOutcome> {
        crate::ui_thread_guard!("recompute_profile_and_pathway (analytics and JSON)");
        let data = self.load_analytics(profile_id)?;
        let reviewed = data.games.iter().filter(|g| g.review.is_some()).count() as u32;
        let stored = self.player_profile_snapshot(profile_id)?;
        let stale = match &stored {
            None => true,
            Some(s) => {
                reviewed < s.reviewed_games
                    || reviewed >= s.reviewed_games.saturating_add(min_new_reviews)
            }
        };
        if !force && !stale {
            return Ok(RecomputeOutcome {
                recomputed: false,
                reviewed_games: reviewed,
                mistake_puzzles: 0,
                pathway_nodes: 0,
                snapshot: stored,
            });
        }
        if !force && stored.is_some() && reviewed <= stored.as_ref().unwrap().reviewed_games {
            return Ok(RecomputeOutcome {
                recomputed: false,
                reviewed_games: reviewed,
                mistake_puzzles: 0,
                pathway_nodes: 0,
                snapshot: stored,
            });
        }
        let puzzle_profile = self.puzzle_profile(profile_id)?;
        let snapshot = build_player_profile(&data, &puzzle_profile, now);
        self.save_player_profile(profile_id, &snapshot, now)?;
        let build = build_mistake_puzzles(&data);
        let mistake_puzzles = self.upsert_mistake_puzzles(profile_id, &build.drafts, now)?;
        let bands = self.pathway_bands(profile_id)?;
        let mistake_themes = self.mistake_theme_set(profile_id)?;
        let states = self.pathway_states(profile_id)?;
        let plan = plan_pathway(&snapshot, &bands, &mistake_themes, &states, top_n);
        let pathway_nodes = self.save_pathway_plan(profile_id, &plan, now)?;
        Ok(RecomputeOutcome {
            recomputed: true,
            reviewed_games: reviewed,
            mistake_puzzles,
            pathway_nodes,
            snapshot: Some(snapshot),
        })
    }

    /// Persist the F51 snapshot, bumping `recompute_count` each time.
    pub fn save_player_profile(
        &self,
        profile_id: i64,
        snapshot: &PlayerProfileSnapshot,
        now: i64,
    ) -> Result<()> {
        let json = serde_json::to_string(snapshot)?;
        self.conn.execute(
            "INSERT INTO player_profile
                (profile_id, snapshot_json, games_analysed, reviewed_games, recompute_count,
                 updated_at)
             VALUES (?1, ?2, ?3, ?4, 1, ?5)
             ON CONFLICT(profile_id) DO UPDATE SET
                snapshot_json = excluded.snapshot_json,
                games_analysed = excluded.games_analysed,
                reviewed_games = excluded.reviewed_games,
                recompute_count = player_profile.recompute_count + 1,
                updated_at = excluded.updated_at",
            params![
                profile_id,
                json,
                snapshot.analysed_games as i64,
                snapshot.reviewed_games as i64,
                now,
            ],
        )?;
        Ok(())
    }

    /// The last persisted profile snapshot, when one has been computed.
    pub fn player_profile_snapshot(
        &self,
        profile_id: i64,
    ) -> Result<Option<PlayerProfileSnapshot>> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT snapshot_json FROM player_profile WHERE profile_id = ?1",
                params![profile_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.and_then(|json| serde_json::from_str(&json).ok()))
    }

    /// How many times the snapshot was recomputed for this profile.
    pub fn player_profile_recompute_count(&self, profile_id: i64) -> Result<i64> {
        Ok(self
            .conn
            .query_row(
                "SELECT recompute_count FROM player_profile WHERE profile_id = ?1",
                params![profile_id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0))
    }

    /// Every stored pathway node and edge for a profile.
    pub fn pathway_graph(&self, profile_id: i64) -> Result<PathwayGraph> {
        let mut node_stmt = self.conn.prepare(
            "SELECT id, source_key, kind, title, payload_json, state, pinned, skipped,
                    weakness, layer, sort_order, updated_at
             FROM pathway_nodes WHERE profile_id = ?1
             ORDER BY layer, sort_order, id",
        )?;
        let nodes = node_stmt
            .query_map(params![profile_id], |r| {
                Ok(PathwayNodeRow {
                    id: r.get(0)?,
                    source_key: r.get(1)?,
                    kind: r.get(2)?,
                    title: r.get(3)?,
                    payload_json: r.get(4)?,
                    state: r.get(5)?,
                    pinned: r.get::<_, i64>(6)? != 0,
                    skipped: r.get::<_, i64>(7)? != 0,
                    weakness: r.get(8)?,
                    layer: r.get::<_, i64>(9)?.max(0) as u32,
                    sort_order: r.get::<_, i64>(10)?.max(0) as u32,
                    updated_at: r.get(11)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut edge_stmt = self.conn.prepare(
            "SELECT e.parent, e.child FROM pathway_edges e
             JOIN pathway_nodes p ON p.id = e.parent
             JOIN pathway_nodes c ON c.id = e.child
             WHERE p.profile_id = ?1 AND c.profile_id = ?1
             ORDER BY e.parent, e.child",
        )?;
        let edges = edge_stmt
            .query_map(params![profile_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(PathwayGraph { nodes, edges })
    }

    /// Stored states keyed by source key, for the planner's lock-in rule.
    pub fn pathway_states(&self, profile_id: i64) -> Result<BTreeMap<String, String>> {
        let mut stmt = self.conn.prepare(
            "SELECT source_key, state FROM pathway_nodes
             WHERE profile_id = ?1 AND source_key <> ''",
        )?;
        let rows = stmt
            .query_map(params![profile_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows.into_iter().collect())
    }

    /// Current band per tactics curriculum slug, from puzzle band mastery.
    pub fn pathway_bands(&self, profile_id: i64) -> Result<BTreeMap<String, usize>> {
        let mastery = self.mastery_config(profile_id);
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT theme FROM puzzle_band_mastery
             WHERE profile_id = ?1 AND theme <> ''",
        )?;
        let themes = stmt
            .query_map(params![profile_id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut bands = BTreeMap::new();
        for theme in themes {
            let Some(curriculum) = crate::learn::tactics::theme_for_lichess(&theme) else {
                continue;
            };
            let band = self.current_band(profile_id, &theme, mastery)?;
            let entry = bands.entry(curriculum.slug).or_insert(band);
            *entry = (*entry).max(band);
        }
        Ok(bands)
    }

    /// Lichess themes that have at least one personalised mistake puzzle.
    pub fn mistake_theme_set(&self, profile_id: i64) -> Result<BTreeSet<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT themes FROM mistake_puzzles WHERE profile_id = ?1")?;
        let rows = stmt
            .query_map(params![profile_id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = BTreeSet::new();
        for row in rows {
            for theme in row.split_whitespace() {
                out.insert(theme.to_string());
            }
        }
        Ok(out)
    }

    /// Write a regenerated plan, preserving pinned and skipped nodes by
    /// `source_key`. Nodes that drop out of the plan are removed unless they
    /// are pinned or skipped; edges are rebuilt from the new plan.
    pub fn save_pathway_plan(
        &self,
        profile_id: i64,
        plan: &PathwayPlan,
        now: i64,
    ) -> Result<usize> {
        let existing: Vec<(i64, String, bool, bool)> = {
            let mut stmt = self.conn.prepare(
                "SELECT id, source_key, pinned, skipped FROM pathway_nodes
                 WHERE profile_id = ?1 AND source_key <> ''",
            )?;
            stmt.query_map(params![profile_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)? != 0,
                    r.get::<_, i64>(3)? != 0,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut by_key: BTreeMap<String, (i64, bool, bool)> = existing
            .into_iter()
            .map(|(id, key, pinned, skipped)| (key, (id, pinned, skipped)))
            .collect();

        let tx = self.conn.unchecked_transaction()?;
        let mut ids: BTreeMap<String, i64> = BTreeMap::new();
        let mut keep: BTreeSet<String> = BTreeSet::new();
        {
            let mut update = tx.prepare(
                "UPDATE pathway_nodes SET kind = ?3, title = ?4, payload_json = ?5,
                        state = ?6, weakness = ?7, layer = ?8, sort_order = ?9,
                        updated_at = ?10
                 WHERE profile_id = ?1 AND id = ?2",
            )?;
            let mut insert = tx.prepare(
                "INSERT INTO pathway_nodes
                    (profile_id, kind, title, payload_json, state, pinned, skipped,
                     weakness, layer, sort_order, source_key, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, 0, ?6, ?7, ?8, ?9, ?10)",
            )?;
            for node in &plan.nodes {
                keep.insert(node.source_key.clone());
                if let Some((id, _, _)) = by_key.get(&node.source_key) {
                    update.execute(params![
                        profile_id,
                        id,
                        node.kind.key(),
                        node.title,
                        node.payload_json,
                        node.state,
                        node.weakness,
                        node.layer as i64,
                        node.sort_order as i64,
                        now,
                    ])?;
                    ids.insert(node.source_key.clone(), *id);
                } else {
                    insert.execute(params![
                        profile_id,
                        node.kind.key(),
                        node.title,
                        node.payload_json,
                        node.state,
                        node.weakness,
                        node.layer as i64,
                        node.sort_order as i64,
                        node.source_key,
                        now,
                    ])?;
                    let id = tx.last_insert_rowid();
                    ids.insert(node.source_key.clone(), id);
                }
            }
        }
        // Remove stale, unpinned and unskipped nodes. Pinned and skipped nodes
        // stay across regenerations even when they fall outside the top N.
        {
            let mut delete =
                tx.prepare("DELETE FROM pathway_nodes WHERE profile_id = ?1 AND id = ?2")?;
            for (key, (id, pinned, skipped)) in &by_key {
                if !keep.contains(key) && !*pinned && !*skipped {
                    delete.execute(params![profile_id, id])?;
                }
            }
        }
        // Rebuild edges from the plan, translating source keys to row ids.
        tx.execute(
            "DELETE FROM pathway_edges
             WHERE parent IN (SELECT id FROM pathway_nodes WHERE profile_id = ?1)
                OR child IN (SELECT id FROM pathway_nodes WHERE profile_id = ?1)",
            params![profile_id],
        )?;
        {
            let mut insert_edge =
                tx.prepare("INSERT OR IGNORE INTO pathway_edges (parent, child) VALUES (?1, ?2)")?;
            for edge in &plan.edges {
                if let (Some(parent), Some(child)) =
                    (ids.get(&edge.parent_key), ids.get(&edge.child_key))
                {
                    insert_edge.execute(params![parent, child])?;
                }
            }
        }
        tx.commit()?;
        by_key.clear();
        Ok(keep.len())
    }

    /// Pin or unpin a pathway node. Returns false when the key is unknown.
    pub fn set_pathway_pin(&self, profile_id: i64, source_key: &str, pinned: bool) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE pathway_nodes SET pinned = ?3
             WHERE profile_id = ?1 AND source_key = ?2",
            params![profile_id, source_key, pinned as i64],
        )?;
        Ok(changed > 0)
    }

    /// Skip or unskip a pathway node. Returns false when the key is unknown.
    pub fn set_pathway_skip(
        &self,
        profile_id: i64,
        source_key: &str,
        skipped: bool,
    ) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE pathway_nodes SET skipped = ?3
             WHERE profile_id = ?1 AND source_key = ?2",
            params![profile_id, source_key, skipped as i64],
        )?;
        Ok(changed > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::pathway::{
        DEFAULT_TOP_N, EndgameProfile, OpeningProfile, TacticMiss, build_player_profile,
        plan_pathway, weakness_score,
    };
    use std::collections::BTreeMap;

    const NOW: i64 = 1_800_000_000;

    fn snapshot() -> PlayerProfileSnapshot {
        PlayerProfileSnapshot {
            analysed_games: 12,
            reviewed_games: 6,
            rating_band: "1200 to 1600".into(),
            openings_white: vec![OpeningProfile {
                opening: "Italian Game".into(),
                games: 1,
                score_percent: Some(40.0),
                accuracy: Some(80.0),
                theory_exit: None,
                evaluation_fall: None,
                last_played: NOW,
            }],
            openings_black: Vec::new(),
            first_theory_exit: None,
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
            positional_missed: Vec::new(),
            endgames: vec![EndgameProfile {
                key: "rook".into(),
                label: "Rook ending".into(),
                games: 1,
                points_dropped: 0.5,
                last_seen: NOW,
                score: weakness_score(1, 0.5, NOW, NOW),
            }],
            time_trouble: Default::default(),
            puzzle_theme_accuracy: BTreeMap::from([("pin".into(), 40.0)]),
            computed_at: NOW,
        }
    }

    #[test]
    fn snapshot_round_trips_and_increments_recompute_count() {
        let db = Db::open_in_memory().unwrap();
        let one = db.create_profile("One", "").unwrap();
        let two = db.create_profile("Two", "").unwrap();
        assert!(db.player_profile_snapshot(one).unwrap().is_none());
        assert_eq!(db.player_profile_recompute_count(one).unwrap(), 0);

        let snap = snapshot();
        db.save_player_profile(one, &snap, NOW).unwrap();
        assert_eq!(db.player_profile_snapshot(one).unwrap(), Some(snap.clone()));
        assert_eq!(db.player_profile_recompute_count(one).unwrap(), 1);
        assert!(db.player_profile_snapshot(two).unwrap().is_none());

        let mut second = snap.clone();
        second.reviewed_games = 9;
        db.save_player_profile(one, &second, NOW + 10).unwrap();
        assert_eq!(db.player_profile_recompute_count(one).unwrap(), 2);
        assert_eq!(
            db.player_profile_snapshot(one)
                .unwrap()
                .unwrap()
                .reviewed_games,
            9
        );
        assert!(db.player_profile_snapshot(two).unwrap().is_none());
    }

    #[test]
    fn pins_and_skips_survive_regeneration_and_profiles_are_isolated() {
        let db = Db::open_in_memory().unwrap();
        let one = db.create_profile("One", "").unwrap();
        let two = db.create_profile("Two", "").unwrap();
        let snap = snapshot();
        let plan = plan_pathway(
            &snap,
            &BTreeMap::new(),
            &BTreeSet::new(),
            &BTreeMap::new(),
            DEFAULT_TOP_N,
        );
        db.save_pathway_plan(one, &plan, NOW).unwrap();
        let graph = db.pathway_graph(one).unwrap();
        assert_eq!(graph.nodes.len(), plan.nodes.len());
        assert_eq!(graph.edges.len(), plan.edges.len());
        assert!(db.pathway_graph(two).unwrap().nodes.is_empty());

        // Pin the endgame node (weakest, so it drops out of a top 1 plan) and
        // skip the fork lesson.
        assert!(db.set_pathway_pin(one, "endgame:rook", true).unwrap());
        assert!(
            db.set_pathway_skip(one, "tactic:fork:band:0:lesson", true)
                .unwrap()
        );
        assert!(!db.set_pathway_pin(one, "missing:key", true).unwrap());

        // Regenerate with a top 1 plan: only the fork topic remains planned.
        let regen = plan_pathway(
            &snap,
            &BTreeMap::new(),
            &BTreeSet::new(),
            &db.pathway_states(one).unwrap(),
            1,
        );
        db.save_pathway_plan(one, &regen, NOW + 100).unwrap();
        let after = db.pathway_graph(one).unwrap();
        let pinned = after.node_by_key("endgame:rook").expect("pinned node kept");
        assert!(pinned.pinned);
        let skipped = after
            .node_by_key("tactic:fork:band:0:lesson")
            .expect("skipped node kept");
        assert!(skipped.skipped);
        // The top 1 plan is the fork topic with its puzzles child, so the
        // opening nodes are removed and only the fork prerequisite edge stays.
        assert!(after.node_by_key("tactic:fork:band:0:puzzles").is_some());
        assert!(after.node_by_key("opening:white:italian-game").is_none());
        assert_eq!(after.edges.len(), 1);
        let lesson = after.node_by_key("tactic:fork:band:0:lesson").unwrap();
        let puzzles = after.node_by_key("tactic:fork:band:0:puzzles").unwrap();
        assert_eq!(after.edges[0], (lesson.id, puzzles.id));

        // Other profile still isolated.
        assert!(db.pathway_graph(two).unwrap().nodes.is_empty());
        assert!(
            !db.set_pathway_skip(two, "tactic:fork:band:0:lesson", true)
                .unwrap()
        );

        // Clearing the pin lets the node go on the next regeneration.
        assert!(db.set_pathway_pin(one, "endgame:rook", false).unwrap());
        db.save_pathway_plan(one, &regen, NOW + 200).unwrap();
        assert!(
            db.pathway_graph(one)
                .unwrap()
                .node_by_key("endgame:rook")
                .is_none()
        );
        // The skipped node survives because it is still skipped.
        assert!(
            db.pathway_graph(one)
                .unwrap()
                .node_by_key("tactic:fork:band:0:lesson")
                .is_some()
        );
    }

    #[test]
    fn bands_and_mistake_themes_read_from_puzzle_state() {
        let db = Db::open_in_memory().unwrap();
        let one = db.create_profile("One", "").unwrap();
        let two = db.create_profile("Two", "").unwrap();
        let now = NOW;
        // Two puzzles: a fork at band 0 and a pin at band 2.
        let records = vec![
            crate::data::puzzles::PuzzleRecord {
                id: "fork1".into(),
                fen: "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".into(),
                moves: vec!["e2e4".into(), "e7e5".into(), "g1f3".into()],
                rating: 900,
                rating_deviation: 50,
                popularity: 95,
                themes: vec!["fork".into()],
                opening_tags: Vec::new(),
                game_url: None,
            },
            crate::data::puzzles::PuzzleRecord {
                id: "pin1".into(),
                fen: "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".into(),
                moves: vec!["e2e4".into(), "e7e5".into(), "d1h5".into()],
                rating: 1700,
                rating_deviation: 50,
                popularity: 95,
                themes: vec!["pin".into()],
                opening_tags: Vec::new(),
                game_url: None,
            },
        ];
        db.import_puzzles(&records).unwrap();
        let fork_query = crate::data::puzzles::PuzzleQuery {
            theme: Some("fork".into()),
            min_rating: 400,
            max_rating: 1000,
            ..Default::default()
        };
        let puzzle = db.select_puzzle(one, &fork_query, now).unwrap().unwrap();
        for _ in 0..20 {
            db.record_puzzle_result(
                one,
                &puzzle.id,
                true,
                Some("g1f3"),
                Some(500),
                now,
                crate::data::puzzles::MasteryConfig::default(),
            )
            .unwrap();
        }
        let pin_query = crate::data::puzzles::PuzzleQuery {
            theme: Some("pin".into()),
            min_rating: 1600,
            max_rating: 2000,
            ..Default::default()
        };
        let puzzle = db.select_puzzle(one, &pin_query, now).unwrap().unwrap();
        db.record_puzzle_result(
            one,
            &puzzle.id,
            true,
            Some("d1h5"),
            Some(500),
            now,
            crate::data::puzzles::MasteryConfig::default(),
        )
        .unwrap();
        let bands = db.pathway_bands(one).unwrap();
        // 20 solved in band 0 masters it and unlocks band 1 for forks; pins
        // only have one result in band 2, so the current band stays at 0.
        assert_eq!(bands.get("fork"), Some(&1));
        assert_eq!(bands.get("pin"), Some(&0));
        assert!(db.pathway_bands(two).unwrap().is_empty());

        // Mistake themes come from stored mistake puzzles only.
        let draft = crate::learn::mistakes::MistakeDraft {
            source_game_id: 5,
            source_ply: 2,
            source_date: Some(now),
            move_number: 2,
            opponent: "Them".into(),
            played_san: "Nf3".into(),
            played_move: "g1f3".into(),
            win_loss: 0.4,
            win_before: 0.5,
            fen: "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".into(),
            solution_move: "e2e4".into(),
            accepted: vec!["e2e4".into()],
            themes: vec!["fork".into()],
            position_hash: "0000000000000001".into(),
        };
        db.upsert_mistake_puzzles(one, &[draft], now).unwrap();
        let themes = db.mistake_theme_set(one).unwrap();
        assert!(themes.contains("fork"));
        assert_eq!(themes.len(), 1);
        assert!(db.mistake_theme_set(two).unwrap().is_empty());
    }

    #[test]
    fn re_profile_builds_snapshot_from_an_empty_account() {
        let db = Db::open_in_memory().unwrap();
        let one = db.create_profile("One", "").unwrap();
        let data = db.load_analytics(one).unwrap();
        let profile = db.puzzle_profile(one).unwrap();
        let snap = build_player_profile(&data, &profile, NOW);
        assert_eq!(snap.analysed_games, 0);
        assert_eq!(snap.reviewed_games, 0);
        assert_eq!(snap.rating_band, "1200 to 1600");
        assert!(snap.openings_white.is_empty());
        db.save_player_profile(one, &snap, NOW).unwrap();
        let stored = db.player_profile_snapshot(one).unwrap().unwrap();
        assert_eq!(stored, snap);
    }
}
