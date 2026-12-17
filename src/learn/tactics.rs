//! F43 tactics curriculum.
//!
//! One original lesson per Lichess tactical theme, stored as a plain content
//! file in `content/tactics/` and compiled into a Step 10 [`Course`] so it
//! plays in the Lesson Player and shows in the Learn hub. Each theme is taught
//! in four rating bands; a band unlocks when the previous one is mastered,
//! which the puzzle engine records in `puzzle_band_mastery`.

use crate::data::Db;
use crate::learn::course::{Course, Lesson, LessonKind};
use crate::learn::puzzles::{BAND_LABELS, band_label};

/// Stable course id for the bundled tactics curriculum.
pub const TACTICS_COURSE_ID: &str = "chesstle-tactics";
/// Word limit for a theme lesson body.
#[cfg(test)]
pub const LESSON_WORD_LIMIT: usize = 150;

/// One parsed theme content file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TacticTheme {
    pub slug: String,
    /// Lichess puzzle theme key this lesson covers.
    pub lichess: String,
    pub title: String,
    pub body: String,
}

/// The shipped content files, slug and text. Order is display order.
pub const THEME_FILES: [(&str, &str); 21] = [
    ("fork", include_str!("../../content/tactics/fork.md")),
    ("pin", include_str!("../../content/tactics/pin.md")),
    ("skewer", include_str!("../../content/tactics/skewer.md")),
    (
        "discovered_attack",
        include_str!("../../content/tactics/discovered_attack.md"),
    ),
    (
        "deflection",
        include_str!("../../content/tactics/deflection.md"),
    ),
    ("decoy", include_str!("../../content/tactics/decoy.md")),
    (
        "interference",
        include_str!("../../content/tactics/interference.md"),
    ),
    (
        "removing_the_defender",
        include_str!("../../content/tactics/removing_the_defender.md"),
    ),
    (
        "back_rank_mate",
        include_str!("../../content/tactics/back_rank_mate.md"),
    ),
    (
        "smothered_mate",
        include_str!("../../content/tactics/smothered_mate.md"),
    ),
    (
        "zwischenzug",
        include_str!("../../content/tactics/zwischenzug.md"),
    ),
    (
        "attraction",
        include_str!("../../content/tactics/attraction.md"),
    ),
    (
        "clearance",
        include_str!("../../content/tactics/clearance.md"),
    ),
    (
        "quiet_move",
        include_str!("../../content/tactics/quiet_move.md"),
    ),
    (
        "sacrifice",
        include_str!("../../content/tactics/sacrifice.md"),
    ),
    (
        "trapped_piece",
        include_str!("../../content/tactics/trapped_piece.md"),
    ),
    (
        "hanging_piece",
        include_str!("../../content/tactics/hanging_piece.md"),
    ),
    (
        "double_check",
        include_str!("../../content/tactics/double_check.md"),
    ),
    (
        "x_ray_attack",
        include_str!("../../content/tactics/x_ray_attack.md"),
    ),
    (
        "endgame_tactics",
        include_str!("../../content/tactics/endgame_tactics.md"),
    ),
    (
        "mate_in_n",
        include_str!("../../content/tactics/mate_in_n.md"),
    ),
];

/// Parse one content file: a small frontmatter block between `---` lines
/// (`slug`, `lichess`, `title`) followed by the lesson body.
pub fn parse_theme_file(slug: &str, text: &str) -> Option<TacticTheme> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let rest = text.strip_prefix("---\n")?;
    let (head, body) = rest.split_once("\n---\n")?;
    let mut parsed_slug = String::new();
    let mut lichess = String::new();
    let mut title = String::new();
    for line in head.lines() {
        let (key, value) = line.split_once(':')?;
        let value = value.trim();
        match key.trim() {
            "slug" => parsed_slug = value.to_string(),
            "lichess" => lichess = value.to_string(),
            "title" => title = value.to_string(),
            _ => {}
        }
    }
    let body = body.trim().to_string();
    if parsed_slug.is_empty() || lichess.is_empty() || title.is_empty() || body.is_empty() {
        return None;
    }
    if parsed_slug != slug {
        return None;
    }
    Some(TacticTheme {
        slug: parsed_slug,
        lichess,
        title,
        body,
    })
}

