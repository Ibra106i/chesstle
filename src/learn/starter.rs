//! F49 starter content pack.
//!
//! A fresh install learns offline with no downloads: the opening library and
//! monthly tree pack, the Lichess starter puzzle pack and the three bundled
//! courses (endgame drills, tactics themes and the middle-game curriculum) all
//! ship in the build. This module records the components and their licences,
//! installs the courses into a profile and verifies the bundled files.

use std::collections::HashMap;

use crate::data::Db;
use crate::data::courses::CourseRow;

/// One shipped starter component and where it comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StarterComponent {
    pub id: &'static str,
    pub title: &'static str,
    pub source: &'static str,
    pub licence: &'static str,
    pub note: &'static str,
}

/// Every component that makes up the offline starter pack.
#[allow(dead_code)]
pub const STARTER_COMPONENTS: [StarterComponent; 6] = [
    StarterComponent {
        id: "opening-library",
        title: "Named opening lines",
        source: "lichess-org/chess-openings (a.tsv to e.tsv)",
        licence: "CC0-1.0",
        note: "Compiled into the binary from assets/openings.",
    },
    StarterComponent {
        id: "opening-tree",
        title: "Opening tree pack",
        source: "Lichess standard rated games 2013-01",
        licence: "CC0-1.0",
        note: "assets/openings/lichess_2013-01.sqlite, one-month sample.",
    },
    StarterComponent {
        id: "puzzles",
        title: "Starter puzzle pack",
        source: "Lichess open puzzle database",
        licence: "CC0-1.0",
        note: "assets/puzzles/lichess_db_puzzle.sqlite, 300,000 row SAMPLE.",
    },
    StarterComponent {
        id: "endgames",
        title: "Endgame drills course",
        source: "Chesstle, verified against Syzygy tablebases",
        licence: "CC-BY-4.0",
        note: "chesstle-endgames, intro plus eleven Play it out drills.",
    },
    StarterComponent {
        id: "tactics",
        title: "Tactics lessons",
        source: "Chesstle, content/tactics",
        licence: "CC-BY-NC-SA-4.0",
        note: "chesstle-tactics, 21 themes across four rating bands.",
    },
    StarterComponent {
        id: "middlegame",
        title: "Middle-game lessons",
        source: "Chesstle, content/middlegame",
        licence: "CC-BY-4.0",
        note: "chesstle-middlegame, structures, plans and strategy.",
    },
];

/// Stable course ids installed as part of the starter pack.
pub const STARTER_COURSES: [&str; 3] = [
    crate::learn::curriculum::ENDGAME_COURSE_ID,
    crate::learn::tactics::TACTICS_COURSE_ID,
    crate::learn::middlegame::MIDDLEGAME_COURSE_ID,
];

/// Install the bundled courses into a profile once. Runs on a worker.
pub fn install_starter_courses(db: &Db, profile_id: i64) -> Result<bool, String> {
    let a = crate::learn::curriculum::ensure_curriculum(db, profile_id)?;
    let b = crate::learn::tactics::ensure_tactics_curriculum(db, profile_id)?;
    let c = crate::learn::middlegame::ensure_middlegame_curriculum(db, profile_id)?;
    Ok(a || b || c)
}

/// What the bundled files currently hold, for verification and diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub struct BundledAssets {
    pub opening_lines: usize,
    pub opening_skipped: usize,
    pub opening_games: u64,
    pub opening_positions: i64,
    pub opening_moves: i64,
    pub puzzle_rows: u64,
    pub puzzle_label: String,
}

