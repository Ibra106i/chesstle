//! F48 Today persistence: saved daily plan snapshot, per-module progress,
//! streak counters and the SRS updates made when plan items finish.
//!
//! The `today_days` and `today_progress` tables hold the aggregates the
//! streak and module progress bars read. The item list itself is a small
//! profile setting (`today.plan`) tagged with its day, so an older day's plan
//! is ignored rather than shown again.

use anyhow::Result;
use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::{Db, format_date, parse_date};
use crate::learn::srs;
use crate::learn::today::{
    GameRef, LessonRef, MistakeRef, PathwayRef, RepertoireRef, TimeBox, TodayAction, TodayInputs,
    TodayPlan, build_plan, weakest_theme,
};

const PLAN_KEY: &str = "today.plan";
const TIME_BOX_KEY: &str = "today.time_box";

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SavedToday {
    day: String,
    plan: TodayPlan,
}

/// One module's stored progress for a day.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub struct TodayProgressRow {
    pub module: String,
    pub done: u32,
    pub total: u32,
}

/// The stored daily aggregate row.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub struct TodayDayRow {
    pub day: String,
    pub items_done: u32,
    pub items_total: u32,
    pub completed: bool,
}

impl Db {
    /// The plan saved for this day, if one exists.
    pub fn load_today_plan(&self, profile_id: i64, day: &str) -> Result<Option<TodayPlan>> {
        let raw = self.get_setting(profile_id, PLAN_KEY)?;
        let Some(raw) = raw else {
            return Ok(None);
        };
        let Ok(saved) = serde_json::from_str::<SavedToday>(&raw) else {
            return Ok(None);
        };
        if saved.day != day {
            return Ok(None);
        }
        Ok(Some(saved.plan))
    }

    /// The saved time box preference, defaulting to 20 minutes.
    pub fn today_time_box(&self, profile_id: i64) -> Result<TimeBox> {
        Ok(self
            .get_setting(profile_id, TIME_BOX_KEY)?
            .and_then(|key| TimeBox::from_key(&key))
            .unwrap_or(TimeBox::Twenty))
    }