/// Every shipped theme, parsed from the embedded content files in order.
pub fn themes() -> Vec<TacticTheme> {
    THEME_FILES
        .iter()
        .filter_map(|(slug, text)| parse_theme_file(slug, text))
        .collect()
}

/// Look up a theme by its content slug (`fork`, `mate_in_n`).
/// Resolve any Lichess puzzle theme key (or content slug) to the curriculum
/// theme that covers it. Mate-in-N keys (`mateIn1`, `mate`, `mateIn3`) all map
/// to the mate-in-N lesson.
pub fn theme_for_lichess(key: &str) -> Option<TacticTheme> {
    let key = key.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    let list = themes();
    if let Some(found) = list
        .iter()
        .find(|t| t.slug == key || t.lichess.to_ascii_lowercase() == key)
    {
        return Some(found.clone());
    }
    const PREFIXES: [(&str, &str); 12] = [
        ("mate", "mate_in_n"),
        ("endgame", "endgame_tactics"),
        ("discovered", "discovered_attack"),
        ("backrank", "back_rank_mate"),
        ("xray", "x_ray_attack"),
        ("doublecheck", "double_check"),
        ("removing", "removing_the_defender"),
        ("smothered", "smothered_mate"),
        ("trapped", "trapped_piece"),
        ("hanging", "hanging_piece"),
        ("quiet", "quiet_move"),
        ("deflection", "deflection"),
    ];
    for (prefix, slug) in PREFIXES {
        if key.starts_with(prefix) {
            return list.into_iter().find(|t| t.slug == slug);
        }
    }
    None
}

/// What the learner should focus on in each band. The rating bounds come from
/// the puzzle engine so the curriculum and the puzzle selector agree.
pub fn band_focus(band: usize) -> &'static str {
    match band.min(3) {
        0 => "Spot the pattern one move ahead. Take your time and name the target before moving.",
        1 => "Find the forcing move and check every reply before you commit.",
        2 => "Calculate two or three moves deep and watch for quiet moves and sacrifices.",
        _ => "Combine ideas and calculate precisely, including the defender's best resource.",
    }
}

/// Lesson key for one theme in one band.
pub fn lesson_key(slug: &str, band: usize) -> String {
    format!("tactic-{slug}-band-{}", band.min(BAND_LABELS.len() - 1))
}

/// Build the bundled tactics course. Each theme contributes one Read lesson
/// per rating band, so every band is playable and carries its own key.
pub fn tactics_course() -> Course {
    let mut lessons = Vec::new();
    for (index, theme) in themes().into_iter().enumerate() {
        for band in 0..BAND_LABELS.len() {
            lessons.push(Lesson {
                key: lesson_key(&theme.slug, band),
                order: (index * BAND_LABELS.len() + band) as u32,
                kind: LessonKind::Read,
                title: format!("{}: {}", theme.title, band_label(band)),
                intro: format!("{}\n\nBand focus: {}", theme.body, band_focus(band)),
                ..Lesson::default()
            });
        }
    }
    Course {
        id: TACTICS_COURSE_ID.into(),
        title: "Tactics curriculum".into(),
        author: "Chesstle".into(),
        version: "1.0".into(),
        language: "en".into(),
        licence: "CC-BY-NC-SA-4.0".into(),
        created: "2026-12-17".into(),
        description: "Every Lichess tactical theme in four rating bands, with band mastery unlocking the next band.".into(),
        lessons,
        assets: Default::default(),
    }
}