/// Read and check the bundled opening and puzzle assets.
#[allow(dead_code)]
pub fn bundled_assets() -> Result<BundledAssets, String> {
    let (rows, skipped) = crate::learn::library::EMBEDDED_TSV
        .iter()
        .map(|(_, text)| crate::learn::library::parse_tsv(text))
        .fold((Vec::new(), 0usize), |(mut all, bad), (mut part, b)| {
            all.append(&mut part);
            (all, bad + b)
        });
    let pack_path = crate::learn::opening_pack::find_bundled_pack()
        .ok_or_else(|| "bundled opening tree pack is missing".to_string())?;
    let conn = rusqlite::Connection::open_with_flags(
        &pack_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("could not open the opening tree pack: {e}"))?;
    let mut stmt = conn
        .prepare("SELECT key, value FROM pack_meta")
        .map_err(|e| format!("could not read opening tree metadata: {e}"))?;
    let meta: HashMap<String, String> = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| format!("could not read opening tree metadata: {e}"))?
        .collect::<rusqlite::Result<_>>()
        .map_err(|e| format!("could not read opening tree metadata: {e}"))?;
    let opening_games = meta
        .get("games_included")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let opening_positions: i64 = conn
        .query_row("SELECT COUNT(*) FROM pack_positions", [], |r| r.get(0))
        .map_err(|e| format!("could not count opening positions: {e}"))?;
    let opening_moves: i64 = conn
        .query_row("SELECT COUNT(*) FROM pack_moves", [], |r| r.get(0))
        .map_err(|e| format!("could not count opening moves: {e}"))?;
    if opening_positions == 0 || opening_moves == 0 || opening_games == 0 {
        return Err("bundled opening tree pack is empty".into());
    }
    let puzzle_path = crate::data::puzzles::find_bundled_pack()
        .ok_or_else(|| "bundled puzzle pack is missing".to_string())?;
    let meta = crate::data::puzzles::read_pack_meta(&puzzle_path)
        .map_err(|e| format!("could not read puzzle pack metadata: {e}"))?;
    if meta.rows == 0 {
        return Err("bundled puzzle pack is empty".into());
    }
    Ok(BundledAssets {
        opening_lines: rows.len(),
        opening_skipped: skipped,
        opening_games,
        opening_positions,
        opening_moves,
        puzzle_rows: meta.rows,
        puzzle_label: meta.label,
    })
}

/// The starter courses installed for a profile, sorted by course id.
#[allow(dead_code)]
pub fn installed_courses(db: &Db, profile_id: i64) -> Result<Vec<CourseRow>, String> {
    let courses = db
        .list_courses(profile_id)
        .map_err(|e| format!("could not list courses: {e}"))?;
    let mut starter: Vec<CourseRow> = courses
        .into_iter()
        .filter(|c| STARTER_COURSES.contains(&c.slug.as_str()))
        .collect();
    starter.sort_by(|a, b| a.slug.cmp(&b.slug));
    Ok(starter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_manifest_lists_every_component_with_a_licence() {
        for component in STARTER_COMPONENTS {
            assert!(!component.id.is_empty());
            assert!(!component.title.is_empty());
            assert!(!component.source.is_empty());
            assert!(!component.licence.is_empty(), "{}", component.id);
        }
        assert_eq!(STARTER_COMPONENTS.len(), 6);
        assert_eq!(STARTER_COURSES.len(), 3);
    }

    #[test]
    fn bundled_assets_are_present_and_readable() {
        let assets = bundled_assets().expect("bundled starter assets");
        assert!(assets.opening_lines > 3000, "{}", assets.opening_lines);
        assert_eq!(assets.opening_skipped, 0);
        assert!(assets.opening_games > 100_000, "{}", assets.opening_games);
        assert!(
            assets.opening_positions > 1000,
            "{}",
            assets.opening_positions
        );
        assert!(assets.opening_moves > 2000, "{}", assets.opening_moves);
        assert!(assets.puzzle_rows >= 300_000, "{}", assets.puzzle_rows);
        assert!(!assets.puzzle_label.is_empty());
    }

    #[test]
    fn a_fresh_profile_gets_the_whole_starter_pack_offline() {
        let db = Db::open_in_memory().expect("in-memory db");
        let profile = db.create_profile("Starter", "").unwrap();
        assert!(install_starter_courses(&db, profile).unwrap());
        // Second call is a no-op and keeps lesson ids.
        assert!(!install_starter_courses(&db, profile).unwrap());
        let courses = installed_courses(&db, profile).unwrap();
        assert_eq!(courses.len(), 3);
        let by_slug = |slug: &str| {
            courses
                .iter()
                .find(|c| c.slug == slug)
                .unwrap_or_else(|| panic!("missing {slug}"))
        };
        assert_eq!(
            by_slug(crate::learn::curriculum::ENDGAME_COURSE_ID).lesson_count,
            (crate::learn::endgames::DRILLS.len() + 1) as i64
        );
        assert_eq!(
            by_slug(crate::learn::tactics::TACTICS_COURSE_ID).lesson_count,
            (crate::learn::tactics::THEME_FILES.len() * 4) as i64
        );
        assert_eq!(
            by_slug(crate::learn::middlegame::MIDDLEGAME_COURSE_ID).lesson_count,
            crate::learn::middlegame::middlegame_course().lessons.len() as i64
        );
        for course in &courses {
            assert!(course.lesson_count > 0, "{}", course.slug);
            assert!(!course.licence.is_empty(), "{}", course.slug);
        }
        // The bundle check makes no network request: every file is local.
        let assets = bundled_assets().unwrap();
        assert!(assets.puzzle_rows >= 300_000);
    }
}
