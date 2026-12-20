//! Course storage (F42, F47).
//!
//! Courses, lessons and progress are profile-owned. Every read joins
//! `courses.profile_id`, so a lesson id from another profile is invisible and
//! cannot be updated. Importing a newer version of the same course keeps the
//! existing lesson ids for every lesson whose key is unchanged, which is what
//! carries `lesson_progress` across an upgrade.

use anyhow::{Context, Result, bail};
use rusqlite::{OptionalExtension, params};

use super::{Db, now};
use crate::learn::course::{Course, Lesson, LessonKind};

/// One progress row carried from a duplicate course row: lesson key, done,
/// score, last update and ease factor.
type DonorProgress = (String, bool, Option<f64>, Option<i64>, Option<f64>);

/// One installed course with the counts the Learn hub shows.
#[derive(Clone, Debug, PartialEq)]
pub struct CourseRow {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub author: String,
    pub version: String,
    pub language: String,
    pub licence: String,
    pub description: String,
    pub imported_at: i64,
    pub lesson_count: i64,
    pub completed_count: i64,
    pub due_count: i64,
}

/// One lesson row joined with its decoded payload and the learner's state.
#[derive(Clone, Debug)]
pub struct LessonRow {
    pub id: i64,
    pub key: String,
    pub ordinal: i64,
    pub kind: LessonKind,
    pub title: String,
    pub payload: Lesson,
    pub completed: bool,
    pub score: Option<f64>,
    pub due_at: Option<i64>,
    pub updated_at: Option<i64>,
}

/// What one import changed, for the import result toast.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub course_id: i64,
    pub inserted: usize,
    pub updated: usize,
    pub removed: usize,
    /// Lesson ids whose existing progress row was kept.
    pub kept_progress: usize,
    pub title: String,
    pub version: String,
}

/// One saved author draft.
#[derive(Clone, Debug)]
pub struct DraftRow {
    pub slug: String,
    pub title: String,
    #[allow(dead_code)]
    pub updated_at: i64,
    pub payload_json: String,
}

/// A lesson's progress row, with SRS state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProgressRow {
    pub completed: bool,
    pub score: Option<f64>,
    pub ease: f64,
    pub interval_days: i64,
    pub due_at: Option<i64>,
    pub state: String,
    pub reviews: i64,
    pub lapses: i64,
    pub resume_step: i64,
    pub updated_at: i64,
}