/// Seed the tactics course into a profile once. Runs inside a database job.
pub fn ensure_tactics_curriculum(db: &Db, profile_id: i64) -> Result<bool, String> {
    let courses = db
        .list_courses(profile_id)
        .map_err(|e| format!("Could not list courses: {e}"))?;
    if courses.iter().any(|c| c.slug == TACTICS_COURSE_ID) {
        return Ok(false);
    }
    db.import_course(profile_id, &tactics_course())
        .map_err(|e| format!("Could not install the tactics course: {e}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shipped_theme_parses_and_is_under_the_word_limit() {
        let list = themes();
        assert_eq!(list.len(), THEME_FILES.len());
        let mut slugs = std::collections::BTreeSet::new();
        for (i, theme) in list.iter().enumerate() {
            assert_eq!(theme.slug, THEME_FILES[i].0);
            assert!(slugs.insert(theme.slug.clone()), "duplicate {}", theme.slug);
            let words = theme.body.split_whitespace().count();
            assert!(
                (40..LESSON_WORD_LIMIT).contains(&words),
                "{} has {words} words",
                theme.slug
            );
            assert!(
                !theme.body.contains('\u{2014}'),
                "em dash in {}",
                theme.slug
            );
        }
        for required in [
            "fork",
            "pin",
            "skewer",
            "discovered_attack",
            "deflection",
            "decoy",
            "interference",
            "removing_the_defender",
            "back_rank_mate",
            "smothered_mate",
            "zwischenzug",
            "attraction",
            "clearance",
            "quiet_move",
            "sacrifice",
            "trapped_piece",
            "hanging_piece",
            "double_check",
            "x_ray_attack",
            "endgame_tactics",
            "mate_in_n",
        ] {
            assert!(slugs.contains(required), "missing {required}");
        }
    }

    #[test]
    fn lichess_keys_and_mate_variants_resolve_to_curriculum_themes() {
        assert_eq!(theme_for_lichess("fork").unwrap().slug, "fork");
        assert_eq!(
            theme_for_lichess("discoveredAttack").unwrap().slug,
            "discovered_attack"
        );
        assert_eq!(
            theme_for_lichess("removingTheDefender").unwrap().slug,
            "removing_the_defender"
        );
        assert_eq!(theme_for_lichess("mate").unwrap().slug, "mate_in_n");
        assert_eq!(theme_for_lichess("mateIn1").unwrap().slug, "mate_in_n");
        assert_eq!(theme_for_lichess("mateIn2").unwrap().slug, "mate_in_n");
        assert_eq!(
            theme_for_lichess("endgame").unwrap().slug,
            "endgame_tactics"
        );
        assert!(theme_for_lichess("promotion").is_none());
        assert!(theme_for_lichess("").is_none());
    }

    #[test]
    fn bad_content_files_are_rejected() {
        assert!(parse_theme_file("fork", "no frontmatter").is_none());
        assert!(
            parse_theme_file(
                "fork",
                "---\nslug: other\nlichess: fork\ntitle: T\n---\nbody"
            )
            .is_none()
        );
        assert!(
            parse_theme_file("fork", "---\nslug: fork\nlichess: fork\ntitle: T\n---\n").is_none()
        );
    }

    #[test]
    fn tactics_course_validates_with_four_bands_per_theme() {
        let course = tactics_course();
        assert!(course.validate().is_empty(), "{:?}", course.validate());
        assert_eq!(course.lessons.len(), themes().len() * BAND_LABELS.len());
        for theme in themes() {
            for band in 0..BAND_LABELS.len() {
                let key = lesson_key(&theme.slug, band);
                let lesson = course
                    .lessons
                    .iter()
                    .find(|l| l.key == key)
                    .unwrap_or_else(|| panic!("missing {key}"));
                assert_eq!(lesson.kind, LessonKind::Read);
                assert!(lesson.intro.contains(&theme.body));
                assert!(lesson.title.contains(band_label(band)));
            }
        }
    }

    #[test]
    fn tactics_course_seeds_once_per_profile() {
        let db = Db::open_in_memory().expect("db");
        let profile = db.create_profile("Learner", "").unwrap();
        assert!(ensure_tactics_curriculum(&db, profile).unwrap());
        let courses = db.list_courses(profile).unwrap();
        assert_eq!(courses.len(), 1);
        assert_eq!(courses[0].slug, TACTICS_COURSE_ID);
        assert!(!ensure_tactics_curriculum(&db, profile).unwrap());
    }
}
