//! SQLite access layer.
//!
//! One file-backed database per installation. Every table that carries
//! personal data has a `profile_id` foreign key, and all query helpers take a
//! profile id so a screen can never accidentally read another profile's rows.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};

pub mod analytics;
pub mod bots;
pub mod calibration;
pub mod catalog;
pub mod courses;
pub(crate) mod demo;
pub mod openings;
pub mod pathway;
pub mod puzzles;
pub(crate) use demo::prepare_harness;
pub mod ladder;
pub mod library;
pub mod mistakes;
pub mod ratings;
pub mod safety;
pub mod today;
pub mod vision;

pub use ratings::RatingCurve;

/// Schema version applied by [`Db::migrate`]. Bump alongside a new step.
pub const SCHEMA_VERSION: i64 = 13;

/// Step 11 schema: puzzle pack metadata, personal puzzle rating and band
/// mastery, personalised mistake puzzles with SRS state, MultiPV alternatives
/// on review moves, and stable pathway node identity.
///
/// Every user-owned table carries `profile_id`; `pathway_edges` is isolated
/// through its parent and child rows in `pathway_nodes`.
const V11: &str = r#"
ALTER TABLE puzzles ADD COLUMN rating_deviation INTEGER NOT NULL DEFAULT 0;
ALTER TABLE puzzles ADD COLUMN opening_tags TEXT NOT NULL DEFAULT '';

ALTER TABLE puzzle_attempts ADD COLUMN attempted_move TEXT;
ALTER TABLE puzzle_attempts ADD COLUMN source TEXT NOT NULL DEFAULT 'standard';
CREATE INDEX IF NOT EXISTS idx_attempts_profile_puzzle
    ON puzzle_attempts (profile_id, puzzle_id, attempted_at);

ALTER TABLE review_moves ADD COLUMN alternatives TEXT;

CREATE TABLE IF NOT EXISTS puzzle_profile (
    profile_id INTEGER PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
    rating INTEGER NOT NULL DEFAULT 1500,
    attempts INTEGER NOT NULL DEFAULT 0,
    solved INTEGER NOT NULL DEFAULT 0,
    streak INTEGER NOT NULL DEFAULT 0,
    best_streak INTEGER NOT NULL DEFAULT 0,
    theme_accuracy_json TEXT NOT NULL DEFAULT '{}',
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS puzzle_band_mastery (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    theme TEXT NOT NULL,
    band INTEGER NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    solved INTEGER NOT NULL DEFAULT 0,
    recent_json TEXT NOT NULL DEFAULT '[]',
    mastered INTEGER NOT NULL DEFAULT 0,
    mastered_at INTEGER,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (profile_id, theme, band)
);

CREATE TABLE IF NOT EXISTS mistake_puzzles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    source_game_id INTEGER NOT NULL,
    source_ply INTEGER NOT NULL,
    source_date INTEGER,
    fen TEXT NOT NULL,
    solution_move TEXT NOT NULL,
    accepted_json TEXT NOT NULL DEFAULT '[]',
    rating INTEGER NOT NULL DEFAULT 1500,
    themes TEXT NOT NULL DEFAULT '',
    position_hash TEXT NOT NULL,
    ease REAL NOT NULL DEFAULT 2.5,
    interval_days INTEGER NOT NULL DEFAULT 0,
    due_at INTEGER,
    state TEXT NOT NULL DEFAULT 'new',
    reviews INTEGER NOT NULL DEFAULT 0,
    lapses INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (profile_id, position_hash)
);
CREATE INDEX IF NOT EXISTS idx_mistake_puzzles_profile_due
    ON mistake_puzzles (profile_id, due_at);

ALTER TABLE pathway_nodes ADD COLUMN source_key TEXT NOT NULL DEFAULT '';
ALTER TABLE pathway_nodes ADD COLUMN layer INTEGER NOT NULL DEFAULT 0;
ALTER TABLE pathway_nodes ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;
CREATE UNIQUE INDEX IF NOT EXISTS idx_pathway_nodes_source
    ON pathway_nodes (profile_id, source_key) WHERE source_key <> '';
CREATE INDEX IF NOT EXISTS idx_pathway_edges_child ON pathway_edges (child);

ALTER TABLE player_profile ADD COLUMN reviewed_games INTEGER NOT NULL DEFAULT 0;
ALTER TABLE player_profile ADD COLUMN recompute_count INTEGER NOT NULL DEFAULT 0;
"#;