impl Db {
    /// Import a validated course for one profile. Re-importing the same slug
    /// updates the course in place; lessons keep their ids by key.
    pub fn import_course(&self, profile_id: i64, course: &Course) -> Result<ImportSummary> {
        let errors = course.validate();
        if let Some(first) = errors.first() {
            bail!("{first}");
        }
        if course.lessons.len() > 512 {
            bail!("course has too many lessons");
        }
        let tx = self.conn.unchecked_transaction()?;
        let existing_course: Option<i64> = tx
            .query_row(
                "SELECT id FROM courses WHERE profile_id = ?1 AND slug = ?2
                 ORDER BY id LIMIT 1",
                params![profile_id, course.id],
                |r| r.get(0),
            )
            .optional()?;

        let (course_id, inserted, updated, removed, kept_progress) = match existing_course {
            Some(id) => {
                // Copy progress from any duplicate row of the same slug to the
                // surviving course before duplicates are removed.
                let duplicates: Vec<i64> = tx
                    .prepare(
                        "SELECT id FROM courses WHERE profile_id = ?1 AND slug = ?2 AND id != ?3",
                    )?
                    .query_map(params![profile_id, course.id, id], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;

                tx.execute(
                    "UPDATE courses
                     SET title = ?1, version = ?2, author = ?3, licence = ?4,
                         language = ?5, created = ?6, description = ?7,
                         content_hash = ?8, imported_at = ?9
                     WHERE id = ?10 AND profile_id = ?11",
                    params![
                        course.title,
                        course.version,
                        course.author,
                        course.licence,
                        course.language,
                        course.created,
                        course.description,
                        course_hash(course),
                        now(),
                        id,
                        profile_id,
                    ],
                )?;

                let existing_lessons: Vec<(i64, String)> = tx
                    .prepare("SELECT id, lesson_key FROM lessons WHERE course_id = ?1")?
                    .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let mut by_key: std::collections::HashMap<String, i64> = existing_lessons
                    .iter()
                    .filter(|(_, k)| !k.is_empty())
                    .map(|(id, k)| (k.clone(), *id))
                    .collect();
                let mut kept_ids: std::collections::HashSet<i64> = std::collections::HashSet::new();
                let mut inserted = 0usize;
                let mut updated = 0usize;
                let payloads: Vec<(String, Lesson)> = course
                    .lessons
                    .iter()
                    .map(|l| (payload_json(l), l.clone()))
                    .collect();
                for (ordinal, (payload, lesson)) in payloads.into_iter().enumerate() {
                    let ordinal = (ordinal + 1) as i64;
                    if let Some(lesson_id) = by_key.remove(&lesson.key) {
                        tx.execute(
                            "UPDATE lessons
                             SET ordinal = ?1, kind = ?2, title = ?3,
                                 payload_json = ?4, lesson_key = ?5
                             WHERE id = ?6",
                            params![
                                ordinal,
                                lesson.kind.key(),
                                lesson.title,
                                payload,
                                lesson.key,
                                lesson_id,
                            ],
                        )?;
                        kept_ids.insert(lesson_id);
                        updated += 1;
                    } else {
                        tx.execute(
                            "INSERT INTO lessons
                                (course_id, ordinal, kind, title, payload_json, lesson_key)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                            params![
                                id,
                                ordinal,
                                lesson.kind.key(),
                                lesson.title,
                                payload,
                                lesson.key,
                            ],
                        )?;
                        kept_ids.insert(tx.last_insert_rowid());
                        inserted += 1;
                    }
                }
                let mut removed = 0usize;
                for (lesson_id, _) in existing_lessons {
                    if !kept_ids.contains(&lesson_id) {
                        tx.execute("DELETE FROM lessons WHERE id = ?1", params![lesson_id])?;
                        removed += 1;
                    }
                }

                // Carry progress from duplicate course rows by lesson key.
                for dup in duplicates {
                    let donor: Vec<DonorProgress> = tx
                        .prepare(
                            "SELECT l.lesson_key, p.completed, p.score, p.updated_at, p.ease
                             FROM lesson_progress p JOIN lessons l ON l.id = p.lesson_id
                             WHERE l.course_id = ?1 AND p.profile_id = ?2
                               AND l.lesson_key != ''",
                        )?
                        .query_map(params![dup, profile_id], |r| {
                            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                        })?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    for (key, completed, score, updated_at, ease) in donor {
                        let target: Option<i64> = tx
                            .query_row(
                                "SELECT id FROM lessons WHERE course_id = ?1 AND lesson_key = ?2",
                                params![id, key],
                                |r| r.get(0),
                            )
                            .optional()?;
                        if let Some(target) = target {
                            let exists: bool = tx.query_row(
                                "SELECT EXISTS(SELECT 1 FROM lesson_progress
                                 WHERE profile_id = ?1 AND lesson_id = ?2)",
                                params![profile_id, target],
                                |r| r.get(0),
                            )?;
                            if !exists {
                                tx.execute(
                                    "INSERT INTO lesson_progress
                                        (profile_id, lesson_id, completed, score, updated_at, ease)
                                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                                    params![
                                        profile_id,
                                        target,
                                        completed as i64,
                                        score,
                                        updated_at.unwrap_or_else(now),
                                        ease.unwrap_or(2.5),
                                    ],
                                )?;
                            }
                        }
                    }
                    tx.execute(
                        "DELETE FROM courses WHERE id = ?1 AND profile_id = ?2",
                        params![dup, profile_id],
                    )?;
                }

                let kept_progress: i64 = tx.query_row(
                    "SELECT COUNT(*) FROM lesson_progress p
                     JOIN lessons l ON l.id = p.lesson_id
                     WHERE l.course_id = ?1 AND p.profile_id = ?2",
                    params![id, profile_id],
                    |r| r.get(0),
                )?;
                (id, inserted, updated, removed, kept_progress as usize)
            }
            None => {
                tx.execute(
                    "INSERT INTO courses
                        (profile_id, slug, title, version, author, licence,
                         language, created, description, content_hash, imported_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        profile_id,
                        course.id,
                        course.title,
                        course.version,
                        course.author,
                        course.licence,
                        course.language,
                        course.created,
                        course.description,
                        course_hash(course),
                        now(),
                    ],
                )?;
                let id = tx.last_insert_rowid();
                for (ordinal, lesson) in course.lessons.iter().enumerate() {
                    tx.execute(
                        "INSERT INTO lessons
                            (course_id, ordinal, kind, title, payload_json, lesson_key)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![
                            id,
                            (ordinal + 1) as i64,
                            lesson.kind.key(),
                            lesson.title,
                            payload_json(lesson),
                            lesson.key,
                        ],
                    )?;
                }
                (id, course.lessons.len(), 0, 0, 0)
            }
        };
        tx.commit()?;
        Ok(ImportSummary {
            course_id,
            inserted,
            updated,
            removed,
            kept_progress,
            title: course.title.clone(),
            version: course.version.clone(),
        })
    }

