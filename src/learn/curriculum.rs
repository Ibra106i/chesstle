//! Bundled endgame curriculum (F34, F45).
//!
//! The drill definitions in [`crate::learn::endgames`] also ship as a course
//! so every position is playable in the Lesson Player and visible in the Learn
//! hub. The course is seeded into each profile once; re-importing keeps
//! progress by lesson key.

use crate::data::Db;
use crate::learn::course::{Course, Lesson, LessonKind};
use crate::learn::endgames::{DRILLS, DrillMode, learner_colour};

/// Stable course id for the bundled endgame curriculum.
pub const ENDGAME_COURSE_ID: &str = "chesstle-endgames";
/// Intro lesson key; the drill lessons use their definition keys.
pub const INTRO_LESSON_KEY: &str = "endgame-intro";

/// Build the bundled endgame course from the shipped drill definitions.
pub fn endgame_course() -> Course {
    let mut lessons = Vec::new();
    lessons.push(Lesson {
        key: INTRO_LESSON_KEY.into(),
        order: 0,
        kind: LessonKind::Read,
        title: "How the endgame drills work".into(),
        intro: "These positions cover the basic mates, king and pawn play, the Lucena, Philidor and Vancura rook endings, a rook against a pawn on the seventh, a minor-piece ending and a queen against a pawn on the seventh. Play each one against perfect tablebase defence. A move that changes the result is marked as a mistake; slower winning moves report how many moves they lose against the best line.".into(),
        ..Lesson::default()
    });
    for (index, drill) in DRILLS.iter().enumerate() {
        let goal = match drill.mode {
            DrillMode::ConvertWin => "Win against perfect defence.",
            DrillMode::DefendDraw => "Hold the draw against perfect attacks.",
        };
        lessons.push(Lesson {
            key: drill.lesson_key.into(),
            order: (index + 1) as u32,
            kind: LessonKind::PlayItOut,
            title: drill.title.into(),
            fen: Some(drill.fen.into()),
            intro: format!("{} {}", drill.theme, drill.intro),
            goal: Some(goal.into()),
            player_colour: Some(learner_colour(drill.fen).into()),
            ..Lesson::default()
        });
    }
    Course {
        id: ENDGAME_COURSE_ID.into(),
        title: "Endgame drills: theory positions".into(),
        author: "Chesstle".into(),
        version: "1.0".into(),
        language: "en".into(),
        licence: "CC-BY-4.0".into(),
        created: "2026-12-17".into(),
        description: "The shipped endgame theory positions with tablebase defence.".into(),
        lessons,
        assets: Default::default(),
    }
}

/// Import the bundled course into a profile when it is not installed yet.
/// Runs inside a database job, so callers hand it a background `Db`.
pub fn ensure_curriculum(db: &Db, profile_id: i64) -> Result<bool, String> {
    let courses = db
        .list_courses(profile_id)
        .map_err(|e| format!("Could not list courses: {e}"))?;
    if courses.iter().any(|c| c.slug == ENDGAME_COURSE_ID) {
        return Ok(false);
    }
    db.import_course(profile_id, &endgame_course())
        .map_err(|e| format!("Could not install the endgame course: {e}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_course_validates_and_matches_drill_definitions() {
        let course = endgame_course();
        assert!(course.validate().is_empty(), "{:?}", course.validate());
        assert_eq!(course.lessons.len(), DRILLS.len() + 1);
        for drill in DRILLS {
            let lesson = course
                .lessons
                .iter()
                .find(|l| l.key == drill.lesson_key)
                .expect("drill lesson");
            assert_eq!(lesson.kind, LessonKind::PlayItOut);
            assert_eq!(lesson.fen.as_deref(), Some(drill.fen));
            assert_eq!(
                lesson.player_colour.as_deref(),
                Some(learner_colour(drill.fen))
            );
            assert!(lesson.goal.as_deref().is_some_and(|g| !g.is_empty()));
        }
        // Every lesson has a unique key and order.
        let mut keys = std::collections::BTreeSet::new();
        for (i, lesson) in course.lessons.iter().enumerate() {
            assert!(keys.insert(lesson.key.clone()));
            assert_eq!(lesson.order as usize, i);
        }
    }

    #[test]
    fn export_and_import_round_trip_the_bundled_course() {
        let course = endgame_course();
        let bytes = course.export().unwrap();
        let back = Course::import(&bytes).unwrap();
        assert_eq!(back.id, course.id);
        assert_eq!(back.lessons.len(), course.lessons.len());
        assert_eq!(back.lessons[1].key, course.lessons[1].key);
        assert_eq!(back.lessons[1].fen, course.lessons[1].fen);
    }

    #[test]
    fn ensure_curriculum_seeds_once_and_keeps_progress() {
        let db = Db::open_in_memory().expect("db");
        let profile = db.create_profile("Learner", "").unwrap();
        assert!(ensure_curriculum(&db, profile).unwrap());
        let courses = db.list_courses(profile).unwrap();
        assert_eq!(courses.len(), 1);
        assert_eq!(courses[0].slug, ENDGAME_COURSE_ID);
        let lessons = db.course_lessons(profile, courses[0].id).unwrap();
        let drill = lessons
            .iter()
            .find(|l| l.key == "drill-lucena")
            .expect("lucena lesson");
        let card = crate::learn::srs::SrsCard::default();
        db.save_lesson_progress(profile, drill.id, true, Some(1.0), Some(&card))
            .unwrap();
        // A second call does nothing and leaves progress alone.
        assert!(!ensure_curriculum(&db, profile).unwrap());
        let after = db.course_lessons(profile, courses[0].id).unwrap();
        let drill = after
            .iter()
            .find(|l| l.key == "drill-lucena")
            .expect("lucena lesson");
        assert!(drill.completed);
    }
}