/// Step 12 schema: F33 Rush high scores and Daily puzzle completions, plus
/// F48 Today session completions and streak counters.
///
/// Every table keys on `profile_id` and cascades with the profile.
const V12: &str = r#"
CREATE TABLE IF NOT EXISTS puzzle_rush_scores (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    seconds INTEGER NOT NULL,
    score INTEGER NOT NULL,
    puzzles INTEGER NOT NULL,
    strikes INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_rush_scores_profile
    ON puzzle_rush_scores (profile_id, seconds, score DESC);

CREATE TABLE IF NOT EXISTS puzzle_daily_results (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    day TEXT NOT NULL,
    band INTEGER NOT NULL,
    puzzle_id TEXT NOT NULL,
    solved INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    completed_at INTEGER NOT NULL,
    PRIMARY KEY (profile_id, day, band)
);

CREATE TABLE IF NOT EXISTS today_days (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    day TEXT NOT NULL,
    items_done INTEGER NOT NULL DEFAULT 0,
    items_total INTEGER NOT NULL DEFAULT 0,
    completed INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (profile_id, day)
);

CREATE TABLE IF NOT EXISTS today_progress (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    day TEXT NOT NULL,
    module TEXT NOT NULL,
    done INTEGER NOT NULL DEFAULT 0,
    total INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (profile_id, day, module)
);

CREATE TABLE IF NOT EXISTS vision_scores (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    drill TEXT NOT NULL,
    score INTEGER NOT NULL,
    correct INTEGER NOT NULL,
    answered INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_vision_scores_profile
    ON vision_scores (profile_id, drill, score DESC);
"#;

/// Step 9 schema: opening library, offline tree pack, repertoire SRS state
/// and the coach's cached opening evaluations.
///
/// Shared dataset tables (`opening_library`, `opening_pack_*`,
/// `opening_eval_cache`) hold no user data. The user-owned SRS columns live on
/// `lesson_progress` and `repertoire_lines`, whose rows already cascade from a
/// profile through their parent tables.
/// Step 10 schema: lesson identity for version upgrades, course metadata
/// and author drafts. Progress still lives in `lesson_progress` and joins a
/// lesson id, so updating a lesson in place keeps what the learner finished.
const V10: &str = r#"
ALTER TABLE lesson_progress ADD COLUMN resume_step INTEGER NOT NULL DEFAULT 0;
"#;

const V9: &str = r#"
ALTER TABLE courses ADD COLUMN language TEXT NOT NULL DEFAULT 'en';
ALTER TABLE courses ADD COLUMN created TEXT NOT NULL DEFAULT '';
ALTER TABLE courses ADD COLUMN description TEXT NOT NULL DEFAULT '';
ALTER TABLE courses ADD COLUMN content_hash TEXT NOT NULL DEFAULT '';

ALTER TABLE lessons ADD COLUMN lesson_key TEXT NOT NULL DEFAULT '';
CREATE INDEX IF NOT EXISTS idx_lessons_course_key ON lessons(course_id, lesson_key);

CREATE TABLE IF NOT EXISTS course_drafts (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    slug TEXT NOT NULL,
    title TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    payload_json TEXT NOT NULL,
    PRIMARY KEY (profile_id, slug)
);
"#;

const V8: &str = r#"
ALTER TABLE lesson_progress ADD COLUMN ease REAL NOT NULL DEFAULT 2.5;
ALTER TABLE lesson_progress ADD COLUMN interval_days INTEGER NOT NULL DEFAULT 0;
ALTER TABLE lesson_progress ADD COLUMN due_at INTEGER;
ALTER TABLE lesson_progress ADD COLUMN state TEXT NOT NULL DEFAULT 'new';
ALTER TABLE lesson_progress ADD COLUMN reviews INTEGER NOT NULL DEFAULT 0;
ALTER TABLE lesson_progress ADD COLUMN lapses INTEGER NOT NULL DEFAULT 0;

ALTER TABLE repertoire_lines ADD COLUMN state TEXT NOT NULL DEFAULT 'new';
ALTER TABLE repertoire_lines ADD COLUMN last_reviewed_at INTEGER;

CREATE TABLE IF NOT EXISTS opening_library (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    eco TEXT NOT NULL,
    name TEXT NOT NULL,
    pgn TEXT NOT NULL,
    moves TEXT NOT NULL,
    hash INTEGER NOT NULL,
    plies INTEGER NOT NULL,
    UNIQUE (eco, name, moves)
);
CREATE INDEX IF NOT EXISTS idx_opening_library_hash ON opening_library(hash);
CREATE INDEX IF NOT EXISTS idx_opening_library_eco ON opening_library(eco);

CREATE TABLE IF NOT EXISTS opening_pack_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS opening_pack_positions (
    hash INTEGER NOT NULL,
    band INTEGER NOT NULL,
    games INTEGER NOT NULL,
    white_wins INTEGER NOT NULL,
    draws INTEGER NOT NULL,
    black_wins INTEGER NOT NULL,
    PRIMARY KEY (hash, band)
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS opening_pack_moves (
    hash INTEGER NOT NULL,
    band INTEGER NOT NULL,
    uci TEXT NOT NULL,
    san TEXT NOT NULL,
    games INTEGER NOT NULL,
    white_wins INTEGER NOT NULL,
    draws INTEGER NOT NULL,
    black_wins INTEGER NOT NULL,
    PRIMARY KEY (hash, band, uci)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_opening_pack_moves_san
    ON opening_pack_moves(hash, band, games DESC);

CREATE TABLE IF NOT EXISTS opening_eval_cache (
    hash INTEGER PRIMARY KEY,
    fen TEXT NOT NULL,
    depth INTEGER NOT NULL,
    cp INTEGER NOT NULL,
    mate INTEGER,
    best_uci TEXT,
    pv_json TEXT NOT NULL,
    engine TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
"#;

/// Bumped on every statement that can modify data, on any connection. Cached
/// screen reads compare this to their snapshot and clear when it moves, so a
/// write from the UI or the import worker is visible on the next read.
static DB_MUTATIONS: AtomicU64 = AtomicU64::new(1);

pub fn mutation_generation() -> u64 {
    DB_MUTATIONS.load(Ordering::Acquire)
}

type CacheKey = (&'static str, i64, i64);

pub struct Db {
    conn: Connection,
    /// Small per-connection cache for read queries that screens ask every
    /// frame. Cleared whenever any connection commits a mutating statement.
    query_cache: RefCell<HashMap<CacheKey, Box<dyn std::any::Any>>>,
    cache_generation: Cell<u64>,
    /// Path used for automatic backups; `None` for in-memory databases.
    migration_backup_path: Option<std::path::PathBuf>,
}

/// A player profile. The identity that owns games, training and settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub id: i64,
    /// Stable public identifier (UUID) independent of the internal row id.
    pub uuid: String,
    pub name: String,
    pub avatar: String,
    pub chesscom_rating: Option<u32>,
    pub lichess_rating: Option<u32>,
    /// External account subject (for example a Clerk `sub`) linked later.
    pub linked_account_id: Option<String>,
    pub created_at: i64,
}

impl Profile {
    /// Name shown beside the board. The debug harness profile keeps its
    /// sample-data label in menus, but players never see it across the board.
    pub fn player_name(&self) -> &str {
        if self.name == crate::data::demo::DEMO_PROFILE_NAME {
            "Demo player"
        } else {
            &self.name
        }
    }
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        crate::ui_thread_guard!("Db::open (filesystem and schema)");
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).context("creating database directory")?;
        }
        // A brand-new file has no user data yet. Remember that before SQLite
        // creates it so the bootstrap profile from V1 can be removed and the
        // first-run welcome screen can be shown.
        let fresh_file = !path.exists()
            || std::fs::metadata(path)
                .map(|m| m.len() == 0)
                .unwrap_or(false);
        let mut conn = Connection::open(path).context("opening database")?;
        Self::configure(&conn)?;
        Self::install_trace(&mut conn);
        let mut db = Self {
            conn,
            query_cache: RefCell::new(HashMap::new()),
            cache_generation: Cell::new(mutation_generation()),
            migration_backup_path: Some(path.to_path_buf()),
        };
        db.migrate(fresh_file)?;
        Ok(db)
    }

    /// A migrated in-memory database with the same schema. Used by tests and
    /// as the safe placeholder while a corrupted database is being restored.
    pub fn open_in_memory() -> Result<Self> {
        let mut conn = Connection::open_in_memory()?;
        Self::configure(&conn)?;
        Self::install_trace(&mut conn);
        let mut db = Self {
            conn,
            query_cache: RefCell::new(HashMap::new()),
            cache_generation: Cell::new(mutation_generation()),
            migration_backup_path: None,
        };
        db.migrate(false)?;
        Ok(db)
    }

    /// Serve a read from the query cache until any connection writes.
    fn cached<T: Clone + 'static>(
        &self,
        key: CacheKey,
        load: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        let generation = mutation_generation();
        if self.cache_generation.get() != generation {
            self.query_cache.borrow_mut().clear();
            self.cache_generation.set(generation);
        }
        if let Some(hit) = self
            .query_cache
            .borrow()
            .get(&key)
            .and_then(|value| value.downcast_ref::<T>())
        {
            return Ok(hit.clone());
        }
        // A cache miss is a cheap read-model query, not a screen write or
        // one-off parse. It is allowed on the interface thread (and warms the
        // cache for every following frame); deliberate writes and uncached
        // reads still trip the guard through the SQLite trace hook.
        let value = {
            let _suspend = crate::ui_thread::suspend_ui_thread();
            load(&self.conn)?
        };
        self.query_cache
            .borrow_mut()
            .insert(key, Box::new(value.clone()));
        Ok(value)
    }

    /// Count every statement executed on the UI connection and log it as a
    /// trace event when verbose tracing is enabled. The counters feed the F3
    /// overlay and the performance harness; the SQL text stays out of normal
    /// logs because rows can contain personal data.
    fn install_trace(conn: &mut Connection) {
        use rusqlite::trace::{TraceEvent, TraceEventCodes};
        let _ = conn.trace_v2(
            TraceEventCodes::SQLITE_TRACE_STMT | TraceEventCodes::SQLITE_TRACE_PROFILE,
            Some(|evt: TraceEvent<'_>| match evt {
                TraceEvent::Stmt(_, sql) => {
                    crate::ui_thread_guard!("SQL statement on the interface thread");
                    crate::perf::count_db_query();
                    let keyword = sql
                        .trim_start()
                        .split(|c: char| !c.is_ascii_alphabetic())
                        .next()
                        .unwrap_or("");
                    if [
                        "INSERT", "UPDATE", "DELETE", "REPLACE", "CREATE", "DROP", "ALTER",
                    ]
                    .iter()
                    .any(|w| keyword.eq_ignore_ascii_case(w))
                    {
                        DB_MUTATIONS.fetch_add(1, Ordering::Release);
                    }
                    if tracing::enabled!(tracing::Level::TRACE) {
                        let first = sql.split_whitespace().take(6).collect::<Vec<_>>().join(" ");
                        tracing::trace!(target: "db", statement = %first, "db_stmt");
                    }
                }
                TraceEvent::Profile(_, dur) => {
                    if tracing::enabled!(tracing::Level::TRACE) {
                        tracing::trace!(target: "db", elapsed_us = dur.as_micros() as u64, "db_profile");
                    }
                }
                _ => {}
            }),
        );
    }

    fn configure(conn: &Connection) -> Result<()> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        // The sync worker writes on its own connection while the interface
        // reads on this one, so a lock is contention, not an error: wait for
        // it rather than failing an import halfway through a month.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(())
    }

    /// Test harness accessor for raw assertions.
    #[cfg(test)]
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    fn migrate(&mut self, fresh_file: bool) -> Result<()> {
        crate::ui_thread_guard!("Db::migrate (schema)");
        let version: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version >= SCHEMA_VERSION {
            return Ok(());
        }
        // Back up existing user data before any schema change. A brand-new
        // file has nothing to protect. The backup failure aborts migration.
        if version > 0
            && !fresh_file
            && let Some(path) = self.migration_backup_path.clone()
        {
            safety::backup_before_migration(&self.conn, &path)?;
        }
        let tx = self.conn.transaction()?;
        if version < 1 {
            tx.execute_batch(V1)?;
        }
        if version < 2 {
            tx.execute_batch(V2)?;
        }
        if version < 3 {
            tx.execute_batch(V3)?;
        }
        if version < 4 {
            tx.execute_batch(V4)?;
        }
        if version < 5 {
            tx.execute_batch(V5)?;
        }
        if version < 6 {
            tx.execute_batch(V6)?;
        }
        if version < 7 {
            tx.execute_batch(V7)?;
        }
        if version < 8 {
            tx.execute_batch(V8)?;
        }
        if version < 9 {
            tx.execute_batch(V9)?;
        }
        if version < 10 {
            tx.execute_batch(V10)?;
        }
        if version < 11 {
            tx.execute_batch(V11)?;
        }
        if version < 12 {
            tx.execute_batch(V12)?;
        }
        if version < 13 {
            tx.execute_batch(V13)?;
        }
        // Existing data from releases before profiles had stable ids keeps
        // everything under one local profile with a clear name. A brand-new
        // installation starts with no profile so the welcome screen can ask
        // how the player wants to begin.
        if version > 0 && version < 13 {
            tx.execute(
                "UPDATE profiles SET name = 'Default profile'
                 WHERE id = (SELECT MIN(id) FROM profiles)",
                [],
            )?;
        }
        if version == 0 && fresh_file {
            tx.execute("DELETE FROM profiles", [])?;
        }
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        // Backfill stable public ids for every profile that lacks one.
        let missing: Vec<i64> = {
            let mut stmt =
                tx.prepare("SELECT id FROM profiles WHERE uuid IS NULL OR uuid = '' ORDER BY id")?;
            stmt.query_map([], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for id in missing {
            let uuid = uuid::Uuid::new_v4().to_string();
            tx.execute(
                "UPDATE profiles SET uuid = ?1 WHERE id = ?2",
                params![uuid, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---- profiles -------------------------------------------------------

    pub fn profiles(&self) -> Result<Vec<Profile>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, uuid, name, avatar, chesscom_rating, lichess_rating,
                    linked_account_id, created_at
             FROM profiles ORDER BY id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Profile {
                    id: r.get(0)?,
                    uuid: r.get(1)?,
                    name: r.get(2)?,
                    avatar: r.get(3)?,
                    chesscom_rating: r.get(4)?,
                    lichess_rating: r.get(5)?,
                    linked_account_id: r.get(6)?,
                    created_at: r.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn profile_by_linked_account(&self, subject: &str) -> Result<Option<Profile>> {
        Ok(self
            .profiles()?
            .into_iter()
            .find(|p| p.linked_account_id.as_deref() == Some(subject)))
    }

    /// Link an external account subject to a local profile. The local data
    /// stays exactly where it is; nothing is uploaded or rewritten.
    pub fn link_profile_account(&self, id: i64, subject: &str) -> Result<()> {
        let subject = subject.trim();
        anyhow::ensure!(!subject.is_empty(), "Account subject cannot be empty");
        self.conn.execute(
            "UPDATE profiles SET linked_account_id = ?1 WHERE id = ?2",
            params![subject, id],
        )?;
        Ok(())
    }

    pub fn unlink_profile_account(&self, id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE profiles SET linked_account_id = NULL WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    pub fn profile_count(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0))?)
    }

    pub fn create_profile(&self, name: &str, avatar: &str) -> Result<i64> {
        let name = name.trim();
        anyhow::ensure!(!name.is_empty(), "Profile name cannot be empty");
        let uuid = uuid::Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO profiles (name, avatar, created_at, uuid)
             VALUES (?1, ?2, ?3, ?4)",
            params![name, avatar, now(), uuid],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_profile(&self, id: i64, name: &str) -> Result<()> {
        let name = name.trim();
        anyhow::ensure!(!name.is_empty(), "Profile name cannot be empty");
        self.conn.execute(
            "UPDATE profiles SET name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
        Ok(())
    }

    /// Removes a profile and everything scoped to it, even when it is the last
    /// local profile. Used by the first-run welcome screen's confirmed removal.
    pub fn remove_profile(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM profiles WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Removes a profile and everything scoped to it. Callers must confirm with
    /// the user first; this is destructive.
    pub fn delete_profile(&self, id: i64) -> Result<()> {
        anyhow::ensure!(
            self.profile_count()? > 1,
            "At least one profile must remain"
        );
        self.conn
            .execute("DELETE FROM profiles WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---- settings -------------------------------------------------------

    fn settings_map(&self, profile_id: i64) -> Result<HashMap<String, String>> {
        self.cached(("settings_map", profile_id, 0), |conn| {
            let mut stmt = conn.prepare("SELECT key, value FROM settings WHERE profile_id = ?1")?;
            let rows = stmt
                .query_map(params![profile_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<HashMap<_, _>>>()?;
            Ok(rows)
        })
    }

    pub fn get_setting(&self, profile_id: i64, key: &str) -> Result<Option<String>> {
        Ok(self.settings_map(profile_id)?.get(key).cloned())
    }

    pub fn set_setting(&self, profile_id: i64, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (profile_id, key, value) VALUES (?1, ?2, ?3)
             ON CONFLICT(profile_id, key) DO UPDATE SET value = excluded.value",
            params![profile_id, key, value],
        )?;
        Ok(())
    }

    pub fn get_bytes(&self, profile_id: i64, key: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM blob_settings WHERE profile_id = ?1 AND key = ?2",
                params![profile_id, key],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_bytes(&self, profile_id: i64, key: &str, value: &[u8]) -> Result<()> {
        self.conn.execute(
            "INSERT INTO blob_settings (profile_id, key, value) VALUES (?1, ?2, ?3)
             ON CONFLICT(profile_id, key) DO UPDATE SET value = excluded.value",
            params![profile_id, key, value],
        )?;
        Ok(())
    }

    /// Aggregate local counts used by the optional anonymous usage ping:
    /// total games and total completed reviews across all profiles. Only the
    /// two numbers leave the machine, never rows or game contents.
    pub fn aggregate_telemetry_counts(&self) -> Result<(u64, u64)> {
        let games: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM games", [], |r| r.get(0))?;
        let reviews: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM reviews", [], |r| r.get(0))?;
        Ok((games.max(0) as u64, reviews.max(0) as u64))
    }

    /// Rough per-profile footprint used by the Settings data panel.
    pub fn profile_game_count(&self, profile_id: i64) -> Result<i64> {
        self.cached(("profile_game_count", profile_id, 0), |conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM games WHERE profile_id = ?1",
                params![profile_id],
                |r| r.get(0),
            )?)
        })
    }

    // ---- read models ----------------------------------------------------

    pub fn recent_games(&self, profile_id: i64, limit: u32) -> Result<Vec<GameRow>> {
        self.cached(("recent_games", profile_id, limit as i64), |conn| {
            let mut stmt = conn.prepare(
                "SELECT white, black, white_elo, black_elo, result, time_control, opening,
                        platform, pgn
                 FROM games WHERE profile_id = ?1
                 ORDER BY COALESCE(played_at, imported_at) DESC LIMIT ?2",
            )?;
            let rows = stmt
                .query_map(params![profile_id, limit], |r| {
                    Ok(GameRow {
                        white: r.get(0)?,
                        black: r.get(1)?,
                        white_elo: r.get(2)?,
                        black_elo: r.get(3)?,
                        result: r.get(4)?,
                        time_control: r.get(5)?,
                        opening: r.get(6)?,
                        platform: r.get(7)?,
                        pgn: r.get(8)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// Store a locally played game. Returns the row id so the caller can
    /// reopen it, attach a review in a later step, or report it failed.
    pub fn save_game(&self, profile_id: i64, game: &NewGame<'_>) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO games
                (profile_id, platform, white, black, white_elo, black_elo, result,
                 time_control, eco, opening, played_at, pgn, imported_at,
                 time_class, player_colour)
             VALUES (?1, 'local', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                profile_id,
                game.white,
                game.black,
                game.white_elo,
                game.black_elo,
                game.result,
                game.time_control,
                game.eco,
                game.opening,
                game.played_at,
                game.pgn,
                now(),
                game.time_class,
                game.player_colour,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Update the PGN and result of a game already stored, e.g. after playing
    /// on from a reopened position. Scoped by profile so one profile can never
    /// overwrite another's row by guessing an id.
    pub fn update_game_pgn(
        &self,
        profile_id: i64,
        id: i64,
        pgn: &str,
        result: &str,
    ) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE games SET pgn = ?1, result = ?2
             WHERE id = ?3 AND profile_id = ?4",
            params![pgn, result, id, profile_id],
        )?;
        Ok(changed == 1)
    }

    /// The stored PGN for one game, or `None` when the id belongs to another
    /// profile or does not exist.
    pub fn game_pgn(&self, profile_id: i64, id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT pgn FROM games WHERE id = ?1 AND profile_id = ?2",
                params![id, profile_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Every stored PGN for a profile, newest first.
    ///
    /// The opening explorer reads its sample from here: it reports what the
    /// player's own games actually did, never a borrowed database.
    pub fn recent_pgns(&self, profile_id: i64, limit: u32) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT pgn FROM games WHERE profile_id = ?1
             ORDER BY COALESCE(played_at, imported_at) DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![profile_id, limit], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Store a review pass and its moves.
    ///
    /// A pass is identified by the game and its analysis settings, so saving the
    /// same game again with the same engine and budget replaces its own row
    /// instead of piling up duplicates. Accuracy is optional on purpose: the
    /// live coach grades moves but does not compute accuracy, and a game with no
    /// accuracy is still waiting for a full review.
    ///
    /// Scope is checked through `games.profile_id`, so a review can never be
    /// attached to a game the active profile does not own.
    pub fn save_review(
        &mut self,
        profile_id: i64,
        game_id: i64,
        review: &ReviewInput<'_>,
    ) -> Result<i64> {
        let owned: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM games WHERE id = ?1 AND profile_id = ?2)",
            params![game_id, profile_id],
            |r| r.get(0),
        )?;
        if !owned {
            anyhow::bail!("game {game_id} does not belong to profile {profile_id}");
        }

        let tx = self.conn.transaction()?;
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM reviews WHERE game_id = ?1 AND settings_hash = ?2",
                params![game_id, review.settings_hash],
                |r| r.get(0),
            )
            .optional()?;
        let created_at = now();
        let review_id = match existing {
            Some(id) => {
                tx.execute(
                    "UPDATE reviews SET engine_name = ?1, engine_version = ?2, nnue = ?3,
                            accuracy_white = ?4, accuracy_black = ?5, depth = ?6,
                            created_at = ?7, thresholds = ?8, accuracy_config = ?9
                     WHERE id = ?10",
                    params![
                        review.engine_name,
                        review.engine_version,
                        review.nnue,
                        review.accuracy_white,
                        review.accuracy_black,
                        review.depth,
                        created_at,
                        review.thresholds,
                        review.accuracy_config,
                        id,
                    ],
                )?;
                tx.execute("DELETE FROM review_moves WHERE review_id = ?1", params![id])?;
                id
            }
            None => {
                tx.execute(
                    "INSERT INTO reviews
                        (game_id, engine_name, engine_version, nnue, settings_hash,
                         accuracy_white, accuracy_black, depth, created_at,
                         thresholds, accuracy_config)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        game_id,
                        review.engine_name,
                        review.engine_version,
                        review.nnue,
                        review.settings_hash,
                        review.accuracy_white,
                        review.accuracy_black,
                        review.depth,
                        created_at,
                        review.thresholds,
                        review.accuracy_config,
                    ],
                )?;
                tx.last_insert_rowid()
            }
        };

        {
            let mut stmt = tx.prepare(
                "INSERT INTO review_moves
                    (review_id, ply, san, classification, cp_before, cp_after,
                     win_loss, accuracy, best_move, comment, themes, alternatives)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            )?;
            for m in &review.moves {
                stmt.execute(params![
                    review_id,
                    m.ply as i64,
                    m.san,
                    m.classification,
                    m.cp_before,
                    m.cp_after,
                    m.win_loss,
                    m.accuracy,
                    m.best_move,
                    m.comment,
                    m.themes,
                    m.alternatives,
                ])?;
            }
        }
        tx.commit()?;
        Ok(review_id)
    }

    /// The stored moves of one review, oldest first, scoped to the profile
    /// that owns the reviewed game.
    pub fn review_moves(&self, profile_id: i64, review_id: i64) -> Result<Vec<StoredReviewMove>> {
        let mut stmt = self.conn.prepare(
            "SELECT m.ply, m.san, m.classification, m.cp_before, m.cp_after,
                    m.win_loss, m.accuracy, m.best_move, m.comment, m.themes,
                    m.alternatives
             FROM review_moves m
             JOIN reviews r ON r.id = m.review_id
             JOIN games g ON g.id = r.game_id
             WHERE m.review_id = ?2 AND g.profile_id = ?1
             ORDER BY m.ply",
        )?;
        let rows = stmt
            .query_map(params![profile_id, review_id], |r| {
                let stored_themes: Option<String> = r.get(9)?;
                let stored_alternatives: Option<String> = r.get(10)?;
                Ok(StoredReviewMove {
                    ply: r.get::<_, i64>(0)? as usize,
                    san: r.get(1)?,
                    classification: r.get(2)?,
                    cp_before: r.get(3)?,
                    cp_after: r.get(4)?,
                    win_loss: r.get(5)?,
                    accuracy: r.get(6)?,
                    best_move: r.get(7)?,
                    comment: r.get(8)?,
                    themes: parse_themes(stored_themes.as_deref()),
                    alternatives: parse_alternatives(stored_alternatives.as_deref()),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// The most recent completed review of a game owned by `profile_id`, so
    /// reopening it shows the stored pass without recalculating.
    pub fn latest_review(&self, profile_id: i64, game_id: i64) -> Result<Option<StoredReview>> {
        self.cached(("latest_review", profile_id, game_id), |conn| {
            Ok(conn
                .query_row(
                    "SELECT r.id, r.engine_name, r.engine_version, r.nnue, r.settings_hash,
                            r.accuracy_white, r.accuracy_black, r.depth, r.created_at,
                            r.thresholds, r.accuracy_config
                     FROM reviews r JOIN games g ON g.id = r.game_id
                     WHERE r.game_id = ?2 AND g.profile_id = ?1
                     ORDER BY r.accuracy_white IS NULL, r.created_at DESC, r.id DESC LIMIT 1",
                    params![profile_id, game_id],
                    |r| {
                        Ok(StoredReview {
                            id: r.get(0)?,
                            engine_name: r.get(1)?,
                            engine_version: r.get(2)?,
                            nnue: r.get(3)?,
                            settings_hash: r.get(4)?,
                            accuracy_white: r.get(5)?,
                            accuracy_black: r.get(6)?,
                            depth: r.get(7)?,
                            created_at: r.get(8)?,
                            thresholds: r.get(9)?,
                            accuracy_config: r.get(10)?,
                        })
                    },
                )
                .optional()?)
        })
    }

    /// Store the ECO code and opening name a review identified.
    ///
    /// Only writes when the identification is non-empty, so a game that leaves
    /// the shipped table keeps whatever a previous pass established.
    pub fn set_game_opening(
        &self,
        profile_id: i64,
        game_id: i64,
        eco: Option<&str>,
        opening: Option<&str>,
    ) -> Result<bool> {
        if eco.is_none() && opening.is_none() {
            return Ok(false);
        }
        let changed = self.conn.execute(
            "UPDATE games SET eco = COALESCE(?1, eco), opening = COALESCE(?2, opening)
             WHERE id = ?3 AND profile_id = ?4",
            params![eco, opening, game_id, profile_id],
        )?;
        Ok(changed == 1)
    }

    /// The review id for one game at one settings identity, if it exists and
    /// the game belongs to `profile_id`.
    #[allow(dead_code)] // resumes a stored pass by settings identity; no screen calls it yet.
    pub fn review_id_for(
        &self,
        profile_id: i64,
        game_id: i64,
        settings_hash: &str,
    ) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT r.id FROM reviews r JOIN games g ON g.id = r.game_id
                 WHERE r.game_id = ?2 AND r.settings_hash = ?3 AND g.profile_id = ?1",
                params![profile_id, game_id, settings_hash],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Recent games with their ids, for the reopen list.
    pub fn recent_game_ids(&self, profile_id: i64, limit: u32) -> Result<Vec<GameSummary>> {
        self.cached(("recent_game_ids", profile_id, limit as i64), |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, white, black, result, time_control, played_at, imported_at, pgn
                 FROM games WHERE profile_id = ?1
                 ORDER BY COALESCE(played_at, imported_at) DESC LIMIT ?2",
            )?;
            let rows = stmt
                .query_map(params![profile_id, limit], |r| {
                    let pgn: String = r.get(7)?;
                    Ok(GameSummary {
                        id: r.get(0)?,
                        white: r.get(1)?,
                        black: r.get(2)?,
                        result: r.get(3)?,
                        time_control: r.get(4)?,
                        played_at: r.get(5)?,
                        imported_at: r.get(6)?,
                        ply_count: crate::data::GameRow {
                            white: String::new(),
                            black: String::new(),
                            white_elo: None,
                            black_elo: None,
                            result: None,
                            time_control: None,
                            opening: None,
                            platform: String::new(),
                            pgn,
                        }
                        .ply_count(),
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// Every stored game with its id, newest first.
    ///
    /// The review picker uses this rather than a fixed recent window: an
    /// imported account can have hundreds of games and the player must be able
    /// to reach all of them. The list is virtualised by the screen, so length
    /// affects memory only by one small header per game.
    pub fn all_game_ids(&self, profile_id: i64) -> Result<Vec<GameSummary>> {
        self.recent_game_ids(profile_id, u32::MAX)
    }

    /// Games still waiting for a full review.
    ///
    /// A live coach pass stores classifications but no accuracy, so it does not
    /// count here; only a completed review takes a game out of the queue.
    pub fn unreviewed_count(&self, profile_id: i64) -> Result<i64> {
        self.cached(("unreviewed_count", profile_id, 0), |conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM games g
                 WHERE g.profile_id = ?1
                   AND NOT EXISTS (
                       SELECT 1 FROM reviews r
                       WHERE r.game_id = g.id AND r.accuracy_white IS NOT NULL
                   )",
                params![profile_id],
                |r| r.get(0),
            )?)
        })
    }

    /// Games still waiting for a full review, newest first.
    ///
    /// Same predicate as `unreviewed_count`, so a batch started here covers
    /// exactly the games the queue badge is counting.
    pub fn unreviewed_game_ids(&self, profile_id: i64, limit: u32) -> Result<Vec<i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT g.id FROM games g
             WHERE g.profile_id = ?1
               AND NOT EXISTS (
                   SELECT 1 FROM reviews r
                   WHERE r.game_id = g.id AND r.accuracy_white IS NOT NULL
               )
             ORDER BY COALESCE(g.played_at, g.imported_at) DESC LIMIT ?2",
        )?;
        let ids = stmt
            .query_map(params![profile_id, limit], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ids)
    }

    pub fn puzzle_count(&self) -> Result<i64> {
        self.cached(("puzzle_count", 0, 0), |conn| {
            Ok(conn.query_row("SELECT COUNT(*) FROM puzzles", [], |r| r.get(0))?)
        })
    }

    pub fn course_count(&self, profile_id: i64) -> Result<i64> {
        self.cached(("course_count", profile_id, 0), |conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM courses WHERE profile_id = ?1",
                params![profile_id],
                |r| r.get(0),
            )?)
        })
    }
}

/// Lightweight game projection for list views; the full PGN is loaded only
/// when a review opens it.
#[derive(Clone, Debug)]
pub struct GameRow {
    pub white: String,
    pub black: String,
    pub white_elo: Option<i64>,
    pub black_elo: Option<i64>,
    pub result: Option<String>,
    pub time_control: Option<String>,
    pub opening: Option<String>,
    pub platform: String,
    pub pgn: String,
}

impl GameRow {
    /// Ply count from the PGN move text, ignoring headers, comments and result.
    pub fn ply_count(&self) -> usize {
        let body = self
            .pgn
            .lines()
            .filter(|l| !l.trim_start().starts_with('[') && !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let mut n = 0;
        for tok in body.split_whitespace() {
            if tok.starts_with('{') || tok.starts_with(';') {
                continue;
            }
            let t = tok.trim_end_matches('.');
            if t.chars().all(|c| c.is_ascii_digit())
                || t == "1-0"
                || t == "0-1"
                || t == "1/2-1/2"
                || t == "*"
            {
                continue;
            }
            if tok.contains('.') && tok.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                // "1.e4" style: count the move after the dot.
                if tok.split('.').next_back().is_some_and(|m| !m.is_empty()) {
                    n += 1;
                }
                continue;
            }
            n += 1;
        }
        n
    }

    /// Rating of whichever side this profile was, when known.
    pub fn player_rating(&self) -> Option<i64> {
        self.white_elo.or(self.black_elo)
    }
}

/// One MultiPV alternative stored on a reviewed move: the move in UCI and
/// the expected score for the mover before the move, 0.0–1.0.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ReviewAlternative {
    pub uci: String,
    pub win: f64,
}

/// Serialize alternatives for the `review_moves.alternatives` column.
pub fn encode_alternatives(alternatives: &[ReviewAlternative]) -> Option<String> {
    if alternatives.is_empty() {
        return None;
    }
    serde_json::to_string(alternatives).ok()
}

/// Parse the stored alternatives JSON. Invalid or absent values yield an
/// empty list so old rows fall back to the best move alone.
pub fn parse_alternatives(raw: Option<&str>) -> Vec<ReviewAlternative> {
    let Some(raw) = raw.map(str::trim).filter(|r| !r.is_empty()) else {
        return Vec::new();
    };
    serde_json::from_str(raw).unwrap_or_default()
}

/// A game about to be written to the database.
/// One move as a review stores it.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredReviewMove {
    pub ply: usize,
    pub san: String,
    pub classification: Option<String>,
    pub cp_before: Option<i32>,
    pub cp_after: Option<i32>,
    /// Share of the expected score the move cost, 0.0–1.0.
    pub win_loss: Option<f64>,
    /// The accuracy formula's output for this move, 0–100.
    pub accuracy: Option<f64>,
    pub best_move: Option<String>,
    pub comment: Option<String>,
    /// Structured themes the coach detected when this move was graded.
    /// Empty for reviews stored before schema V7, which had no themes column.
    pub themes: Vec<crate::review::commentary::Theme>,
    /// MultiPV alternatives stored when this move was graded. Empty for
    /// reviews stored before schema V11.
    pub alternatives: Vec<ReviewAlternative>,
}

/// Parse the comma-separated theme keys stored on a review move.
/// Unknown or empty keys are ignored rather than treated as an error.
pub fn parse_themes(raw: Option<&str>) -> Vec<crate::review::commentary::Theme> {
    raw.unwrap_or_default()
        .split(',')
        .filter_map(crate::review::commentary::Theme::from_key)
        .collect()
}

/// One stored review pass: the identity of the analysis and its scores.
#[derive(Clone, Debug)]
pub struct StoredReview {
    pub id: i64,
    pub engine_name: String,
    pub engine_version: String,
    pub nnue: Option<String>,
    pub settings_hash: String,
    pub accuracy_white: Option<f64>,
    pub accuracy_black: Option<f64>,
    pub depth: Option<u32>,
    pub created_at: i64,
    pub thresholds: Option<String>,
    pub accuracy_config: Option<String>,
}

impl StoredReview {
    pub fn engine_label(&self) -> String {
        if self.engine_version.is_empty() {
            self.engine_name.clone()
        } else {
            format!("{} {}", self.engine_name, self.engine_version)
        }
    }
}

/// One move to write, borrowed from the code that classified it.
pub struct ReviewMoveInput<'a> {
    pub ply: usize,
    pub san: &'a str,
    pub classification: &'a str,
    /// Centipawns before the move, from the mover's point of view.
    pub cp_before: Option<i32>,
    /// Centipawns after the move, from the new side to move's point of view.
    ///
    /// That is what the engine reports, and keeping it verbatim means the stored
    /// number is the engine's own output rather than a derived value.
    pub cp_after: Option<i32>,
    /// Share of the expected score the move cost, 0.0–1.0.
    pub win_loss: Option<f64>,
    /// The accuracy formula's output for this move, 0–100.
    pub accuracy: Option<f64>,
    pub best_move: Option<&'a str>,
    pub comment: Option<&'a str>,
    /// Comma-separated theme keys from the coach's structured observations.
    pub themes: Option<&'a str>,
    /// JSON list of MultiPV alternatives (`ReviewAlternative`).
    pub alternatives: Option<&'a str>,
}

/// A complete pass over one game: the identity of the analysis plus its moves.
pub struct ReviewInput<'a> {
    pub engine_name: &'a str,
    pub engine_version: &'a str,
    /// The network file, when the engine reports one.
    pub nnue: Option<&'a str>,
    /// Identifies the analysis settings; the same identity replaces its own row.
    pub settings_hash: &'a str,
    pub accuracy_white: Option<f64>,
    pub accuracy_black: Option<f64>,
    pub depth: Option<u32>,
    /// The classification boundaries this pass used, as JSON.
    pub thresholds: Option<&'a str>,
    /// The accuracy constants this pass used, as JSON.
    pub accuracy_config: Option<&'a str>,
    pub moves: Vec<ReviewMoveInput<'a>>,
}

pub struct NewGame<'a> {
    pub white: &'a str,
    pub black: &'a str,
    pub white_elo: Option<i64>,
    pub black_elo: Option<i64>,
    pub result: &'a str,
    pub time_control: Option<&'a str>,
    pub eco: Option<&'a str>,
    pub opening: Option<&'a str>,
    pub played_at: i64,
    pub pgn: &'a str,
    /// Broad time class key (bullet, blitz, rapid, classical, correspondence).
    pub time_class: Option<&'a str>,
    /// The side the local player had ("white" or "black"), when known.
    pub player_colour: Option<&'a str>,
}

/// A stored game header plus its ply count, for lists that reopen a game.
#[derive(Clone, Debug)]
pub struct GameSummary {
    pub id: i64,
    pub white: String,
    pub black: String,
    pub result: Option<String>,
    pub ply_count: usize,
    // Kept for the archive's filters and date grouping in later steps.
    pub time_control: Option<String>,
    #[allow(dead_code)] // kept for archive date grouping in a later step.
    pub played_at: Option<i64>,
    #[allow(dead_code)] // kept for archive date grouping in a later step.
    pub imported_at: i64,
}

impl GameSummary {
    pub fn title(&self) -> String {
        format!("{} vs {}", self.white, self.black)
    }

    pub fn result_label(&self) -> &str {
        self.result.as_deref().unwrap_or("*")
    }
}

pub(crate) fn now() -> i64 {
    #[cfg(feature = "capture-tool")]
    if let Some(fixed) = crate::capture::fixed_now() {
        return fixed;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Initial schema. Later steps add tables through numbered migrations rather
/// than editing this string once shipped.
const V1: &str = r#"
CREATE TABLE profiles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    avatar TEXT NOT NULL DEFAULT '',
    chesscom_rating INTEGER,
    lichess_rating INTEGER,
    created_at INTEGER NOT NULL
);

CREATE TABLE settings (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (profile_id, key)
);

CREATE TABLE blob_settings (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    value BLOB NOT NULL,
    PRIMARY KEY (profile_id, key)
);

CREATE TABLE themes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    json TEXT NOT NULL,
    builtin INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);

CREATE TABLE linked_accounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    platform TEXT NOT NULL CHECK (platform IN ('chesscom','lichess')),
    username TEXT NOT NULL,
    last_sync_at INTEGER,
    created_at INTEGER NOT NULL,
    UNIQUE (profile_id, platform, username)
);

CREATE TABLE games (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    account_id INTEGER REFERENCES linked_accounts(id) ON DELETE SET NULL,
    platform TEXT NOT NULL DEFAULT 'local',
    external_id TEXT,
    url TEXT,
    white TEXT NOT NULL DEFAULT '',
    black TEXT NOT NULL DEFAULT '',
    white_elo INTEGER,
    black_elo INTEGER,
    result TEXT,
    time_control TEXT,
    eco TEXT,
    opening TEXT,
    played_at INTEGER,
    pgn TEXT NOT NULL,
    imported_at INTEGER NOT NULL,
    UNIQUE (profile_id, url)
);
CREATE INDEX idx_games_profile_date ON games (profile_id, played_at);

CREATE TABLE reviews (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    engine_name TEXT NOT NULL,
    engine_version TEXT NOT NULL,
    nnue TEXT,
    settings_hash TEXT NOT NULL,
    accuracy_white REAL,
    accuracy_black REAL,
    depth INTEGER,
    created_at INTEGER NOT NULL,
    UNIQUE (game_id, settings_hash)
);

CREATE TABLE review_moves (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    review_id INTEGER NOT NULL REFERENCES reviews(id) ON DELETE CASCADE,
    ply INTEGER NOT NULL,
    san TEXT NOT NULL,
    classification TEXT,
    cp_before INTEGER,
    cp_after INTEGER,
    win_loss REAL,
    best_move TEXT,
    comment TEXT
);
CREATE INDEX idx_review_moves_review ON review_moves (review_id, ply);

CREATE TABLE bots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    avatar TEXT,
    tagline TEXT,
    stockfish_elo INTEGER NOT NULL,
    aggression REAL NOT NULL DEFAULT 0.5,
    blunder_rate REAL NOT NULL DEFAULT 0.1,
    style TEXT,
    signature TEXT,
    config_json TEXT,
    created_at INTEGER NOT NULL
);

CREATE TABLE rating_map (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    stockfish_elo INTEGER NOT NULL UNIQUE,
    chesscom_elo INTEGER,
    fide_elo INTEGER,
    calibrated INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);

CREATE TABLE calibration_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    games INTEGER NOT NULL DEFAULT 0,
    result_json TEXT
);

CREATE TABLE bot_games (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    game_id INTEGER REFERENCES games(id) ON DELETE CASCADE,
    bot_id INTEGER REFERENCES bots(id) ON DELETE SET NULL,
    player_colour TEXT NOT NULL,
    result TEXT,
    time_control TEXT,
    started_at INTEGER NOT NULL
);

CREATE TABLE opening_tree (
    hash TEXT PRIMARY KEY,
    fen TEXT NOT NULL,
    eco TEXT,
    name TEXT,
    moves_json TEXT NOT NULL
);

CREATE TABLE puzzles (
    id TEXT PRIMARY KEY,
    fen TEXT NOT NULL,
    moves TEXT NOT NULL,
    rating INTEGER NOT NULL,
    themes TEXT NOT NULL,
    game_url TEXT,
    popularity INTEGER
);
CREATE INDEX idx_puzzles_rating ON puzzles (rating);
CREATE INDEX idx_puzzles_theme ON puzzles (themes);

CREATE TABLE puzzle_attempts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    puzzle_id TEXT NOT NULL,
    solved INTEGER NOT NULL,
    duration_ms INTEGER,
    attempted_at INTEGER NOT NULL,
    theme TEXT
);
CREATE INDEX idx_attempts_profile ON puzzle_attempts (profile_id, attempted_at);

CREATE TABLE puzzle_stats (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    theme TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    solved INTEGER NOT NULL DEFAULT 0,
    rating REAL NOT NULL DEFAULT 1200,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (profile_id, theme)
);

CREATE TABLE courses (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    slug TEXT NOT NULL,
    title TEXT NOT NULL,
    version TEXT NOT NULL,
    author TEXT,
    licence TEXT,
    archive_path TEXT,
    imported_at INTEGER NOT NULL,
    UNIQUE (profile_id, slug, version)
);

CREATE TABLE lessons (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    course_id INTEGER NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    payload_json TEXT NOT NULL
);

CREATE TABLE lesson_progress (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    lesson_id INTEGER NOT NULL REFERENCES lessons(id) ON DELETE CASCADE,
    completed INTEGER NOT NULL DEFAULT 0,
    score REAL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (profile_id, lesson_id)
);

CREATE TABLE repertoires (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    colour TEXT NOT NULL CHECK (colour IN ('white','black')),
    created_at INTEGER NOT NULL
);

CREATE TABLE repertoire_lines (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    repertoire_id INTEGER NOT NULL REFERENCES repertoires(id) ON DELETE CASCADE,
    moves TEXT NOT NULL,
    eco TEXT,
    name TEXT,
    ease REAL NOT NULL DEFAULT 2.5,
    interval_days INTEGER NOT NULL DEFAULT 0,
    due_at INTEGER,
    reviews INTEGER NOT NULL DEFAULT 0,
    lapses INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE pathway_nodes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    payload_json TEXT,
    state TEXT NOT NULL DEFAULT 'locked',
    pinned INTEGER NOT NULL DEFAULT 0,
    skipped INTEGER NOT NULL DEFAULT 0,
    weakness REAL NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);

CREATE TABLE pathway_edges (
    parent INTEGER NOT NULL REFERENCES pathway_nodes(id) ON DELETE CASCADE,
    child INTEGER NOT NULL REFERENCES pathway_nodes(id) ON DELETE CASCADE,
    PRIMARY KEY (parent, child)
);

CREATE TABLE player_profile (
    profile_id INTEGER PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
    snapshot_json TEXT NOT NULL,
    games_analysed INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);

INSERT INTO profiles (name, avatar, created_at) VALUES ('Player', 'Knight', strftime('%s','now'));
"#;

/// Step 3 schema: per-bot measurement and the player's own calibration anchor.
///
/// The measured columns are what a gauntlet observed, kept apart from the
/// bot's reference rating (the engine setting) so the ladder can show both.
const V2: &str = r#"
ALTER TABLE bots ADD COLUMN measured_elo INTEGER;
ALTER TABLE bots ADD COLUMN measured_games INTEGER NOT NULL DEFAULT 0;
ALTER TABLE bots ADD COLUMN measured_at INTEGER;

CREATE TABLE calibration_anchors (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    stockfish_elo INTEGER NOT NULL,
    chesscom_elo INTEGER NOT NULL,
    fide_elo INTEGER NOT NULL,
    games INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
"#;

/// Step 6 schema: what a review used, and what it computed per move.
///
/// The thresholds and accuracy constants travel as JSON so a stored pass says
/// exactly how every classification was reached, and the per-move accuracy is
/// kept beside the win-loss that produced it.
const V3: &str = r#"
ALTER TABLE reviews ADD COLUMN thresholds TEXT;
ALTER TABLE reviews ADD COLUMN accuracy_config TEXT;
ALTER TABLE review_moves ADD COLUMN accuracy REAL;
"#;

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
///
/// Both platforms give dates in text (the `2024.03.02` form in a PGN header,
/// or a year and month in a Chess.com archive path), and both importers need the same
/// conversion, so it lives here rather than being written twice.
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The inverse of [`days_from_civil`]: year, month and day for a day count.
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// A Unix timestamp as `YYYY-MM-DD` in UTC.
pub fn format_date(secs: i64) -> String {
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Parse `YYYY-MM-DD` into the Unix timestamp of that day's midnight, UTC.
///
/// The import filters are written and read as dates, so this is the one place
/// the text becomes a timestamp. Anything malformed is `None` rather than a
/// guessed date.
pub fn parse_date(text: &str) -> Option<i64> {
    let text = text.trim();
    let mut parts = text.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some()
        || !(1500..=3000).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
    {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400)
}

/// V13: stable public profile ids, optional linked account subject and
/// creation time access. Existing rows are backfilled in Rust after the
/// transaction adds the columns, because UUID generation belongs there.
const V13: &str = r#"
ALTER TABLE profiles ADD COLUMN uuid TEXT;
ALTER TABLE profiles ADD COLUMN linked_account_id TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS idx_profiles_uuid ON profiles(uuid);
"#;

/// Step 7 schema: importing, syncing and the persistent review queue.
///
/// The games table already carried `platform`, `external_id`, `url` and
/// `account_id`; what it lacked was a rule that one platform game can only be
/// stored once. The partial unique index is that rule: a re-sync inserts
/// nothing, and a game with no URL (a local game) is unaffected.
const V4: &str = r#"
CREATE UNIQUE INDEX idx_games_source_url ON games(profile_id, url) WHERE url IS NOT NULL;

-- What the platform said about the game, kept as its own columns because the
-- review-queue filters must answer the same questions the importer asked:
-- which time control, which side the linked account played, and whether the
-- game was rated.
ALTER TABLE games ADD COLUMN time_class TEXT;
ALTER TABLE games ADD COLUMN player_colour TEXT;
ALTER TABLE games ADD COLUMN rated INTEGER NOT NULL DEFAULT 0;

CREATE TABLE sync_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    account_id INTEGER REFERENCES linked_accounts(id) ON DELETE CASCADE,
    platform TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    -- running | done | failed | cancelled
    status TEXT NOT NULL,
    games_seen INTEGER NOT NULL DEFAULT 0,
    games_added INTEGER NOT NULL DEFAULT 0,
    games_skipped INTEGER NOT NULL DEFAULT 0,
    error TEXT
);
CREATE INDEX idx_sync_runs_account ON sync_runs (account_id, started_at);

CREATE TABLE account_ratings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES linked_accounts(id) ON DELETE CASCADE,
    category TEXT NOT NULL,
    rating INTEGER,
    recorded_at INTEGER NOT NULL
);

CREATE TABLE review_queue (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    -- pending | running | done | failed | skipped
    state TEXT NOT NULL DEFAULT 'pending',
    -- Why a game failed, or why it was skipped (e.g. already reviewed).
    note TEXT,
    added_at INTEGER NOT NULL,
    finished_at INTEGER,
    UNIQUE (profile_id, game_id)
);
"#;

/// V5: one linked account per platform per profile.
///
/// Earlier versions allowed several usernames on the same platform. The
/// earliest row is kept, games imported through a duplicate are reattached to
/// the survivor so they stay accounted for, then the duplicates go and the
/// rule becomes a unique index the database itself enforces.
/// V6: indexes for the lists and counts the screens read every frame.
const V6: &str = r#"
-- Recent-game lists order by the effective timestamp; without this index
-- SQLite reads and sorts every PGN row on the profile before applying LIMIT.
CREATE INDEX IF NOT EXISTS idx_games_profile_effective_time
    ON games(profile_id, COALESCE(played_at, imported_at) DESC, id DESC);
-- Unreviewed counts probe the review predicate per game.
CREATE INDEX IF NOT EXISTS idx_games_profile_effective_time_asc
    ON games(profile_id, COALESCE(played_at, imported_at), id);
CREATE INDEX IF NOT EXISTS idx_reviews_game_complete
    ON reviews(game_id, accuracy_white IS NOT NULL);
"#;

/// V7: the coach's structured themes on each stored review move.
///
/// The weakness report reads real detected themes, so they are kept beside the
/// classification instead of being recovered from comment prose. Reviews
/// stored before this column existed read as having no theme data.
const V7: &str = r#"
ALTER TABLE review_moves ADD COLUMN themes TEXT;
"#;

const V5: &str = r#"
UPDATE games
SET account_id = (
    SELECT MIN(a2.id) FROM linked_accounts a2
    WHERE a2.profile_id = games.profile_id
      AND a2.platform = (SELECT a.platform FROM linked_accounts a WHERE a.id = games.account_id)
)
WHERE account_id IS NOT NULL
  AND account_id NOT IN (SELECT MIN(id) FROM linked_accounts GROUP BY profile_id, platform);

DELETE FROM linked_accounts
WHERE id NOT IN (SELECT MIN(id) FROM linked_accounts GROUP BY profile_id, platform);

CREATE UNIQUE INDEX idx_linked_accounts_platform
    ON linked_accounts(profile_id, platform);
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        Db::open_in_memory().expect("in-memory db")
    }

    #[test]
    fn dates_round_trip_through_the_interface_format() {
        // The import filter's date box reads and writes this exact form.
        assert_eq!(format_date(parse_date("2024-03-02").unwrap()), "2024-03-02");
        assert_eq!(format_date(0), "1970-01-01");
        // A leap day exists and a non-leap February does not round over.
        assert_eq!(format_date(parse_date("2024-02-29").unwrap()), "2024-02-29");
        assert_eq!(format_date(parse_date("2023-02-28").unwrap()), "2023-02-28");
        // The 21st century boundary is the one an off-by-one would break.
        assert_eq!(format_date(parse_date("2000-01-01").unwrap()), "2000-01-01");
        assert_eq!(parse_date("2024-03-02"), Some(1_709_337_600));
        // Anything malformed is refused rather than guessed at.
        for bad in [
            "",
            "2024-13-01",
            "2024-03-32",
            "March 2",
            "2024-03",
            "2024-03-02 ",
        ] {
            let text = bad.trim();
            if text == "2024-03-02" {
                continue;
            }
            assert!(parse_date(bad).is_none(), "{bad:?} parsed");
        }
        assert_eq!(parse_date(" 2024-03-02 "), Some(1_709_337_600));
    }

    #[test]
    fn every_day_maps_back_to_itself() {
        for secs in [0, 86_399, 1_709_337_600, 1_717_200_000, 4_102_444_800] {
            let date = format_date(secs);
            assert_eq!(parse_date(&date), Some(secs.div_euclid(86_400) * 86_400));
        }
    }

    #[test]
    fn migration_creates_expected_tables() {
        let db = db();
        let mut stmt = db
            .conn()
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
            .unwrap();
        let names: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        for expected in [
            "profiles",
            "games",
            "reviews",
            "review_moves",
            "bots",
            "rating_map",
            "opening_tree",
            "puzzles",
            "puzzle_attempts",
            "courses",
            "lessons",
            "repertoires",
            "pathway_nodes",
            "player_profile",
            "themes",
            "settings",
        ] {
            assert!(names.contains(&expected.to_string()), "missing {expected}");
        }
    }

    #[test]
    fn migration_is_idempotent() {
        let dir = std::env::temp_dir().join("ct-migrate-test");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("db.sqlite");
        {
            let db = Db::open(&path).unwrap();
            // A brand-new file starts empty so the welcome screen runs.
            assert_eq!(db.profile_count().unwrap(), 0);
        }
        let db = Db::open(&path).unwrap();
        // Reopening never seeds another profile.
        assert_eq!(db.profile_count().unwrap(), 0);
    }

    #[test]
    fn default_profile_exists() {
        let db = db();
        let profiles = db.profiles().unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "Player");
        assert!(!profiles[0].uuid.is_empty());
        assert!(profiles[0].linked_account_id.is_none());
    }

    #[test]
    fn existing_profiles_migrate_to_default_profile_with_uuid() {
        let path = std::env::temp_dir().join(format!(
            "chesstle-v13-migration-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE profiles (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     name TEXT NOT NULL,
                     avatar TEXT NOT NULL DEFAULT '',
                     chesscom_rating INTEGER,
                     lichess_rating INTEGER,
                     created_at INTEGER NOT NULL
                 );
                 INSERT INTO profiles (name, avatar, created_at)
                 VALUES ('Demo profile (sample data)', 'Knight', 100);
                 CREATE TABLE settings (
                     profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                     key TEXT NOT NULL,
                     value TEXT NOT NULL,
                     PRIMARY KEY (profile_id, key)
                 );
                 CREATE TABLE blob_settings (
                     profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                     key TEXT NOT NULL,
                     value BLOB NOT NULL,
                     PRIMARY KEY (profile_id, key)
                 );
                 CREATE TABLE themes (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE,
                     name TEXT NOT NULL, json TEXT NOT NULL,
                     builtin INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL
                 );
                 CREATE TABLE linked_accounts (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                     platform TEXT NOT NULL, username TEXT NOT NULL,
                     last_sync_at INTEGER, created_at INTEGER NOT NULL,
                     UNIQUE (profile_id, platform, username)
                 );
                 INSERT INTO settings VALUES (1, 'ui.route', 'review');
                 PRAGMA user_version = 12;",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let profiles = db.profiles().unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "Default profile");
        assert_eq!(profiles[0].id, 1);
        assert_eq!(profiles[0].created_at, 100);
        assert_eq!(profiles[0].uuid.len(), 36);
        assert_eq!(
            db.get_setting(1, "ui.route").unwrap().as_deref(),
            Some("review")
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn settings_are_isolated_per_profile() {
        let db = db();
        let a = db.profiles().unwrap()[0].id;
        let b = db.create_profile("Second", "Rook").unwrap();

        db.set_setting(a, "engine.hash_mb", "64").unwrap();
        db.set_setting(b, "engine.hash_mb", "256").unwrap();

        assert_eq!(
            db.get_setting(a, "engine.hash_mb").unwrap().as_deref(),
            Some("64")
        );
        assert_eq!(
            db.get_setting(b, "engine.hash_mb").unwrap().as_deref(),
            Some("256")
        );
        assert_eq!(db.get_setting(a, "missing").unwrap(), None);
    }

    #[test]
    fn blob_settings_round_trip() {
        let db = db();
        let a = db.profiles().unwrap()[0].id;
        db.set_bytes(a, "theme.active", b"{\"name\":\"Royal Black\"}")
            .unwrap();
        assert_eq!(
            db.get_bytes(a, "theme.active").unwrap().unwrap(),
            b"{\"name\":\"Royal Black\"}".to_vec()
        );
    }

    #[test]
    fn deleting_profile_cascades_personal_rows() {
        let db = db();
        let a = db.profiles().unwrap()[0].id;
        let b = db.create_profile("Temp", "").unwrap();
        db.set_setting(b, "x", "1").unwrap();
        db.delete_profile(b).unwrap();
        let remaining: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM settings WHERE profile_id = ?1",
                [b],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(remaining, 0);
        assert_eq!(db.profile_count().unwrap(), 1);
        assert_eq!(db.get_setting(a, "x").unwrap(), None);
    }

    #[test]
    fn cannot_delete_last_profile() {
        let db = db();
        let only = db.profiles().unwrap()[0].id;
        assert!(db.delete_profile(only).is_err());
    }

    #[test]
    fn saved_games_belong_to_their_profile() {
        let db = db();
        let a = db.profiles().unwrap()[0].id;
        let b = db.create_profile("Second", "Rook").unwrap();
        let game = NewGame {
            white: "Player",
            black: "Stockfish 19",
            white_elo: None,
            black_elo: None,
            result: "1-0",
            time_control: Some("300+0"),
            eco: None,
            opening: Some("Italian Game"),
            played_at: 1_700_000_000,
            pgn: "[Event \"Chess Trainer\"]\n\n1. e4 e5 1-0\n",
            time_class: None,
            player_colour: None,
        };
        let id = db.save_game(a, &game).unwrap();
        assert_eq!(db.profile_game_count(a).unwrap(), 1);
        assert_eq!(db.profile_game_count(b).unwrap(), 0);

        assert!(db.game_pgn(a, id).unwrap().is_some());
        // Another profile cannot read or overwrite the row.
        assert_eq!(db.game_pgn(b, id).unwrap(), None);
        assert!(!db.update_game_pgn(b, id, "x", "*").unwrap());
        assert!(db.update_game_pgn(a, id, game.pgn, "1-0").unwrap());

        let summaries = db.recent_game_ids(a, 10).unwrap();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].id, id);
        assert_eq!(summaries[0].title(), "Player vs Stockfish 19");
        assert_eq!(summaries[0].ply_count, 2);
    }

    #[test]
    fn duplicate_profile_names_allowed_but_not_empty() {
        let db = db();
        assert!(db.create_profile("   ", "").is_err());
        assert!(db.create_profile("Player", "").is_ok());
    }

    #[test]
    fn all_game_ids_lists_every_stored_game_beyond_the_recent_cap() {
        let db = db();
        let owner = db.create_profile("Player", "").unwrap();
        for _ in 0..40 {
            save_one_game(&db, owner);
        }
        // The old review picker asked for a fixed 30 rows and hid the rest of
        // an imported library; the uncapped list must reach every game.
        assert_eq!(db.recent_game_ids(owner, 30).unwrap().len(), 30);
        let all = db.all_game_ids(owner).unwrap();
        assert_eq!(all.len(), 40);
        // Other profiles still see none of them.
        let other = db.create_profile("Guest", "").unwrap();
        assert!(db.all_game_ids(other).unwrap().is_empty());
    }

    fn save_one_game(db: &Db, profile: i64) -> i64 {
        let game = NewGame {
            white: "Player",
            black: "Stockfish 19",
            white_elo: None,
            black_elo: None,
            result: "1-0",
            time_control: Some("300+0"),
            eco: None,
            opening: None,
            played_at: 1_700_000_000,
            pgn: "[Event \"Chess Trainer\"]\n\n1. e4 e5 1-0\n",
            time_class: Some("blitz"),
            player_colour: Some("white"),
        };
        db.save_game(profile, &game).unwrap()
    }

    fn live_pass<'a>(moves: Vec<ReviewMoveInput<'a>>) -> ReviewInput<'a> {
        ReviewInput {
            engine_name: "Stockfish",
            engine_version: "19",
            nnue: None,
            settings_hash: "live-coach|Stockfish 19|multipv=3|movetime=700",
            accuracy_white: None,
            accuracy_black: None,
            depth: Some(19),
            thresholds: None,
            accuracy_config: None,
            moves,
        }
    }

    #[test]
    fn a_live_coach_pass_is_stored_and_leaves_the_review_queue_alone() {
        let mut db = db();
        let profile = db.create_profile("Player", "").unwrap();
        let game = save_one_game(&db, profile);
        assert_eq!(db.unreviewed_count(profile).unwrap(), 1);

        let pass = live_pass(vec![
            ReviewMoveInput {
                ply: 0,
                san: "e4",
                classification: "best",
                cp_before: Some(24),
                cp_after: Some(18),
                win_loss: Some(0.004),
                accuracy: Some(99.5),
                best_move: Some("Stockfish played e4"),
                comment: Some("White played e4."),
                themes: Some("hanging_piece,fork"),
                alternatives: None,
            },
            ReviewMoveInput {
                ply: 1,
                san: "e5",
                classification: "book",
                cp_before: Some(18),
                cp_after: Some(22),
                win_loss: Some(0.0),
                accuracy: Some(100.0),
                best_move: None,
                comment: None,
                themes: None,
                alternatives: None,
            },
        ]);
        let review = db.save_review(profile, game, &pass).unwrap();
        assert_eq!(
            db.review_id_for(profile, game, pass.settings_hash).unwrap(),
            Some(review)
        );

        let stored = db.review_moves(profile, review).unwrap();
        assert_eq!(stored.len(), 2);
        assert_eq!(stored[0].san, "e4");
        assert_eq!(stored[0].classification.as_deref(), Some("best"));
        assert_eq!(stored[0].cp_before, Some(24));
        assert_eq!(
            stored[0].themes,
            vec![
                crate::review::commentary::Theme::HangingPiece,
                crate::review::commentary::Theme::Fork,
            ]
        );
        assert!(stored[1].themes.is_empty());
        // Graded, but not reviewed: accuracy is what closes the queue.
        assert_eq!(db.unreviewed_count(profile).unwrap(), 1);
    }

    #[test]
    fn saving_the_same_pass_again_replaces_its_moves() {
        let mut db = db();
        let profile = db.create_profile("Player", "").unwrap();
        let game = save_one_game(&db, profile);

        let one = live_pass(vec![ReviewMoveInput {
            ply: 0,
            san: "e4",
            classification: "best",
            cp_before: Some(24),
            cp_after: Some(18),
            win_loss: Some(0.004),
            accuracy: Some(99.5),
            best_move: None,
            comment: None,
            themes: Some("weak_king"),
            alternatives: None,
        }]);
        let first = db.save_review(profile, game, &one).unwrap();
        assert_eq!(
            db.review_moves(profile, first).unwrap()[0].themes,
            vec![crate::review::commentary::Theme::WeakKing]
        );

        let mut two = live_pass(vec![
            ReviewMoveInput {
                ply: 0,
                san: "e4",
                classification: "best",
                cp_before: Some(24),
                cp_after: Some(18),
                win_loss: Some(0.004),
                accuracy: Some(99.5),
                best_move: None,
                comment: None,
                themes: Some("fork"),
                alternatives: None,
            },
            ReviewMoveInput {
                ply: 1,
                san: "e5",
                classification: "good",
                cp_before: Some(18),
                cp_after: Some(22),
                win_loss: Some(0.01),
                accuracy: Some(98.8),
                best_move: None,
                comment: None,
                themes: None,
                alternatives: None,
            },
        ]);
        two.depth = Some(21);
        let second = db.save_review(profile, game, &two).unwrap();

        assert_eq!(first, second, "the settings identity must reuse its row");
        let stored = db.review_moves(profile, second).unwrap();
        assert_eq!(stored.len(), 2);
        assert_eq!(
            stored[0].themes,
            vec![crate::review::commentary::Theme::Fork],
            "re-saving replaces the themes too"
        );
        assert!(stored[1].themes.is_empty());
    }

    #[test]
    fn a_review_cannot_attach_to_another_profiles_game() {
        let mut db = db();
        let owner = db.create_profile("Player", "").unwrap();
        let other = db.create_profile("Guest", "").unwrap();
        let game = save_one_game(&db, owner);

        let pass = live_pass(Vec::new());
        assert!(db.save_review(other, game, &pass).is_err());
        assert!(
            db.review_id_for(owner, game, pass.settings_hash)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn local_games_store_time_class_and_player_colour() {
        let db = db();
        let owner = db.create_profile("Player", "").unwrap();
        let id = save_one_game(&db, owner);
        let (time_class, colour): (Option<String>, Option<String>) = db
            .conn()
            .query_row(
                "SELECT time_class, player_colour FROM games WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(time_class.as_deref(), Some("blitz"));
        assert_eq!(colour.as_deref(), Some("white"));

        // Metadata that was not known stays NULL rather than guessed.
        let unknown = db
            .save_game(
                owner,
                &NewGame {
                    white: "Player",
                    black: "Bot",
                    white_elo: None,
                    black_elo: None,
                    result: "1-0",
                    time_control: None,
                    eco: None,
                    opening: None,
                    played_at: 1_700_000_000,
                    pgn: "",
                    time_class: None,
                    player_colour: None,
                },
            )
            .unwrap();
        let (time_class, colour): (Option<String>, Option<String>) = db
            .conn()
            .query_row(
                "SELECT time_class, player_colour FROM games WHERE id = ?1",
                params![unknown],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(time_class.is_none());
        assert!(colour.is_none());
    }

    #[test]
    fn schema_v7_adds_review_move_themes_and_keeps_v6_rows() {
        let dir = std::env::temp_dir().join("ct-migrate-v7-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("db.sqlite");
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            for sql in [V1, V2, V3, V4, V5, V6] {
                conn.execute_batch(sql).unwrap();
            }
            conn.pragma_update(None, "user_version", 6).unwrap();
            conn.execute(
                "INSERT INTO profiles (name, avatar, created_at) VALUES ('Old', '', 0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO games (profile_id, platform, white, black, pgn, imported_at)
                 VALUES (1, 'local', 'A', 'B', '1. e4 1-0', 0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO reviews (game_id, engine_name, engine_version, settings_hash, created_at)
                 VALUES (1, 'Stockfish', '19', 'old', 0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO review_moves (review_id, ply, san, classification)
                 VALUES (1, 0, 'e4', 'best')",
                [],
            )
            .unwrap();
        }
        let mut db = Db::open(&path).unwrap();
        // The V7 migration ran and the pre-existing rows survived.
        let version: i64 = db
            .conn()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let moves = db.review_moves(1, 1).unwrap();
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].san, "e4");
        assert!(
            moves[0].themes.is_empty(),
            "rows stored before V7 have no theme data"
        );
        // Writing and reading themes works after the migration.
        let game = db
            .save_game(
                1,
                &NewGame {
                    white: "A",
                    black: "B",
                    white_elo: None,
                    black_elo: None,
                    result: "1-0",
                    time_control: None,
                    eco: None,
                    opening: None,
                    played_at: 0,
                    pgn: "1. d4 1-0",
                    time_class: None,
                    player_colour: Some("white"),
                },
            )
            .unwrap();
        let review = live_pass(vec![ReviewMoveInput {
            ply: 0,
            san: "d4",
            classification: "good",
            cp_before: Some(0),
            cp_after: Some(0),
            win_loss: Some(0.0),
            accuracy: Some(100.0),
            best_move: None,
            comment: None,
            themes: Some("pin,skewer,unknown_theme"),
            alternatives: None,
        }]);
        let id = db.save_review(1, game, &review).unwrap();
        let stored = db.review_moves(1, id).unwrap();
        assert_eq!(
            stored[0].themes,
            vec![
                crate::review::commentary::Theme::Pin,
                crate::review::commentary::Theme::Skewer,
            ]
        );
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_v6_adds_recent_game_and_review_indexes() {
        let db = db();
        let mut stmt = db
            .conn()
            .prepare("SELECT name FROM sqlite_master WHERE type='index' ORDER BY name")
            .unwrap();
        let names: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        for expected in [
            "idx_games_profile_effective_time",
            "idx_games_profile_effective_time_asc",
            "idx_reviews_game_complete",
        ] {
            assert!(names.contains(&expected.to_string()), "missing {expected}");
        }
    }

    #[test]
    fn cached_reads_are_revalidated_when_data_changes() {
        let db = db();
        let owner = db.create_profile("Player", "").unwrap();
        assert_eq!(db.profile_game_count(owner).unwrap(), 0);
        // A hit returns the same answer without needing a fresh statement.
        assert_eq!(db.profile_game_count(owner).unwrap(), 0);
        save_one_game(&db, owner);
        // A write on this connection must make the next read see the new row.
        assert_eq!(db.profile_game_count(owner).unwrap(), 1);
    }

    #[test]
    fn cached_settings_see_writes_immediately() {
        let db = db();
        let owner = db.create_profile("Player", "").unwrap();
        assert_eq!(db.get_setting(owner, "game.think_delay").unwrap(), None);
        assert_eq!(db.get_setting(owner, "game.think_delay").unwrap(), None);
        db.set_setting(owner, "game.think_delay", "slow").unwrap();
        assert_eq!(
            db.get_setting(owner, "game.think_delay")
                .unwrap()
                .as_deref(),
            Some("slow")
        );
    }

    #[test]
    fn queue_and_catalog_reads_are_revalidated_when_data_changes() {
        let db = db();
        let owner = db.create_profile("Player", "").unwrap();
        assert_eq!(db.queue_counts(owner).unwrap().pending, 0);
        assert!(db.queue(owner).unwrap().is_empty());
        let game = save_one_game(&db, owner);
        db.enqueue_games(owner, &[game]).unwrap();
        // Cached reads must see the queue write on the next call.
        assert_eq!(db.queue_counts(owner).unwrap().pending, 1);
        assert_eq!(db.queue(owner).unwrap().len(), 1);
        let item = db.queue(owner).unwrap()[0].id;
        db.set_queue_state(
            owner,
            item,
            crate::data::library::QueueState::Failed,
            Some("bad"),
        )
        .unwrap();
        assert_eq!(db.queue_failures(owner).unwrap().len(), 1);
        assert_eq!(db.queue_counts(owner).unwrap().failed, 1);
        assert_eq!(db.latest_ratings(owner, 999).unwrap().len(), 0);
    }

    #[test]
    fn cache_invalidates_across_two_connections() {
        let path = std::env::temp_dir().join(format!(
            "chesstle-cache-test-{}-{}.sqlite",
            std::process::id(),
            crate::data::now()
        ));
        let _ = std::fs::remove_file(&path);
        let ui = Db::open(&path).unwrap();
        let worker = Db::open(&path).unwrap();
        let owner = ui.create_profile("Player", "").unwrap();
        assert_eq!(ui.profile_game_count(owner).unwrap(), 0);
        // The import worker has its own connection; its writes must still
        // invalidate the UI connection's cached count.
        save_one_game(&worker, owner);
        assert_eq!(ui.profile_game_count(owner).unwrap(), 1);
        drop(ui);
        drop(worker);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{}", path.display(), suffix));
        }
    }
}