    /// Courses installed for this profile, newest first, with progress counts.
    pub fn list_courses(&self, profile_id: i64) -> Result<Vec<CourseRow>> {
        let now = now();
        let mut stmt = self.conn.prepare(
            "SELECT c.id, c.slug, c.title, COALESCE(c.author, ''), c.version,
                    COALESCE(c.language, 'en'), COALESCE(c.licence, ''),
                    COALESCE(c.description, ''), c.imported_at,
                    (SELECT COUNT(*) FROM lessons l WHERE l.course_id = c.id),
                    (SELECT COUNT(*) FROM lessons l
                     JOIN lesson_progress p ON p.lesson_id = l.id AND p.profile_id = c.profile_id
                     WHERE l.course_id = c.id AND p.completed = 1),
                    (SELECT COUNT(*) FROM lessons l
                     JOIN lesson_progress p ON p.lesson_id = l.id AND p.profile_id = c.profile_id
                     WHERE l.course_id = c.id AND p.due_at IS NOT NULL AND p.due_at <= ?2
                       AND p.completed = 1)
             FROM courses c
             WHERE c.profile_id = ?1
               AND c.id = (SELECT MIN(c2.id) FROM courses c2
                           WHERE c2.profile_id = c.profile_id AND c2.slug = c.slug)
             ORDER BY c.imported_at DESC, c.id DESC",
        )?;
        let rows = stmt
            .query_map(params![profile_id, now], |r| {
                Ok(CourseRow {
                    id: r.get(0)?,
                    slug: r.get(1)?,
                    title: r.get(2)?,
                    author: r.get(3)?,
                    version: r.get(4)?,
                    language: r.get(5)?,
                    licence: r.get(6)?,
                    description: r.get(7)?,
                    imported_at: r.get(8)?,
                    lesson_count: r.get(9)?,
                    completed_count: r.get(10)?,
                    due_count: r.get(11)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Delete one course owned by this profile. Returns false if it was not
    /// owned (or did not exist).
    pub fn delete_course(&self, profile_id: i64, course_id: i64) -> Result<bool> {
        let changed = self.conn.execute(
            "DELETE FROM courses WHERE id = ?1 AND profile_id = ?2",
            params![course_id, profile_id],
        )?;
        Ok(changed > 0)
    }

    /// Lessons of one owned course in course order, with progress joined.
    pub fn course_lessons(&self, profile_id: i64, course_id: i64) -> Result<Vec<LessonRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT l.id, l.lesson_key, l.ordinal, l.kind, l.title, l.payload_json,
                    COALESCE(p.completed, 0), p.score, p.due_at, p.updated_at
             FROM lessons l
             JOIN courses c ON c.id = l.course_id
             LEFT JOIN lesson_progress p
                ON p.lesson_id = l.id AND p.profile_id = c.profile_id
             WHERE l.course_id = ?2 AND c.profile_id = ?1
             ORDER BY l.ordinal, l.id",
        )?;
        let rows = stmt
            .query_map(params![profile_id, course_id], |r| {
                let key: String = r.get(1)?;
                let kind_text: String = r.get(3)?;
                let title: String = r.get(4)?;
                let payload: String = r.get(5)?;
                let payload = decode_lesson(&payload).unwrap_or_else(|_| Lesson {
                    key: key.clone(),
                    kind: LessonKind::from_key(&kind_text).unwrap_or_default(),
                    title: title.clone(),
                    ..Lesson::default()
                });
                Ok(LessonRow {
                    id: r.get(0)?,
                    key,
                    ordinal: r.get(2)?,
                    kind: LessonKind::from_key(&kind_text).unwrap_or(payload.kind),
                    title,
                    payload,
                    completed: r.get::<_, i64>(6)? != 0,
                    score: r.get(7)?,
                    due_at: r.get(8)?,
                    updated_at: r.get(9)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Map every lesson key of this profile to its lesson id.
    pub fn lesson_ids_by_key(&self, profile_id: i64) -> Result<std::collections::HashMap<String, i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT l.lesson_key, l.id
             FROM lessons l
             JOIN courses c ON c.id = l.course_id
             WHERE c.profile_id = ?1 AND l.lesson_key != ''",
        )?;
        let rows = stmt
            .query_map(params![profile_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<std::collections::HashMap<_, _>>>()?;
        Ok(rows)
    }

    /// One lesson owned by the profile, with progress.
    pub fn course_lesson(&self, profile_id: i64, lesson_id: i64) -> Result<Option<LessonRow>> {
        let all: Option<(i64,)> = self
            .conn
            .query_row(
                "SELECT c.id FROM lessons l JOIN courses c ON c.id = l.course_id
                 WHERE l.id = ?2 AND c.profile_id = ?1",
                params![profile_id, lesson_id],
                |r| Ok((r.get(0)?,)),
            )
            .optional()?;
        let Some((course_id,)) = all else {
            return Ok(None);
        };
        Ok(self
            .course_lessons(profile_id, course_id)?
            .into_iter()
            .find(|l| l.id == lesson_id))
    }

    /// The lesson to continue: the most recently touched incomplete lesson in
    /// an installed course, otherwise the first lesson not yet completed.
    pub fn continue_lesson(&self, profile_id: i64) -> Result<Option<(CourseRow, LessonRow)>> {
        let courses = self.list_courses(profile_id)?;
        let mut best: Option<(i64, CourseRow, LessonRow)> = None;
        for course in &courses {
            if course.lesson_count == 0 {
                continue;
            }
            let lessons = self.course_lessons(profile_id, course.id)?;
            let candidate = lessons
                .iter()
                .filter(|l| !l.completed && l.updated_at.is_some())
                .max_by_key(|l| l.updated_at.unwrap_or(0))
                .or_else(|| lessons.iter().find(|l| !l.completed))
                .or_else(|| lessons.last());
            if let Some(lesson) = candidate {
                let stamp = lesson.updated_at.unwrap_or(course.imported_at);
                if best.as_ref().is_none_or(|(s, _, _)| stamp > *s) {
                    best = Some((stamp, course.clone(), lesson.clone()));
                }
            }
        }
        Ok(best.map(|(_, c, l)| (c, l)))
    }

    /// Progress row for one owned lesson.
    pub fn lesson_progress(&self, profile_id: i64, lesson_id: i64) -> Result<Option<ProgressRow>> {
        let row = self
            .conn
            .query_row(
                "SELECT p.completed, p.score, p.ease, p.interval_days, p.due_at, p.state,
                        p.reviews, p.lapses, p.updated_at, p.resume_step
                 FROM lesson_progress p
                 JOIN lessons l ON l.id = p.lesson_id
                 JOIN courses c ON c.id = l.course_id
                 WHERE p.profile_id = ?1 AND p.lesson_id = ?2 AND c.profile_id = ?1",
                params![profile_id, lesson_id],
                |r| {
                    Ok(ProgressRow {
                        completed: r.get::<_, i64>(0)? != 0,
                        score: r.get(1)?,
                        ease: r.get(2)?,
                        interval_days: r.get(3)?,
                        due_at: r.get(4)?,
                        state: r.get(5)?,
                        reviews: r.get(6)?,
                        lapses: r.get(7)?,
                        updated_at: r.get(8)?,
                        resume_step: r.get(9)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Remember how far through a linear lesson the learner has stepped.
    pub fn save_lesson_position(&self, profile_id: i64, lesson_id: i64, step: i64) -> Result<bool> {
        let owned: bool = self.conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM lessons l JOIN courses c ON c.id = l.course_id
                WHERE l.id = ?2 AND c.profile_id = ?1
             )",
            params![profile_id, lesson_id],
            |r| r.get(0),
        )?;
        if !owned {
            return Ok(false);
        }
        self.conn.execute(
            "INSERT INTO lesson_progress
                (profile_id, lesson_id, completed, updated_at, resume_step)
             VALUES (?1, ?2, 0, ?3, ?4)
             ON CONFLICT(profile_id, lesson_id) DO UPDATE SET
                resume_step = excluded.resume_step",
            params![profile_id, lesson_id, now(), step.max(0)],
        )?;
        Ok(true)
    }

    /// Save lesson progress and SRS state, keeping an existing card when the
    /// caller only wants to mark a lesson complete.
    pub fn save_lesson_progress(
        &self,
        profile_id: i64,
        lesson_id: i64,
        completed: bool,
        score: Option<f64>,
        card: Option<&crate::learn::srs::SrsCard>,
    ) -> Result<bool> {
        let existing = self.lesson_progress(profile_id, lesson_id)?;
        // Ownership check: lesson_progress returns None for unowned lessons,
        // so check explicitly.
        let owned: bool = self.conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM lessons l JOIN courses c ON c.id = l.course_id
                WHERE l.id = ?2 AND c.profile_id = ?1
             )",
            params![profile_id, lesson_id],
            |r| r.get(0),
        )?;
        if !owned {
            return Ok(false);
        }
        let card = match card {
            Some(c) => c.clone(),
            None => match existing.as_ref() {
                Some(p) => crate::learn::srs::SrsCard::from_stored(
                    p.ease,
                    p.interval_days,
                    p.due_at,
                    &p.state,
                    p.reviews,
                    p.lapses,
                ),
                None => crate::learn::srs::SrsCard::default(),
            },
        };
        self.conn.execute(
            "INSERT INTO lesson_progress
                (profile_id, lesson_id, completed, score, updated_at,
                 ease, interval_days, due_at, state, reviews, lapses)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(profile_id, lesson_id) DO UPDATE SET
                completed = excluded.completed,
                score = COALESCE(excluded.score, lesson_progress.score),
                updated_at = excluded.updated_at,
                ease = excluded.ease,
                interval_days = excluded.interval_days,
                due_at = excluded.due_at,
                state = excluded.state,
                reviews = excluded.reviews,
                lapses = excluded.lapses",
            params![
                profile_id,
                lesson_id,
                completed as i64,
                score,
                now(),
                card.ease,
                card.interval_days as i64,
                card.due_at,
                card.state.as_db(),
                card.reviews as i64,
                card.lapses as i64,
            ],
        )?;
        Ok(true)
    }

    /// Lessons in installed courses that are due for review now.
    pub fn due_lessons(&self, profile_id: i64, now_ts: i64) -> Result<Vec<(CourseRow, LessonRow)>> {
        let courses = self.list_courses(profile_id)?;
        let now = now_ts;
        let mut out = Vec::new();
        for course in courses {
            for lesson in self.course_lessons(profile_id, course.id)? {
                if lesson.completed && lesson.due_at.is_some_and(|d| d <= now) {
                    out.push((course.clone(), lesson));
                }
            }
        }
        Ok(out)
    }

    /// Save one author draft (course JSON) for the profile.
    pub fn save_course_draft(
        &self,
        profile_id: i64,
        slug: &str,
        title: &str,
        payload_json: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO course_drafts (profile_id, slug, title, updated_at, payload_json)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(profile_id, slug) DO UPDATE SET
                title = excluded.title, updated_at = excluded.updated_at,
                payload_json = excluded.payload_json",
            params![profile_id, slug, title, now(), payload_json],
        )?;
        Ok(())
    }

    /// Drafts belonging to the profile, most recently edited first.
    pub fn list_course_drafts(&self, profile_id: i64) -> Result<Vec<DraftRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT slug, title, updated_at, payload_json FROM course_drafts
             WHERE profile_id = ?1 ORDER BY updated_at DESC, slug",
        )?;
        let rows = stmt
            .query_map(params![profile_id], |r| {
                Ok(DraftRow {
                    slug: r.get(0)?,
                    title: r.get(1)?,
                    updated_at: r.get(2)?,
                    payload_json: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Remove a draft owned by the profile.
    pub fn delete_course_draft(&self, profile_id: i64, slug: &str) -> Result<bool> {
        let changed = self.conn.execute(
            "DELETE FROM course_drafts WHERE profile_id = ?1 AND slug = ?2",
            params![profile_id, slug],
        )?;
        Ok(changed > 0)
    }
}

fn payload_json(lesson: &Lesson) -> String {
    serde_json::to_string(lesson).unwrap_or_else(|_| "{}".to_string())
}

/// Content hash matching the one written into the archive manifest, so the
/// database can show whether the stored copy still matches what was imported.
fn course_hash(course: &Course) -> String {
    let mut entries = std::collections::BTreeMap::new();
    for lesson in &course.lessons {
        entries.insert(
            format!("lessons/{}.pgn", lesson.key),
            crate::learn::course::lesson_to_pgn(lesson).into_bytes(),
        );
        if lesson.kind == LessonKind::Quiz || !lesson.quiz.is_empty() {
            entries.insert(
                format!("quizzes/{}.json", lesson.key),
                serde_json::to_vec_pretty(&lesson.quiz).unwrap_or_default(),
            );
        }
    }
    for (path, bytes) in &course.assets {
        entries.insert(format!("assets/{path}"), bytes.clone());
    }
    crate::learn::course::content_hash(&entries)
}

/// Parse a stored payload back into a Lesson; malformed rows are ignored by
/// the screen with a clear message rather than crashing the draw.
pub fn decode_lesson(payload: &str) -> Result<Lesson> {
    serde_json::from_str(payload).context("lesson payload is not valid JSON")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Db;
    use crate::learn::course::{Arrow, LessonKind, LessonMove, QuizItem};
    use crate::learn::srs::{self, SrsCard};

    fn db() -> Db {
        Db::open_in_memory().expect("db")
    }

    fn course(version: &str, keys: &[&str], quiz_answer: usize) -> Course {
        let lessons = keys
            .iter()
            .enumerate()
            .map(|(i, key)| {
                if i == 0 {
                    Lesson {
                        key: (*key).into(),
                        order: i as u32,
                        kind: LessonKind::FindMove,
                        title: "Find the move".into(),
                        answers: vec!["Nf3".into(), "g1f3".into()],
                        hint: Some("Develop.".into()),
                        explanation: Some("Nf3 controls the centre.".into()),
                        ..Lesson::default()
                    }
                } else if i == 1 {
                    Lesson {
                        key: (*key).into(),
                        order: i as u32,
                        kind: LessonKind::Quiz,
                        title: "Check".into(),
                        quiz: vec![QuizItem {
                            id: "q1".into(),
                            prompt: "Which?".into(),
                            choices: vec!["a".into(), "b".into(), "c".into()],
                            answers: vec![quiz_answer, 2],
                            explanation: "Because.".into(),
                        }],
                        ..Lesson::default()
                    }
                } else {
                    Lesson {
                        key: (*key).into(),
                        order: i as u32,
                        kind: LessonKind::Read,
                        title: "Read it".into(),
                        intro: "Text".into(),
                        moves: vec![LessonMove {
                            san: "e4".into(),
                            comment: "Centre".into(),
                            arrows: vec![Arrow {
                                colour: 'G',
                                from: shakmaty::Square::from_ascii(b"e2").unwrap(),
                                to: shakmaty::Square::from_ascii(b"e4").unwrap(),
                            }],
                            ..LessonMove::default()
                        }],
                        ..Lesson::default()
                    }
                }
            })
            .collect();
        Course {
            id: "upgrade-course".into(),
            title: "Upgrade".into(),
            author: "Tester".into(),
            version: version.into(),
            language: "en".into(),
            licence: "CC0".into(),
            created: "2026-12-17".into(),
            description: "Test course".into(),
            lessons,
            assets: Default::default(),
        }
    }

    #[test]
    fn import_list_delete_round_trip_and_profile_isolation() {
        let db = db();
        let alice = db.create_profile("Alice", "").unwrap();
        let bob = db.create_profile("Bob", "").unwrap();
        let c = course("1.0", &["intro", "quiz1", "extra"], 1);
        let summary = db.import_course(alice, &c).unwrap();
        assert_eq!(summary.inserted, 3);
        assert_eq!(summary.updated, 0);
        assert_eq!(summary.kept_progress, 0);

        let rows = db.list_courses(alice).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].lesson_count, 3);
        assert_eq!(rows[0].version, "1.0");

        // Bob sees nothing, and cannot delete Alice's course or lessons.
        assert!(db.list_courses(bob).unwrap().is_empty());
        assert!(!db.delete_course(bob, summary.course_id).unwrap());
        assert!(
            db.course_lessons(bob, summary.course_id)
                .unwrap()
                .is_empty()
        );
        let alice_lessons = db.course_lessons(alice, summary.course_id).unwrap();
        assert_eq!(alice_lessons.len(), 3);
        assert!(
            !db.save_lesson_progress(bob, alice_lessons[0].id, true, Some(100.0), None)
                .unwrap()
        );
        assert!(
            db.lesson_progress(bob, alice_lessons[0].id)
                .unwrap()
                .is_none()
        );

        assert!(db.delete_course(alice, summary.course_id).unwrap());
        assert!(db.list_courses(alice).unwrap().is_empty());
    }

    #[test]
    fn version_upgrade_keeps_progress_by_lesson_key() {
        let db = db();
        let alice = db.create_profile("Alice", "").unwrap();
        let v1 = course("1.0", &["intro", "quiz1", "extra"], 1);
        let first = db.import_course(alice, &v1).unwrap();
        let lessons = db.course_lessons(alice, first.course_id).unwrap();
        let quiz_id = lessons.iter().find(|l| l.key == "quiz1").unwrap().id;
        let intro_id = lessons[0].id;
        let card = srs::review(&SrsCard::default(), 4, 1_700_000_000);
        assert!(
            db.save_lesson_progress(alice, intro_id, true, Some(90.0), Some(&card))
                .unwrap()
        );
        assert!(
            db.save_lesson_progress(alice, quiz_id, true, Some(100.0), Some(&card))
                .unwrap()
        );

        // Version 2 keeps intro and quiz1, adds a new lesson and drops extra.
        let v2 = course("2.0", &["intro", "quiz1", "new"], 0);
        let second = db.import_course(alice, &v2).unwrap();
        assert_eq!(second.course_id, first.course_id);
        assert_eq!(second.updated, 2);
        assert_eq!(second.inserted, 1);
        assert_eq!(second.removed, 1);
        assert_eq!(second.kept_progress, 2);

        let rows = db.list_courses(alice).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].version, "2.0");
        assert_eq!(rows[0].lesson_count, 3);
        assert_eq!(rows[0].completed_count, 2);

        let upgraded = db.course_lessons(alice, first.course_id).unwrap();
        let intro = upgraded.iter().find(|l| l.key == "intro").unwrap();
        assert_eq!(intro.id, intro_id);
        assert!(intro.completed);
        assert_eq!(intro.score, Some(90.0));
        // The quiz item changed, the progress stayed.
        let quiz = upgraded.iter().find(|l| l.key == "quiz1").unwrap();
        assert_eq!(quiz.id, quiz_id);
        assert!(quiz.completed);
        assert_eq!(quiz.payload.quiz[0].answers, vec![0, 2]);
    }

    #[test]
    fn due_lessons_and_continue_use_stored_progress() {
        let db = db();
        let alice = db.create_profile("Alice", "").unwrap();
        let c = course("1.0", &["intro", "quiz1"], 1);
        let sum = db.import_course(alice, &c).unwrap();
        let lessons = db.course_lessons(alice, sum.course_id).unwrap();
        assert_eq!(
            db.continue_lesson(alice).unwrap().map(|(_, l)| l.key),
            Some("intro".to_string())
        );
        // Complete the first lesson with a due card in the past.
        let mut card = srs::review(&SrsCard::default(), 4, 1_000);
        card.due_at = Some(1);
        db.save_lesson_progress(alice, lessons[0].id, true, Some(100.0), Some(&card))
            .unwrap();
        let due = db.due_lessons(alice, 2_000_000_000).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].1.key, "intro");
        // Continue now picks the incomplete second lesson.
        let (_, next) = db.continue_lesson(alice).unwrap().unwrap();
        assert_eq!(next.key, "quiz1");
    }

    #[test]
    fn drafts_are_saved_listed_and_isolated() {
        let db = db();
        let alice = db.create_profile("Alice", "").unwrap();
        let bob = db.create_profile("Bob", "").unwrap();
        db.save_course_draft(alice, "draft-a", "Draft A", "{\"x\":1}")
            .unwrap();
        db.save_course_draft(alice, "draft-a", "Draft A2", "{\"x\":2}")
            .unwrap();
        db.save_course_draft(alice, "draft-b", "Draft B", "{}")
            .unwrap();
        let rows = db.list_course_drafts(alice).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().any(|r| r.title == "Draft A2"));
        assert!(db.list_course_drafts(bob).unwrap().is_empty());
        assert!(!db.delete_course_draft(bob, "draft-a").unwrap());
        assert!(db.delete_course_draft(alice, "draft-a").unwrap());
        assert_eq!(db.list_course_drafts(alice).unwrap().len(), 1);
    }
}