    /// Persist the plan snapshot and update the day and module aggregates.
    pub fn save_today_plan(
        &self,
        profile_id: i64,
        day: &str,
        plan: &TodayPlan,
        now_ts: i64,
    ) -> Result<()> {
        let saved = SavedToday {
            day: day.to_string(),
            plan: plan.clone(),
        };
        self.set_setting(profile_id, PLAN_KEY, &serde_json::to_string(&saved)?)?;
        self.set_setting(profile_id, TIME_BOX_KEY, plan.time_box.key())?;
        let done = plan.done_steps() as i64;
        let total = plan.total_steps() as i64;
        let completed = plan.is_complete() as i64;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO today_days
                (profile_id, day, items_done, items_total, completed, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(profile_id, day) DO UPDATE SET
                items_done = excluded.items_done,
                items_total = excluded.items_total,
                completed = excluded.completed,
                updated_at = excluded.updated_at",
            params![profile_id, day, done, total, completed, now_ts],
        )?;
        tx.execute(
            "DELETE FROM today_progress WHERE profile_id = ?1 AND day = ?2",
            params![profile_id, day],
        )?;
        for module in &plan.modules {
            tx.execute(
                "INSERT INTO today_progress
                    (profile_id, day, module, done, total, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    profile_id,
                    day,
                    module.module.key(),
                    module.done_steps() as i64,
                    module.total_steps() as i64,
                    now_ts,
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Build today's plan from the current database state.
    pub fn build_today_plan(
        &self,
        profile_id: i64,
        time_box: TimeBox,
        now_ts: i64,
    ) -> Result<TodayPlan> {
        let inputs = self.today_inputs(profile_id, now_ts)?;
        Ok(build_plan(&inputs, time_box))
    }

    fn today_inputs(&self, profile_id: i64, now_ts: i64) -> Result<TodayInputs> {
        let due_lessons = self
            .due_lessons(profile_id, now_ts)?
            .into_iter()
            .map(|(course, lesson)| LessonRef {
                lesson_id: lesson.id,
                title: lesson.title,
                course: course.title,
            })
            .collect();
        let due_repertoire = self
            .all_repertoire_lines(profile_id)?
            .into_iter()
            .filter(|line| line.card.due_at.is_none_or(|due| due <= now_ts))
            .map(|line| RepertoireRef {
                line_id: line.id,
                name: line.name,
                repertoire_name: line.repertoire_name,
            })
            .collect();
        let due_mistakes = self
            .due_mistake_puzzles(profile_id, now_ts)?
            .into_iter()
            .map(|puzzle| MistakeRef {
                puzzle_id: puzzle.id,
                theme: puzzle.themes.first().cloned().unwrap_or_default(),
            })
            .collect();

        let graph = self.pathway_graph(profile_id)?;
        let pathway = graph
            .nodes
            .into_iter()
            .filter(|node| !node.skipped && !matches!(node.state.as_str(), "locked" | "mastered"))
            .filter_map(pathway_ref)
            .collect();

        let puzzle_profile = self.puzzle_profile(profile_id)?;
        let weakest_theme = weakest_theme(&puzzle_profile.theme_accuracy);
        let puzzle_available = self.puzzle_count()? > 0;
        let unreviewed_game = self.unreviewed_game(profile_id)?;

        Ok(TodayInputs {
            due_lessons,
            due_repertoire,
            due_mistakes,
            pathway,
            weakest_theme,
            puzzle_available,
            unreviewed_game,
        })
    }

    /// The newest game still waiting for a full review.
    pub fn unreviewed_game(&self, profile_id: i64) -> Result<Option<GameRef>> {
        let mut stmt = self.conn.prepare(
            "SELECT g.id, g.white, g.black FROM games g
             WHERE g.profile_id = ?1
               AND NOT EXISTS (
                   SELECT 1 FROM reviews r
                   WHERE r.game_id = g.id AND r.accuracy_white IS NOT NULL
               )
             ORDER BY COALESCE(g.played_at, g.imported_at) DESC, g.id DESC
             LIMIT 1",
        )?;
        let mut rows = stmt.query_map(params![profile_id], |r| {
            let id: i64 = r.get(0)?;
            let white: String = r.get(1)?;
            let black: String = r.get(2)?;
            Ok(GameRef {
                game_id: id,
                title: format!("{white} vs {black}"),
            })
        })?;
        Ok(rows.next().transpose()?)
    }

    /// Mark plan items done from database facts (a completed lesson review,
    /// a reviewed game, puzzles attempted today). Manual items keep their
    /// saved state. Returns true when the plan changed.
    pub fn sync_today_plan(
        &self,
        profile_id: i64,
        day: &str,
        plan: &mut TodayPlan,
        now_ts: i64,
    ) -> Result<bool> {
        let day_start = parse_date(day).unwrap_or_else(|| now_ts - now_ts.rem_euclid(86_400));
        let day_end = day_start + 86_400;
        let mut changed = false;
        for module in &mut plan.modules {
            for item in &mut module.items {
                let before = item.done_steps;
                match &item.action {
                    TodayAction::ReviewLesson { lesson_id } => {
                        if self.lesson_reviewed_since(profile_id, *lesson_id, now_ts)? {
                            item.mark_done();
                        }
                    }
                    TodayAction::ReviewRepertoire { line_id } => {
                        if self.repertoire_reviewed_since(profile_id, *line_id, now_ts)? {
                            item.mark_done();
                        }
                    }
                    TodayAction::ReviewMistake { puzzle_id } => {
                        if self.mistake_reviewed_since(profile_id, *puzzle_id, now_ts)? {
                            item.mark_done();
                        }
                    }
                    TodayAction::PathwayLesson { lesson_key } => {
                        if self.lesson_completed_by_key(profile_id, lesson_key)? {
                            item.mark_done();
                        }
                    }
                    TodayAction::Puzzles { .. } => {
                        let count: i64 = self.conn.query_row(
                            "SELECT COUNT(*) FROM puzzle_attempts
                             WHERE profile_id = ?1 AND attempted_at >= ?2 AND attempted_at < ?3",
                            params![profile_id, day_start, day_end],
                            |r| r.get(0),
                        )?;
                        let auto = (count.max(0) as u32).min(item.steps);
                        if auto > item.done_steps {
                            item.set_steps_done(auto);
                        }
                    }
                    TodayAction::ReviewGame { game_id } => {
                        if self.game_reviewed(profile_id, *game_id)? {
                            item.mark_done();
                        }
                    }
                    TodayAction::PathwayTheme { .. }
                    | TodayAction::PathwayMistakes { .. }
                    | TodayAction::PathwayEndgame
                    | TodayAction::PathwayOpening { .. } => {}
                }
                if item.done_steps != before {
                    changed = true;
                }
            }
        }
        Ok(changed)
    }

    /// Advance the SRS schedule behind a finished plan item, when it is still
    /// due. Screens that already reviewed the card have moved its due date
    /// past `now_ts`, so this is a safe idempotent completion hook.
    pub fn complete_today_action(
        &self,
        profile_id: i64,
        action: &TodayAction,
        now_ts: i64,
    ) -> Result<()> {
        match action {
            TodayAction::ReviewLesson { lesson_id } => {
                if let Some(progress) = self.lesson_progress(profile_id, *lesson_id)?
                    && progress.completed
                    && progress.due_at.is_some_and(|due| due <= now_ts)
                {
                    let card = srs::SrsCard::from_stored(
                        progress.ease,
                        progress.interval_days,
                        progress.due_at,
                        &progress.state,
                        progress.reviews,
                        progress.lapses,
                    );
                    let next = srs::review(&card, 4, now_ts);
                    self.save_lesson_progress(profile_id, *lesson_id, true, None, Some(&next))?;
                }
            }
            TodayAction::ReviewRepertoire { line_id } => {
                if let Some(line) = self
                    .all_repertoire_lines(profile_id)?
                    .into_iter()
                    .find(|line| line.id == *line_id)
                    && line.card.due_at.is_none_or(|due| due <= now_ts)
                {
                    let next = srs::review(&line.card, 4, now_ts);
                    self.save_repertoire_line_srs(profile_id, *line_id, &next, Some(now_ts))?;
                }
            }
            TodayAction::ReviewMistake { puzzle_id } => {
                if let Some(puzzle) = self.mistake_puzzle(profile_id, *puzzle_id)?
                    && puzzle.card.due_at.is_none_or(|due| due <= now_ts)
                {
                    self.review_mistake_puzzle(profile_id, *puzzle_id, true, now_ts)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Count consecutive days with at least one completed item. Today counts
    /// when it has progress; otherwise the chain ends at yesterday so an
    /// untouched morning does not look like a broken streak.
    pub fn today_streak(&self, profile_id: i64, day: &str) -> Result<u32> {
        let mut stmt = self.conn.prepare(
            "SELECT day FROM today_days
             WHERE profile_id = ?1 AND items_done > 0
             ORDER BY day DESC",
        )?;
        let days: std::collections::BTreeSet<String> = stmt
            .query_map(params![profile_id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<_>>()?;
        let Some(today_secs) = parse_date(day) else {
            return Ok(0);
        };
        let mut cursor = if days.contains(day) {
            today_secs
        } else {
            today_secs - 86_400
        };
        let mut streak = 0u32;
        // 20 years is far above any real streak and keeps a corrupt future
        // row from looping forever.
        for _ in 0..7_300 {
            if !days.contains(&format_date(cursor)) {
                break;
            }
            streak = streak.saturating_add(1);
            cursor -= 86_400;
        }
        Ok(streak)
    }

    /// Stored per-module progress rows for a day, for tests and diagnostics.
    #[allow(dead_code)]
    pub fn today_progress(&self, profile_id: i64, day: &str) -> Result<Vec<TodayProgressRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT module, done, total FROM today_progress
             WHERE profile_id = ?1 AND day = ?2 ORDER BY module",
        )?;
        let rows = stmt.query_map(params![profile_id, day], |r| {
            Ok(TodayProgressRow {
                module: r.get(0)?,
                done: r.get::<_, i64>(1)?.max(0) as u32,
                total: r.get::<_, i64>(2)?.max(0) as u32,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Stored daily aggregate row, if any.
    #[allow(dead_code)]
    pub fn today_day(&self, profile_id: i64, day: &str) -> Result<Option<TodayDayRow>> {
        Ok(self
            .conn
            .query_row(
                "SELECT day, items_done, items_total, completed FROM today_days
                 WHERE profile_id = ?1 AND day = ?2",
                params![profile_id, day],
                |r| {
                    Ok(TodayDayRow {
                        day: r.get(0)?,
                        items_done: r.get::<_, i64>(1)?.max(0) as u32,
                        items_total: r.get::<_, i64>(2)?.max(0) as u32,
                        completed: r.get::<_, i64>(3)? != 0,
                    })
                },
            )
            .ok())
    }

    /// The id of a lesson with this key in a profile's installed courses.
    pub fn lesson_id_by_key(&self, profile_id: i64, key: &str) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT l.id FROM lessons l JOIN courses c ON c.id = l.course_id
                 WHERE c.profile_id = ?1 AND l.lesson_key = ?2
                 ORDER BY c.id, l.ordinal LIMIT 1",
                params![profile_id, key],
                |r| r.get(0),
            )
            .ok())
    }

    fn lesson_reviewed_since(&self, profile_id: i64, lesson_id: i64, now_ts: i64) -> Result<bool> {
        let due: Option<Option<i64>> = self
            .conn
            .query_row(
                "SELECT p.due_at FROM lesson_progress p
                 JOIN lessons l ON l.id = p.lesson_id
                 JOIN courses c ON c.id = l.course_id
                 WHERE p.profile_id = ?1 AND p.lesson_id = ?2 AND p.completed = 1",
                params![profile_id, lesson_id],
                |r| r.get(0),
            )
            .ok();
        Ok(due.flatten().is_some_and(|due| due > now_ts))
    }

    fn repertoire_reviewed_since(
        &self,
        profile_id: i64,
        line_id: i64,
        now_ts: i64,
    ) -> Result<bool> {
        let due: Option<Option<i64>> = self
            .conn
            .query_row(
                "SELECT l.due_at FROM repertoire_lines l
                 JOIN repertoires r ON r.id = l.repertoire_id
                 WHERE r.profile_id = ?1 AND l.id = ?2",
                params![profile_id, line_id],
                |r| r.get(0),
            )
            .ok();
        Ok(due.flatten().is_some_and(|due| due > now_ts))
    }

    fn mistake_reviewed_since(&self, profile_id: i64, puzzle_id: i64, now_ts: i64) -> Result<bool> {
        let due: Option<Option<i64>> = self
            .conn
            .query_row(
                "SELECT due_at FROM mistake_puzzles WHERE profile_id = ?1 AND id = ?2",
                params![profile_id, puzzle_id],
                |r| r.get(0),
            )
            .ok();
        Ok(due.flatten().is_some_and(|due| due > now_ts))
    }

    fn lesson_completed_by_key(&self, profile_id: i64, key: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM lesson_progress p
                JOIN lessons l ON l.id = p.lesson_id
                JOIN courses c ON c.id = l.course_id
                WHERE p.profile_id = ?1 AND c.profile_id = ?1
                  AND l.lesson_key = ?2 AND p.completed = 1
             )",
            params![profile_id, key],
            |r| r.get(0),
        )?)
    }

    fn game_reviewed(&self, profile_id: i64, game_id: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM reviews r JOIN games g ON g.id = r.game_id
                WHERE g.profile_id = ?1 AND r.game_id = ?2
                  AND r.accuracy_white IS NOT NULL
             )",
            params![profile_id, game_id],
            |r| r.get(0),
        )?)
    }
}

fn pathway_ref(node: super::pathway::PathwayNodeRow) -> Option<PathwayRef> {
    let value: serde_json::Value = node
        .payload_json
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or(serde_json::Value::Null);
    let role = value
        .get("role")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    if role.is_empty() {
        return None;
    }
    Some(PathwayRef {
        source_key: node.source_key,
        title: node.title,
        role,
        lesson_key: value
            .get("lesson_key")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        theme: value
            .get("theme")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        band: value
            .get("band")
            .and_then(serde_json::Value::as_u64)
            .map(|b| b as usize),
        opening: value
            .get("opening")
            .or_else(|| value.get("label"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        label: value
            .get("label")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{NewGame, format_date};
    use crate::learn::course::{Course, Lesson, LessonKind};
    use crate::learn::today::Module;

    const NOW: i64 = 1_797_000_000;

    fn db() -> Db {
        Db::open_in_memory().expect("in-memory db")
    }

    fn course(lesson_count: usize) -> Course {
        let lessons = (0..lesson_count)
            .map(|i| Lesson {
                key: format!("l{i}"),
                order: i as u32,
                kind: LessonKind::Read,
                title: format!("Lesson {i}"),
                fen: Some("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".into()),
                intro: "Read this lesson.".into(),
                ..Lesson::default()
            })
            .collect();
        Course {
            id: "test-course".into(),
            title: "Test Course".into(),
            author: "Tester".into(),
            version: "1.0".into(),
            language: "en".into(),
            licence: "CC0-1.0".into(),
            description: String::new(),
            created: "2026-12-18".into(),
            lessons,
            ..Course::default()
        }
    }

    #[test]
    fn saved_plan_round_trips_and_stale_days_are_ignored() {
        let db = db();
        let profile = db.create_profile("Alice", "").unwrap();
        let plan = db.build_today_plan(profile, TimeBox::Twenty, NOW).unwrap();
        db.save_today_plan(profile, "2026-12-18", &plan, NOW)
            .unwrap();
        let loaded = db.load_today_plan(profile, "2026-12-18").unwrap().unwrap();
        assert_eq!(loaded, plan);
        assert!(db.load_today_plan(profile, "2026-12-19").unwrap().is_none());
        assert_eq!(db.today_time_box(profile).unwrap(), TimeBox::Twenty);
    }

    #[test]
    fn finishing_plan_items_advances_lesson_and_streak() {
        let db = db();
        let profile = db.create_profile("Alice", "").unwrap();
        let summary = db.import_course(profile, &course(1)).unwrap();
        let lesson = db.course_lessons(profile, summary.course_id).unwrap()[0].clone();
        // A completed lesson whose card is due now.
        let mut card = srs::review(&srs::SrsCard::default(), 4, NOW - 10);
        card.due_at = Some(NOW - 5);
        db.save_lesson_progress(profile, lesson.id, true, Some(100.0), Some(&card))
            .unwrap();

        let plan = db.build_today_plan(profile, TimeBox::Ten, NOW).unwrap();
        assert_eq!(plan.modules[0].module, Module::Reviews);
        db.save_today_plan(profile, "2026-12-18", &plan, NOW)
            .unwrap();

        let action = TodayAction::ReviewLesson {
            lesson_id: lesson.id,
        };
        db.complete_today_action(profile, &action, NOW).unwrap();
        let updated = db.lesson_progress(profile, lesson.id).unwrap().unwrap();
        assert!(updated.due_at.unwrap() > NOW);
        assert_eq!(updated.reviews, 2);

        let mut plan2 = plan.clone();
        plan2.modules[0].items[0].mark_done();
        db.save_today_plan(profile, "2026-12-18", &plan2, NOW)
            .unwrap();
        assert_eq!(db.today_streak(profile, "2026-12-18").unwrap(), 1);
        // Yesterday's streak still shows before today has progress.
        assert_eq!(db.today_streak(profile, "2026-12-19").unwrap(), 1);
        assert_eq!(db.today_streak(profile, "2026-12-20").unwrap(), 0);
    }

    #[test]
    fn streak_counts_consecutive_days_with_any_completed_item() {
        let db = db();
        let profile = db.create_profile("Alice", "").unwrap();
        // Seed aggregates directly through save_today_plan with one manual item.
        let mut plan = TodayPlan {
            time_box: TimeBox::Ten,
            modules: vec![crate::learn::today::TodayModule {
                module: Module::Pathway,
                items: vec![crate::learn::today::TodayItem {
                    key: "pathway:test".into(),
                    title: "Test".into(),
                    detail: String::new(),
                    action: TodayAction::PathwayEndgame,
                    steps: 1,
                    done_steps: 1,
                }],
            }],
        };
        db.save_today_plan(profile, "2026-12-16", &plan, NOW)
            .unwrap();
        db.save_today_plan(profile, "2026-12-17", &plan, NOW)
            .unwrap();
        db.save_today_plan(profile, "2026-12-18", &plan, NOW)
            .unwrap();
        assert_eq!(db.today_streak(profile, "2026-12-18").unwrap(), 3);
        // An untouched day breaks the chain.
        plan.modules[0].items[0].done_steps = 0;
        db.save_today_plan(profile, "2026-12-15", &plan, NOW)
            .unwrap();
        assert_eq!(db.today_streak(profile, "2026-12-18").unwrap(), 3);
        // Today has no completed items: the chain ends yesterday.
        db.save_today_plan(profile, "2026-12-18", &plan, NOW)
            .unwrap();
        assert_eq!(db.today_streak(profile, "2026-12-18").unwrap(), 2);
        // Neither today nor yesterday: no streak.
        db.save_today_plan(profile, "2026-12-17", &plan, NOW)
            .unwrap();
        assert_eq!(db.today_streak(profile, "2026-12-18").unwrap(), 0);
    }

    #[test]
    fn sync_marks_reviewed_game_and_puzzle_attempts_done() {
        let db = db();
        let profile = db.create_profile("Alice", "").unwrap();
        let game_id = db
            .save_game(
                profile,
                &NewGame {
                    white: "A",
                    black: "B",
                    white_elo: None,
                    black_elo: None,
                    result: "1-0",
                    time_control: None,
                    eco: None,
                    opening: None,
                    played_at: NOW,
                    pgn: "1. e4 1-0",
                    time_class: None,
                    player_colour: Some("white"),
                },
            )
            .unwrap();
        let mut plan = TodayPlan {
            time_box: TimeBox::Ten,
            modules: vec![
                crate::learn::today::TodayModule {
                    module: Module::Puzzles,
                    items: vec![crate::learn::today::TodayItem {
                        key: "puzzles:fork".into(),
                        title: "3 puzzles".into(),
                        detail: String::new(),
                        action: TodayAction::Puzzles {
                            theme: Some("fork".into()),
                        },
                        steps: 3,
                        done_steps: 0,
                    }],
                },
                crate::learn::today::TodayModule {
                    module: Module::GameReview,
                    items: vec![crate::learn::today::TodayItem {
                        key: format!("game:{game_id}"),
                        title: "A vs B".into(),
                        detail: String::new(),
                        action: TodayAction::ReviewGame { game_id },
                        steps: 1,
                        done_steps: 0,
                    }],
                },
            ],
        };
        let day = format_date(NOW);
        let day_start = parse_date(&day).unwrap();
        db.conn
            .execute(
                "INSERT INTO puzzle_attempts
                    (profile_id, puzzle_id, solved, duration_ms, attempted_at, attempted_move, source)
                 VALUES (?1, 'p1', 1, 1000, ?2, NULL, 'standard'),
                        (?1, 'p2', 0, 1000, ?3, NULL, 'standard')",
                params![profile, day_start + 10, day_start + 20],
            )
            .unwrap();
        let changed = db
            .sync_today_plan(profile, &day, &mut plan, day_start + 30)
            .unwrap();
        assert!(changed);
        assert_eq!(plan.modules[0].items[0].done_steps, 2);
        assert!(!plan.modules[1].items[0].is_done());
        // A completed review row marks the game item done.
        db.conn
            .execute(
                "INSERT INTO reviews (game_id, engine_name, engine_version, settings_hash, created_at, accuracy_white)
                 VALUES (?1, 'Stockfish', '19', 'x', ?2, 80.0)",
                params![game_id, NOW],
            )
            .unwrap();
        db.sync_today_plan(profile, &day, &mut plan, day_start + 30)
            .unwrap();
        assert!(plan.modules[1].items[0].is_done());
    }

    #[test]
    fn module_progress_rows_are_isolated_by_profile() {
        let db = db();
        let alice = db.create_profile("Alice", "").unwrap();
        let bob = db.create_profile("Bob", "").unwrap();
        let plan = TodayPlan {
            time_box: TimeBox::Ten,
            modules: vec![crate::learn::today::TodayModule {
                module: Module::Puzzles,
                items: vec![crate::learn::today::TodayItem {
                    key: "puzzles:mixed".into(),
                    title: "3 mixed puzzles".into(),
                    detail: String::new(),
                    action: TodayAction::Puzzles { theme: None },
                    steps: 3,
                    done_steps: 1,
                }],
            }],
        };
        db.save_today_plan(alice, "2026-12-18", &plan, NOW).unwrap();
        let rows = db.today_progress(alice, "2026-12-18").unwrap();
        assert_eq!(
            rows,
            vec![TodayProgressRow {
                module: "puzzles".into(),
                done: 1,
                total: 3
            }]
        );
        assert!(db.today_progress(bob, "2026-12-18").unwrap().is_empty());
        assert!(db.today_day(bob, "2026-12-18").unwrap().is_none());
        let day = db.today_day(alice, "2026-12-18").unwrap().unwrap();
        assert_eq!(
            (day.items_done, day.items_total, day.completed),
            (1, 3, false)
        );
    }
}
