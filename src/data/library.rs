//! Profiles' imported games: linked accounts, sync history, ratings and the
//! persistent review queue.
//!
//! This is the storage half of Step 7. The importers in [`crate::import`] fetch
//! and parse; nothing is written until it arrives here, and the one rule this
//! file enforces is that a platform game is stored once. Deduplication is a
//! database constraint, not a UI convention: [`Db::insert_imported_game`]
//! returns [`InsertOutcome::Duplicate`] because the partial unique index on
//! `games(profile_id, url)` refused the row, so a re-sync cannot create a
//! second copy no matter which importer ran it.
//!
//! Every row is scoped by `profile_id`, including the queue, so two profiles
//! sharing one database never see each other's accounts or games.

use anyhow::Result;
use rusqlite::{OptionalExtension, params};
use shakmaty::Color;

use super::{Db, now};
use crate::import::{GameFacts, ImportFilters, ImportedGame, Platform, PlayerResult, TimeClass};

/// One username linked to a profile.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkedAccount {
    pub id: i64,
    pub platform: Platform,
    pub username: String,
    pub last_sync_at: Option<i64>,
    pub created_at: i64,
    /// Games imported through this account.
    pub games: i64,
    /// The status of the most recent sync run, when there has been one.
    pub last_status: Option<String>,
}

impl LinkedAccount {
    /// "Chess.com · Hikaru", for lists and confirmation toasts.
    pub fn label(&self) -> String {
        format!("{} · {}", self.platform.label(), self.username)
    }

    /// Whether a sync has ever completed for this account.
    pub fn has_synced(&self) -> bool {
        self.last_sync_at.is_some()
    }
}

/// One sync attempt, successful or not.
#[derive(Clone, Debug, PartialEq)]
pub struct SyncRun {
    pub id: i64,
    pub account_id: Option<i64>,
    pub platform: String,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub status: String,
    pub games_seen: i64,
    pub games_added: i64,
    pub games_skipped: i64,
    pub error: Option<String>,
}

/// What happened when one imported game reached the database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertOutcome {
    /// Stored, with the new row's id.
    Added(i64),
    /// The same platform URL is already stored for this profile.
    Duplicate,
}

/// Where a queued game stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueState {
    Pending,
    Running,
    Done,
    Failed,
    Skipped,
}

impl QueueState {
    /// Every state, for tests that must cover all of them.
    #[cfg(test)]
    pub const ALL: [QueueState; 5] = [
        QueueState::Pending,
        QueueState::Running,
        QueueState::Done,
        QueueState::Failed,
        QueueState::Skipped,
    ];

    pub fn key(self) -> &'static str {
        match self {
            QueueState::Pending => "pending",
            QueueState::Running => "running",
            QueueState::Done => "done",
            QueueState::Failed => "failed",
            QueueState::Skipped => "skipped",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "pending" => Some(QueueState::Pending),
            "running" => Some(QueueState::Running),
            "done" => Some(QueueState::Done),
            "failed" => Some(QueueState::Failed),
            "skipped" => Some(QueueState::Skipped),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            QueueState::Pending => "Pending",
            QueueState::Running => "Reviewing",
            QueueState::Done => "Done",
            QueueState::Failed => "Failed",
            QueueState::Skipped => "Skipped",
        }
    }

    /// Whether this item will not be picked up again.
    pub fn is_finished(self) -> bool {
        matches!(
            self,
            QueueState::Done | QueueState::Failed | QueueState::Skipped
        )
    }
}

/// One queued game with the header the manager lists it by.
#[derive(Clone, Debug, PartialEq)]
pub struct QueueItem {
    pub id: i64,
    pub game_id: i64,
    pub state: QueueState,
    pub note: Option<String>,
    pub added_at: i64,
    pub finished_at: Option<i64>,
    pub white: String,
    pub black: String,
    pub result: Option<String>,
    pub played_at: Option<i64>,
}

impl QueueItem {
    pub fn title(&self) -> String {
        format!("{} vs {}", self.white, self.black)
    }
}

/// How many queued games are in each state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QueueCounts {
    pub pending: i64,
    pub running: i64,
    pub done: i64,
    pub failed: i64,
    pub skipped: i64,
}

impl QueueCounts {
    pub fn total(&self) -> i64 {
        self.pending + self.running + self.done + self.failed + self.skipped
    }

    /// Finished items as a share of the queue, 0.0–1.0.
    pub fn progress(&self) -> f32 {
        let total = self.total();
        if total == 0 {
            return 1.0;
        }
        let finished = self.done + self.failed + self.skipped;
        finished as f32 / total as f32
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }
}

impl SyncRun {
    /// Whether this run is still in progress.
    pub fn is_running(&self) -> bool {
        self.status == "running"
    }
}

/// The columns a review-queue filter is matched against.
///
/// Read once per candidate so [`ImportFilters`] decides with the same code that
/// decided which games an import stored; there is no second filter
/// implementation to drift out of step.
#[derive(Clone, Debug)]
pub struct FilterRow {
    pub id: i64,
    pub white: String,
    pub black: String,
    pub white_elo: Option<i64>,
    pub black_elo: Option<i64>,
    pub result: String,
    pub time_class: Option<TimeClass>,
    pub player_colour: Option<Color>,
    pub played_at: Option<i64>,
    pub rated: bool,
    pub eco: Option<String>,
    pub opening: Option<String>,
}

impl GameFacts for FilterRow {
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
        self.player_colour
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

impl FilterRow {
    pub fn title(&self) -> String {
        format!("{} vs {}", self.white, self.black)
    }

    /// The result from the player's side, which is what a result filter means.
    pub fn player_result(&self) -> PlayerResult {
        match (self.player_colour, self.result.as_str()) {
            (Some(Color::White), "1-0") | (Some(Color::Black), "0-1") => PlayerResult::Win,
            (_, "1/2-1/2") => PlayerResult::Draw,
            (Some(Color::White), "0-1") | (Some(Color::Black), "1-0") => PlayerResult::Loss,
            _ => PlayerResult::Unknown,
        }
    }
}

impl Db {
    // ---- linked accounts ------------------------------------------------

    /// Link a username, returning the account id.
    ///
    /// Each profile holds at most one Chess.com and one Lichess account. The
    /// same name linked twice returns the existing row, so a repeated click is
    /// harmless; a different name on a platform that already has one is
    /// refused rather than stored: the unique index on
    /// `(profile_id, platform)` makes that refusal a database rule too, not
    /// only a message from here. Removing the linked account is how a player
    /// switches usernames, and keeps the games already imported.
    pub fn link_account(&self, profile_id: i64, platform: Platform, username: &str) -> Result<i64> {
        let existing: Option<(i64, String)> = self
            .conn
            .query_row(
                "SELECT id, username FROM linked_accounts
                 WHERE profile_id = ?1 AND platform = ?2",
                params![profile_id, platform.key()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((id, current)) = existing {
            if current == username {
                return Ok(id);
            }
            anyhow::bail!(
                "{} is already linked as {current}. Remove it first to link a different account.",
                platform.label()
            );
        }
        self.conn.execute(
            "INSERT INTO linked_accounts
                (profile_id, platform, username, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![profile_id, platform.key(), username, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Remove a linked account.
    ///
    /// Imported games stay: the PGNs are the player's own record and the app
    /// works offline, so removing a username must not delete games already
    /// studied. The games lose their account link and keep their platform
    /// tag (`ON DELETE SET NULL` on `games.account_id`).
    pub fn unlink_account(&self, profile_id: i64, account_id: i64) -> Result<bool> {
        let changed = self.conn.execute(
            "DELETE FROM linked_accounts WHERE id = ?1 AND profile_id = ?2",
            params![account_id, profile_id],
        )?;
        Ok(changed == 1)
    }

    /// Every account this profile has linked, oldest first.
    pub fn linked_accounts(&self, profile_id: i64) -> Result<Vec<LinkedAccount>> {
        self.cached(("linked_accounts", profile_id, 0), |conn| {
            let mut stmt = conn.prepare(
                "SELECT a.id, a.platform, a.username, a.last_sync_at, a.created_at,
                        (SELECT COUNT(*) FROM games g WHERE g.account_id = a.id),
                        (SELECT s.status FROM sync_runs s
                         WHERE s.account_id = a.id ORDER BY s.started_at DESC, s.id DESC LIMIT 1)
                 FROM linked_accounts a
                 WHERE a.profile_id = ?1
                 ORDER BY a.created_at, a.id",
            )?;
            let rows = stmt
                .query_map(params![profile_id], |r| {
                    let platform: String = r.get(1)?;
                    Ok(LinkedAccount {
                        id: r.get(0)?,
                        platform: Platform::parse(&platform).unwrap_or(Platform::ChessCom),
                        username: r.get(2)?,
                        last_sync_at: r.get(3)?,
                        created_at: r.get(4)?,
                        games: r.get(5)?,
                        last_status: r.get(6)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    #[cfg(test)]
    pub fn account(&self, profile_id: i64, account_id: i64) -> Result<Option<LinkedAccount>> {
        Ok(self
            .linked_accounts(profile_id)?
            .into_iter()
            .find(|a| a.id == account_id))
    }

    /// Record that an account synced successfully at `when`.
    pub fn mark_account_synced(&self, profile_id: i64, account_id: i64, when: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE linked_accounts SET last_sync_at = ?1 WHERE id = ?2 AND profile_id = ?3",
            params![when, account_id, profile_id],
        )?;
        Ok(())
    }

    // ---- ratings --------------------------------------------------------

    /// Store the platform's current ratings for an account.
    ///
    /// One row per category per sync, so the history is real rather than a
    /// single overwritten value. A category the platform stopped reporting is
    /// simply not written this time; its last known value stays.
    pub fn record_ratings(
        &self,
        profile_id: i64,
        account_id: i64,
        ratings: &[(String, i64)],
    ) -> Result<()> {
        let owned: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM linked_accounts WHERE id = ?1 AND profile_id = ?2)",
            params![account_id, profile_id],
            |r| r.get(0),
        )?;
        if !owned {
            anyhow::bail!("account {account_id} does not belong to profile {profile_id}");
        }
        let when = now();
        let mut stmt = self.conn.prepare(
            "INSERT INTO account_ratings (account_id, category, rating, recorded_at)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (category, rating) in ratings {
            stmt.execute(params![account_id, category, rating, when])?;
        }
        Ok(())
    }

    /// The latest value recorded for each category, scoped to the profile
    /// that owns the linked account.
    pub fn latest_ratings(&self, profile_id: i64, account_id: i64) -> Result<Vec<(String, i64)>> {
        self.cached(("latest_ratings", profile_id, account_id), |conn| {
            let mut stmt = conn.prepare(
                "SELECT r.category, r.rating FROM account_ratings r
                 JOIN linked_accounts a ON a.id = r.account_id
                 WHERE r.account_id = ?2 AND a.profile_id = ?1
                   AND r.rating IS NOT NULL
                   AND r.id = (SELECT r2.id FROM account_ratings r2
                               WHERE r2.account_id = r.account_id
                                 AND r2.category = r.category
                               ORDER BY r2.recorded_at DESC, r2.id DESC LIMIT 1)
                 ORDER BY r.category",
            )?;
            let rows = stmt
                .query_map(params![profile_id, account_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    // ---- sync runs ------------------------------------------------------

    pub fn start_sync_run(
        &self,
        profile_id: i64,
        account_id: i64,
        platform: Platform,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO sync_runs
                (profile_id, account_id, platform, started_at, status)
             VALUES (?1, ?2, ?3, ?4, 'running')",
            params![profile_id, account_id, platform.key(), now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Finish a sync run and record what it produced.
    pub fn finish_sync_run(
        &self,
        run_id: i64,
        status: &str,
        seen: i64,
        added: i64,
        skipped: i64,
        error: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE sync_runs SET finished_at = ?1, status = ?2, games_seen = ?3,
                    games_added = ?4, games_skipped = ?5, error = ?6
             WHERE id = ?7",
            params![now(), status, seen, added, skipped, error, run_id],
        )?;
        Ok(())
    }

    /// Mark runs left as `running` by a crash as interrupted.
    ///
    /// Called when a profile loads. Without this a killed import would leave a
    /// row claiming to be in progress forever, and the UI would show a sync
    /// that can never finish.
    pub fn close_stale_sync_runs(&self, profile_id: i64) -> Result<usize> {
        let changed = self.conn.execute(
            "UPDATE sync_runs SET status = 'failed', finished_at = ?1,
                    error = COALESCE(error, 'Interrupted when the app closed.')
             WHERE profile_id = ?2 AND status = 'running'",
            params![now(), profile_id],
        )?;
        Ok(changed)
    }

    /// Recent sync attempts, newest first, for the history panel.
    pub fn sync_runs(&self, profile_id: i64, limit: u32) -> Result<Vec<SyncRun>> {
        self.cached(("sync_runs", profile_id, limit as i64), |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, account_id, platform, started_at, finished_at, status,
                        games_seen, games_added, games_skipped, error
                 FROM sync_runs WHERE profile_id = ?1
                 ORDER BY started_at DESC, id DESC LIMIT ?2",
            )?;
            let rows = stmt
                .query_map(params![profile_id, limit], |r| {
                    Ok(SyncRun {
                        id: r.get(0)?,
                        account_id: r.get(1)?,
                        platform: r.get(2)?,
                        started_at: r.get(3)?,
                        finished_at: r.get(4)?,
                        status: r.get(5)?,
                        games_seen: r.get(6)?,
                        games_added: r.get(7)?,
                        games_skipped: r.get(8)?,
                        error: r.get(9)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    // ---- imported games -------------------------------------------------

    /// Store one imported game, or report that it is already stored.
    ///
    /// The insert is one statement, so a game is either fully recorded or not
    /// at all. The partial unique index on `(profile_id, url)` is what makes
    /// the second import of the same game a no-op.
    pub fn insert_imported_game(
        &self,
        profile_id: i64,
        account_id: i64,
        platform: Platform,
        game: &ImportedGame,
    ) -> Result<InsertOutcome> {
        // A game with no page to point at cannot be deduplicated, so it is
        // never written; Step 7's importers filter these out before here, and
        // this guard keeps a future caller honest.
        if game.url.trim().is_empty() {
            anyhow::bail!("an imported game needs its platform URL");
        }
        let colour = game.player.map(|c| match c {
            Color::White => "white",
            Color::Black => "black",
        });
        self.conn.execute(
            "INSERT OR IGNORE INTO games
                (profile_id, account_id, platform, external_id, url,
                 white, black, white_elo, black_elo, result, time_control,
                 eco, opening, played_at, pgn, imported_at, time_class, player_colour,
                 rated)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                     ?17, ?18, ?19)",
            params![
                profile_id,
                account_id,
                platform.key(),
                game.external_id,
                game.url,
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
                game.time_class.map(TimeClass::key),
                colour,
                game.rated,
            ],
        )?;
        if self.conn.changes() == 0 {
            return Ok(InsertOutcome::Duplicate);
        }
        Ok(InsertOutcome::Added(self.conn.last_insert_rowid()))
    }

    /// Imported games for a profile, newest game first.
    ///
    /// The PGN is not loaded: lists show the header, and a game's moves are
    /// read only when it opens.
    pub fn library(&self, profile_id: i64, limit: u32) -> Result<Vec<FilterRow>> {
        self.cached(("library", profile_id, limit as i64), |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, white, black, white_elo, black_elo, result, time_class,
                        player_colour, played_at, rated, eco, opening
                 FROM games WHERE profile_id = ?1 AND url IS NOT NULL
                 ORDER BY COALESCE(played_at, imported_at) DESC, id DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![profile_id, limit], row_to_filter)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Games imported through one account.
    #[cfg(test)]
    pub fn account_game_count(&self, account_id: i64) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM games WHERE account_id = ?1",
            params![account_id],
            |r| r.get(0),
        )?)
    }

    /// The platform and URL of a stored game, for traceability in tests.
    #[cfg(test)]
    pub fn game_source(&self, game_id: i64) -> Result<Option<(String, Option<String>)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT platform, url FROM games WHERE id = ?1",
                params![game_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
            )
            .optional()?)
    }

    // ---- review queue ---------------------------------------------------

    /// Add games to the queue, skipping any already present.
    ///
    /// `UNIQUE(profile_id, game_id)` means asking twice is harmless: the queue
    /// keeps one entry per game and returns how many were actually added.
    pub fn enqueue_games(&self, profile_id: i64, game_ids: &[i64]) -> Result<usize> {
        let mut added = 0;
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO review_queue
                    (profile_id, game_id, state, added_at)
                 SELECT ?1, g.id, 'pending', ?2 FROM games g
                 WHERE g.id = ?3 AND g.profile_id = ?1",
            )?;
            for id in game_ids {
                added += stmt.execute(params![profile_id, now(), id])?;
            }
        }
        tx.commit()?;
        Ok(added)
    }

    /// Queue every stored game that matches `filters`.
    ///
    /// With `unreviewed_only`, games that already have a completed review are
    /// left out: the same predicate the unreviewed badge counts. Filters are
    /// applied with [`ImportFilters`] itself, so the queue and the importer
    /// cannot disagree about what "rapid games as White" means.
    pub fn enqueue_matching(
        &self,
        profile_id: i64,
        filters: &ImportFilters,
        unreviewed_only: bool,
    ) -> Result<usize> {
        let ids: Vec<i64> = self
            .review_candidates(profile_id, unreviewed_only)?
            .into_iter()
            .filter(|row| filters.matches(row))
            .map(|row| row.id)
            .collect();
        self.enqueue_games(profile_id, &ids)
    }

    /// The stored games a queue could be built from, with their review state.
    fn review_candidates(&self, profile_id: i64, unreviewed_only: bool) -> Result<Vec<FilterRow>> {
        let sql = if unreviewed_only {
            "SELECT g.id, g.white, g.black, g.white_elo, g.black_elo, g.result,
                    g.time_class, g.player_colour, g.played_at, g.rated, g.eco, g.opening
             FROM games g
             WHERE g.profile_id = ?1
               AND NOT EXISTS (
                   SELECT 1 FROM reviews r
                   WHERE r.game_id = g.id AND r.accuracy_white IS NOT NULL
               )
             ORDER BY COALESCE(g.played_at, g.imported_at) DESC, g.id DESC"
        } else {
            "SELECT g.id, g.white, g.black, g.white_elo, g.black_elo, g.result,
                    g.time_class, g.player_colour, g.played_at, g.rated, g.eco, g.opening
             FROM games g
             WHERE g.profile_id = ?1
             ORDER BY COALESCE(g.played_at, g.imported_at) DESC, g.id DESC"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map(params![profile_id], row_to_filter)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Queued games in the order they should be reviewed: unfinished first,
    /// oldest added first, finished ones last.
    pub fn queue(&self, profile_id: i64) -> Result<Vec<QueueItem>> {
        self.cached(("queue", profile_id, 0), |conn| {
            let mut stmt = conn.prepare(
                "SELECT q.id, q.game_id, q.state, q.note, q.added_at, q.finished_at,
                        g.white, g.black, g.result, g.played_at
                 FROM review_queue q JOIN games g ON g.id = q.game_id
                 WHERE q.profile_id = ?1
                 ORDER BY CASE q.state WHEN 'running' THEN 0 WHEN 'pending' THEN 1 ELSE 2 END,
                          q.added_at, q.id",
            )?;
            let rows = stmt
                .query_map(params![profile_id], |r| {
                    let state: String = r.get(2)?;
                    Ok(QueueItem {
                        id: r.get(0)?,
                        game_id: r.get(1)?,
                        state: QueueState::parse(&state).unwrap_or(QueueState::Pending),
                        note: r.get(3)?,
                        added_at: r.get(4)?,
                        finished_at: r.get(5)?,
                        white: r.get(6)?,
                        black: r.get(7)?,
                        result: r.get(8)?,
                        played_at: r.get(9)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// One queued game by its queue id, for "review just this one".
    pub fn queue_item(&self, profile_id: i64, item_id: i64) -> Result<Option<QueueItem>> {
        self.cached(("queue_item", profile_id, item_id), |conn| {
            let mut stmt = conn.prepare(
                "SELECT q.id, q.game_id, q.state, q.note, q.added_at, q.finished_at,
                        g.white, g.black, g.result, g.played_at
                 FROM review_queue q JOIN games g ON g.id = q.game_id
                 WHERE q.profile_id = ?1 AND q.id = ?2",
            )?;
            let item = stmt
                .query_row(params![profile_id, item_id], |r| {
                    let state: String = r.get(2)?;
                    Ok(QueueItem {
                        id: r.get(0)?,
                        game_id: r.get(1)?,
                        state: QueueState::parse(&state).unwrap_or(QueueState::Pending),
                        note: r.get(3)?,
                        added_at: r.get(4)?,
                        finished_at: r.get(5)?,
                        white: r.get(6)?,
                        black: r.get(7)?,
                        result: r.get(8)?,
                        played_at: r.get(9)?,
                    })
                })
                .optional()?;
            Ok(item)
        })
    }

    pub fn queue_counts(&self, profile_id: i64) -> Result<QueueCounts> {
        self.cached(("queue_counts", profile_id, 0), |conn| {
            let mut stmt = conn.prepare(
                "SELECT state, COUNT(*) FROM review_queue WHERE profile_id = ?1 GROUP BY state",
            )?;
            let mut counts = QueueCounts::default();
            let rows = stmt.query_map(params![profile_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (state, n) = row?;
                match QueueState::parse(&state) {
                    Some(QueueState::Pending) => counts.pending = n,
                    Some(QueueState::Running) => counts.running = n,
                    Some(QueueState::Done) => counts.done = n,
                    Some(QueueState::Failed) => counts.failed = n,
                    Some(QueueState::Skipped) => counts.skipped = n,
                    None => {}
                }
            }
            Ok(counts)
        })
    }

    /// Move one queued game to a new state.
    pub fn set_queue_state(
        &self,
        profile_id: i64,
        item_id: i64,
        state: QueueState,
        note: Option<&str>,
    ) -> Result<bool> {
        let finished_at = state.is_finished().then(now);
        let changed = self.conn.execute(
            "UPDATE review_queue SET state = ?1, note = ?2, finished_at = ?3
             WHERE id = ?4 AND profile_id = ?5",
            params![state.key(), note, finished_at, item_id, profile_id],
        )?;
        Ok(changed == 1)
    }

    /// The next game the runner should review.
    ///
    /// A `running` row means the app closed mid-game; it is picked up before
    /// anything newer so progress is never silently skipped.
    pub fn next_queue_item(&self, profile_id: i64) -> Result<Option<QueueItem>> {
        Ok(self
            .queue(profile_id)?
            .into_iter()
            .find(|item| matches!(item.state, QueueState::Pending | QueueState::Running)))
    }

    /// Turn rows left `running` by a crash back into `pending`.
    ///
    /// Called when a profile loads, so a queue survives closing the app and can
    /// always be resumed.
    pub fn reset_running_queue(&self, profile_id: i64) -> Result<usize> {
        let changed = self.conn.execute(
            "UPDATE review_queue SET state = 'pending'
             WHERE profile_id = ?1 AND state = 'running'",
            params![profile_id],
        )?;
        Ok(changed)
    }

    /// Remove every finished item, keeping the queue itself.
    pub fn clear_finished_queue(&self, profile_id: i64) -> Result<usize> {
        let changed = self.conn.execute(
            "DELETE FROM review_queue
             WHERE profile_id = ?1 AND state IN ('done', 'failed', 'skipped')",
            params![profile_id],
        )?;
        Ok(changed)
    }

    /// Remove one queued game by its queue id.
    pub fn remove_queue_item(&self, profile_id: i64, item_id: i64) -> Result<bool> {
        let changed = self.conn.execute(
            "DELETE FROM review_queue WHERE id = ?1 AND profile_id = ?2",
            params![item_id, profile_id],
        )?;
        Ok(changed == 1)
    }

    /// Games whose review already exists at `settings_hash`.
    ///
    /// Used by the queue to skip work rather than re-analyse a game it has
    /// already graded with the same engine and settings.
    pub fn reviewed_at(&self, profile_id: i64, game_id: i64, settings_hash: &str) -> Result<bool> {
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(
                 SELECT 1 FROM reviews r JOIN games g ON g.id = r.game_id
                 WHERE r.game_id = ?2 AND r.settings_hash = ?3 AND g.profile_id = ?1
             )",
            params![profile_id, game_id, settings_hash],
            |r| r.get(0),
        )?;
        Ok(exists)
    }

    /// Game ids that have failed in the queue, with the reason, for the
    /// failure report.
    pub fn queue_failures(&self, profile_id: i64) -> Result<Vec<(i64, String, String)>> {
        self.cached(("queue_failures", profile_id, 0), |conn| {
            let mut stmt = conn.prepare(
                "SELECT g.id, g.white || ' vs ' || g.black, COALESCE(q.note, '')
                 FROM review_queue q JOIN games g ON g.id = q.game_id
                 WHERE q.profile_id = ?1 AND q.state = 'failed'
                 ORDER BY q.finished_at DESC, q.id DESC",
            )?;
            let rows = stmt
                .query_map(params![profile_id], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }
}

fn row_to_filter(r: &rusqlite::Row<'_>) -> rusqlite::Result<FilterRow> {
    let time_class: Option<String> = r.get(6)?;
    let colour: Option<String> = r.get(7)?;
    Ok(FilterRow {
        id: r.get(0)?,
        white: r.get(1)?,
        black: r.get(2)?,
        white_elo: r.get(3)?,
        black_elo: r.get(4)?,
        result: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
        time_class: time_class.as_deref().and_then(TimeClass::parse),
        player_colour: colour.as_deref().and_then(|c| match c {
            "white" => Some(Color::White),
            "black" => Some(Color::Black),
            _ => None,
        }),
        played_at: r.get(8)?,
        rated: r.get::<_, i64>(9)? != 0,
        eco: r.get(10)?,
        opening: r.get(11)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn imported(url: &str, player: Color) -> ImportedGame {
        ImportedGame {
            external_id: url.rsplit('/').next().unwrap_or("1").to_string(),
            url: url.to_string(),
            white: "Me".into(),
            black: "Them".into(),
            white_elo: Some(1500),
            black_elo: Some(1600),
            result: "1-0".into(),
            time_control: Some("600".into()),
            eco: Some("B10".into()),
            opening: Some("Caro-Kann Defence".into()),
            played_at: Some(1_700_000_000),
            rated: true,
            time_class: Some(TimeClass::Rapid),
            variant: None,
            pgn: "[White \"Me\"]\n[Black \"Them\"]\n[Result \"1-0\"]\n\n1. e4 c6 1-0".into(),
            player: Some(player),
        }
    }

    fn db_with_profile() -> (Db, i64) {
        let db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("Player", "pawn").unwrap();
        (db, profile)
    }

    #[test]
    fn linking_the_same_name_twice_keeps_one_account() {
        let (db, profile) = db_with_profile();
        let a = db
            .link_account(profile, Platform::ChessCom, "Player")
            .unwrap();
        let b = db
            .link_account(profile, Platform::ChessCom, "Player")
            .unwrap();
        assert_eq!(a, b);
        assert_eq!(db.linked_accounts(profile).unwrap().len(), 1);

        // A different platform is a different account, even with one name.
        let c = db
            .link_account(profile, Platform::Lichess, "Player")
            .unwrap();
        assert_ne!(a, c);
        assert_eq!(db.linked_accounts(profile).unwrap().len(), 2);
    }

    #[test]
    fn relinking_an_account_keeps_its_last_sync_cursor() {
        let (db, profile) = db_with_profile();
        let id = db
            .link_account(profile, Platform::ChessCom, "Player")
            .unwrap();
        assert_eq!(db.linked_accounts(profile).unwrap()[0].last_sync_at, None);
        db.mark_account_synced(profile, id, 1_700_000_000).unwrap();

        // Re-linking the same username returns the existing row, still
        // carrying the timestamp a resumed import starts from.
        let again = db
            .link_account(profile, Platform::ChessCom, "Player")
            .unwrap();
        assert_eq!(again, id);
        let account = db
            .linked_accounts(profile)
            .unwrap()
            .into_iter()
            .find(|a| a.id == again)
            .unwrap();
        assert_eq!(account.last_sync_at, Some(1_700_000_000));
    }

    #[test]
    fn accounts_are_isolated_per_profile() {
        let db = Db::open_in_memory().unwrap();
        let one = db.create_profile("One", "").unwrap();
        let two = db.create_profile("Two", "").unwrap();
        db.link_account(one, Platform::Lichess, "Alpha").unwrap();
        assert_eq!(db.linked_accounts(one).unwrap().len(), 1);
        assert!(db.linked_accounts(two).unwrap().is_empty());
        // And unlinking one profile's account cannot touch another's.
        let account = db.linked_accounts(one).unwrap()[0].id;
        assert!(!db.unlink_account(two, account).unwrap());
        assert!(db.unlink_account(one, account).unwrap());
    }

    #[test]
    fn an_imported_game_is_stored_once() {
        let (db, profile) = db_with_profile();
        let account = db.link_account(profile, Platform::ChessCom, "Me").unwrap();
        let game = imported("https://www.chess.com/game/live/1", Color::White);
        let first = db
            .insert_imported_game(profile, account, Platform::ChessCom, &game)
            .unwrap();
        assert!(matches!(first, InsertOutcome::Added(_)));
        let second = db
            .insert_imported_game(profile, account, Platform::ChessCom, &game)
            .unwrap();
        assert_eq!(second, InsertOutcome::Duplicate);
        assert_eq!(db.account_game_count(account).unwrap(), 1);
    }

    #[test]
    fn a_game_without_a_url_is_refused() {
        let (db, profile) = db_with_profile();
        let account = db.link_account(profile, Platform::Lichess, "Me").unwrap();
        let mut game = imported("https://lichess.org/abcd1234", Color::White);
        game.url.clear();
        assert!(
            db.insert_imported_game(profile, account, Platform::Lichess, &game)
                .is_err()
        );
    }

    #[test]
    fn two_profiles_may_store_the_same_platform_game() {
        let db = Db::open_in_memory().unwrap();
        let one = db.create_profile("One", "").unwrap();
        let two = db.create_profile("Two", "").unwrap();
        let a1 = db.link_account(one, Platform::Lichess, "One").unwrap();
        let a2 = db.link_account(two, Platform::Lichess, "Two").unwrap();
        let game = imported("https://lichess.org/xyz98765", Color::White);
        assert!(matches!(
            db.insert_imported_game(one, a1, Platform::Lichess, &game)
                .unwrap(),
            InsertOutcome::Added(_)
        ));
        assert!(matches!(
            db.insert_imported_game(two, a2, Platform::Lichess, &game)
                .unwrap(),
            InsertOutcome::Added(_)
        ));
    }

    #[test]
    fn removing_an_account_keeps_its_games() {
        let (db, profile) = db_with_profile();
        let account = db.link_account(profile, Platform::ChessCom, "Me").unwrap();
        let id = match db
            .insert_imported_game(
                profile,
                account,
                Platform::ChessCom,
                &imported("https://www.chess.com/game/live/9", Color::White),
            )
            .unwrap()
        {
            InsertOutcome::Added(id) => id,
            InsertOutcome::Duplicate => panic!("first insert cannot be a duplicate"),
        };
        assert!(db.unlink_account(profile, account).unwrap());
        assert!(db.linked_accounts(profile).unwrap().is_empty());
        // The game is still there, still tagged with its platform, but no
        // longer attached to a username.
        let (platform, url) = db.game_source(id).unwrap().unwrap();
        assert_eq!(platform, "chesscom");
        assert_eq!(url.as_deref(), Some("https://www.chess.com/game/live/9"));
        assert_eq!(db.library(profile, 10).unwrap().len(), 1);
    }

    #[test]
    fn a_failed_sync_run_is_recorded_with_its_reason() {
        let (db, profile) = db_with_profile();
        let account = db.link_account(profile, Platform::ChessCom, "Me").unwrap();
        let run = db
            .start_sync_run(profile, account, Platform::ChessCom)
            .unwrap();
        let running = &db.sync_runs(profile, 10).unwrap()[0];
        assert!(running.is_running());
        assert_eq!(running.account_id, Some(account));

        db.finish_sync_run(run, "failed", 40, 12, 28, Some("HTTP 500"))
            .unwrap();
        let done = &db.sync_runs(profile, 10).unwrap()[0];
        assert!(!done.is_running());
        assert_eq!(done.status, "failed");
        assert_eq!(done.games_seen, 40);
        assert_eq!(done.games_added, 12);
        assert_eq!(done.error.as_deref(), Some("HTTP 500"));
    }

    #[test]
    fn an_interrupted_run_is_closed_on_the_next_launch() {
        let (db, profile) = db_with_profile();
        let account = db.link_account(profile, Platform::Lichess, "Me").unwrap();
        db.start_sync_run(profile, account, Platform::Lichess)
            .unwrap();
        assert_eq!(db.close_stale_sync_runs(profile).unwrap(), 1);
        let run = &db.sync_runs(profile, 10).unwrap()[0];
        assert_eq!(run.status, "failed");
        assert!(run.error.as_deref().unwrap().contains("Interrupted"));
        // Closing again changes nothing.
        assert_eq!(db.close_stale_sync_runs(profile).unwrap(), 0);
    }

    #[test]
    fn ratings_keep_a_history_and_report_the_latest() {
        let (db, profile) = db_with_profile();
        let account = db.link_account(profile, Platform::Lichess, "Me").unwrap();
        db.record_ratings(
            profile,
            account,
            &[("blitz".into(), 1800), ("rapid".into(), 1900)],
        )
        .unwrap();
        db.record_ratings(profile, account, &[("blitz".into(), 1850)])
            .unwrap();
        let latest = db.latest_ratings(profile, account).unwrap();
        assert!(latest.contains(&("blitz".to_string(), 1850)));
        assert!(latest.contains(&("rapid".to_string(), 1900)));
        // One value per category, never a duplicate row leaking through.
        assert_eq!(latest.iter().filter(|(c, _)| c == "blitz").count(), 1);
        // The history itself is kept.
        let history: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM account_ratings WHERE account_id = ?1 AND category = 'blitz'",
                params![account],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(history, 2);
    }

    #[test]
    fn queueing_the_same_game_twice_is_harmless() {
        let (db, profile) = db_with_profile();
        let account = db.link_account(profile, Platform::Lichess, "Me").unwrap();
        let id = match db
            .insert_imported_game(
                profile,
                account,
                Platform::Lichess,
                &imported("https://lichess.org/aaaaaaaa", Color::White),
            )
            .unwrap()
        {
            InsertOutcome::Added(id) => id,
            InsertOutcome::Duplicate => unreachable!(),
        };
        assert_eq!(db.enqueue_games(profile, &[id, id]).unwrap(), 1);
        assert_eq!(db.enqueue_games(profile, &[id]).unwrap(), 0);
        assert_eq!(db.queue_counts(profile).unwrap().pending, 1);
    }

    #[test]
    fn a_game_from_another_profile_cannot_be_queued() {
        let db = Db::open_in_memory().unwrap();
        let one = db.create_profile("One", "").unwrap();
        let two = db.create_profile("Two", "").unwrap();
        let account = db.link_account(one, Platform::Lichess, "One").unwrap();
        let id = match db
            .insert_imported_game(
                one,
                account,
                Platform::Lichess,
                &imported("https://lichess.org/bbbbbbbb", Color::White),
            )
            .unwrap()
        {
            InsertOutcome::Added(id) => id,
            InsertOutcome::Duplicate => unreachable!(),
        };
        assert_eq!(db.enqueue_games(two, &[id]).unwrap(), 0);
        assert!(db.queue(two).unwrap().is_empty());
    }

    #[test]
    fn queue_filters_read_the_game_from_the_players_side() {
        let (db, profile) = db_with_profile();
        let account = db.link_account(profile, Platform::Lichess, "Me").unwrap();
        // A game the player won with White, and one they lost with Black.
        let win = match db
            .insert_imported_game(
                profile,
                account,
                Platform::Lichess,
                &imported("https://lichess.org/cccccccc", Color::White),
            )
            .unwrap()
        {
            InsertOutcome::Added(id) => id,
            _ => unreachable!(),
        };
        let mut black = imported("https://lichess.org/dddddddd", Color::Black);
        black.result = "1-0".into();
        black.time_class = Some(TimeClass::Blitz);
        black.black_elo = Some(1200);
        let loss = match db
            .insert_imported_game(profile, account, Platform::Lichess, &black)
            .unwrap()
        {
            InsertOutcome::Added(id) => id,
            _ => unreachable!(),
        };

        let as_white = ImportFilters {
            colour: Some(Color::White),
            ..Default::default()
        };
        assert_eq!(db.enqueue_matching(profile, &as_white, true).unwrap(), 1);
        assert_eq!(db.queue(profile).unwrap()[0].game_id, win);

        let blitz = ImportFilters {
            time_class: Some(TimeClass::Blitz),
            ..Default::default()
        };
        assert_eq!(db.enqueue_matching(profile, &blitz, true).unwrap(), 1);
        assert!(db.queue(profile).unwrap().iter().any(|i| i.game_id == loss));

        // Opponent rating range: the Black game's opponent was 1500.
        let strong = ImportFilters {
            min_opponent_elo: Some(1550),
            ..Default::default()
        };
        assert_eq!(db.enqueue_matching(profile, &strong, true).unwrap(), 0);
    }

    #[test]
    fn a_reviewed_game_is_not_queued_again_when_unreviewed_is_asked_for() {
        let (db, profile) = db_with_profile();
        let account = db.link_account(profile, Platform::Lichess, "Me").unwrap();
        let id = match db
            .insert_imported_game(
                profile,
                account,
                Platform::Lichess,
                &imported("https://lichess.org/eeeeeeee", Color::White),
            )
            .unwrap()
        {
            InsertOutcome::Added(id) => id,
            _ => unreachable!(),
        };
        let mut db = db;
        db.save_review(
            profile,
            id,
            &crate::data::ReviewInput {
                engine_name: "Stockfish",
                engine_version: "19",
                nnue: None,
                settings_hash: "review|Stockfish 19|multipv=3|depth=12",
                accuracy_white: Some(80.0),
                accuracy_black: Some(70.0),
                depth: Some(12),
                thresholds: None,
                accuracy_config: None,
                moves: Vec::new(),
            },
        )
        .unwrap();
        assert_eq!(db.unreviewed_count(profile).unwrap(), 0);
        assert_eq!(
            db.enqueue_matching(profile, &ImportFilters::default(), true)
                .unwrap(),
            0
        );
        // Asking for every game, reviewed or not, does queue it.
        assert_eq!(
            db.enqueue_matching(profile, &ImportFilters::default(), false)
                .unwrap(),
            1
        );
    }

    #[test]
    fn a_crashed_queue_item_returns_to_pending() {
        let (db, profile) = db_with_profile();
        let account = db.link_account(profile, Platform::Lichess, "Me").unwrap();
        let id = match db
            .insert_imported_game(
                profile,
                account,
                Platform::Lichess,
                &imported("https://lichess.org/ffffffff", Color::White),
            )
            .unwrap()
        {
            InsertOutcome::Added(id) => id,
            _ => unreachable!(),
        };
        db.enqueue_games(profile, &[id]).unwrap();
        let item = db.queue(profile).unwrap()[0].id;
        db.set_queue_state(profile, item, QueueState::Running, None)
            .unwrap();
        assert_eq!(db.queue_counts(profile).unwrap().running, 1);
        assert_eq!(db.reset_running_queue(profile).unwrap(), 1);
        let counts = db.queue_counts(profile).unwrap();
        assert_eq!(counts.running, 0);
        assert_eq!(counts.pending, 1);
        // And the queue picks it up again rather than losing it.
        assert!(db.next_queue_item(profile).unwrap().is_some());
    }

    #[test]
    fn finished_items_can_be_cleared_without_touching_the_rest() {
        let (db, profile) = db_with_profile();
        let account = db.link_account(profile, Platform::Lichess, "Me").unwrap();
        let mut ids = Vec::new();
        for n in 0..3 {
            let url = format!("https://lichess.org/gggg000{n}");
            if let InsertOutcome::Added(id) = db
                .insert_imported_game(
                    profile,
                    account,
                    Platform::Lichess,
                    &imported(&url, Color::White),
                )
                .unwrap()
            {
                ids.push(id);
            }
        }
        db.enqueue_games(profile, &ids).unwrap();
        let items = db.queue(profile).unwrap();
        db.set_queue_state(profile, items[0].id, QueueState::Done, None)
            .unwrap();
        db.set_queue_state(
            profile,
            items[1].id,
            QueueState::Failed,
            Some("engine died"),
        )
        .unwrap();
        assert_eq!(db.clear_finished_queue(profile).unwrap(), 2);
        let counts = db.queue_counts(profile).unwrap();
        assert_eq!(counts.pending, 1);
        assert_eq!(counts.done, 0);
        assert!(db.queue_failures(profile).unwrap().is_empty());
    }

    #[test]
    fn queue_counts_expose_progress() {
        let counts = QueueCounts {
            pending: 0,
            running: 0,
            done: 3,
            failed: 1,
            skipped: 0,
        };
        assert_eq!(counts.total(), 4);
        assert!((counts.progress() - 1.0).abs() < f32::EPSILON);
        assert_eq!(QueueCounts::default().progress(), 1.0);
        assert!(QueueCounts::default().is_empty());
    }

    #[test]
    fn a_second_username_on_the_same_platform_is_refused() {
        let (db, profile) = db_with_profile();
        let first = db
            .link_account(profile, Platform::ChessCom, "First")
            .unwrap();
        // Same name again: idempotent, not a second row.
        assert_eq!(
            db.link_account(profile, Platform::ChessCom, "First")
                .unwrap(),
            first
        );
        // A different name on the same platform is refused, with a message
        // that names both the platform and the account holding the slot.
        let err = db
            .link_account(profile, Platform::ChessCom, "Second")
            .unwrap_err()
            .to_string();
        assert!(err.contains("Chess.com"), "{err}");
        assert!(err.contains("First"), "{err}");
        let accounts = db.linked_accounts(profile).unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].username, "First");

        // The other platform is still free: one Chess.com and one Lichess.
        let lichess = db
            .link_account(profile, Platform::Lichess, "Second")
            .unwrap();
        assert_ne!(lichess, first);
        assert_eq!(db.linked_accounts(profile).unwrap().len(), 2);

        // Removing the Chess.com account frees the slot for a new username.
        assert!(db.unlink_account(profile, first).unwrap());
        let replacement = db
            .link_account(profile, Platform::ChessCom, "Second")
            .unwrap();
        let accounts = db.linked_accounts(profile).unwrap();
        assert_eq!(accounts.len(), 2);
        assert!(
            accounts
                .iter()
                .any(|a| a.id == replacement && a.username == "Second")
        );
    }

    #[test]
    fn the_one_account_limit_is_per_profile() {
        let db = Db::open_in_memory().unwrap();
        let one = db.create_profile("One", "").unwrap();
        let two = db.create_profile("Two", "").unwrap();
        db.link_account(one, Platform::ChessCom, "Alpha").unwrap();
        // The other profile still has its own Chess.com slot.
        db.link_account(two, Platform::ChessCom, "Beta").unwrap();
        assert_eq!(db.linked_accounts(one).unwrap()[0].username, "Alpha");
        assert_eq!(db.linked_accounts(two).unwrap()[0].username, "Beta");
    }

    #[test]
    fn the_database_itself_refuses_a_duplicate_platform_account() {
        let (db, profile) = db_with_profile();
        db.link_account(profile, Platform::Lichess, "Me").unwrap();
        let raw = db.conn().execute(
            "INSERT INTO linked_accounts (profile_id, platform, username, created_at)
             VALUES (?1, 'lichess', 'Other', 1)",
            params![profile],
        );
        assert!(
            raw.is_err(),
            "the unique index must reject a second Lichess row"
        );
    }

    #[test]
    fn migrating_to_v5_keeps_one_account_and_reattaches_its_games() {
        let db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("Player", "").unwrap();
        // Simulate a V4 database that had two Chess.com usernames: roll the
        // schema back to V4's shape, insert both, and give the second a game.
        db.conn()
            .execute_batch(
                "DROP TABLE puzzle_rush_scores;
                 DROP TABLE puzzle_daily_results;
                 DROP TABLE today_days;
                 DROP TABLE today_progress;
                 DROP TABLE vision_scores;
                 DROP TABLE opening_library;
                 DROP TABLE opening_pack_meta;
                 DROP TABLE opening_pack_positions;
                 DROP TABLE opening_pack_moves;
                 DROP TABLE opening_eval_cache;
                 DROP TABLE course_drafts;
                 DROP INDEX idx_lessons_course_key;
                 ALTER TABLE courses DROP COLUMN language;
                 ALTER TABLE courses DROP COLUMN created;
                 ALTER TABLE courses DROP COLUMN description;
                 ALTER TABLE courses DROP COLUMN content_hash;
                 ALTER TABLE lessons DROP COLUMN lesson_key;
                 ALTER TABLE lesson_progress DROP COLUMN resume_step;
                 ALTER TABLE lesson_progress DROP COLUMN ease;
                 ALTER TABLE lesson_progress DROP COLUMN interval_days;
                 ALTER TABLE lesson_progress DROP COLUMN due_at;
                 ALTER TABLE lesson_progress DROP COLUMN state;
                 ALTER TABLE lesson_progress DROP COLUMN reviews;
                 ALTER TABLE lesson_progress DROP COLUMN lapses;
                 ALTER TABLE repertoire_lines DROP COLUMN state;
                 ALTER TABLE repertoire_lines DROP COLUMN last_reviewed_at;
                 DROP INDEX idx_linked_accounts_platform;
                 ALTER TABLE review_moves DROP COLUMN themes;
                 DROP TABLE puzzle_profile;
                 DROP TABLE puzzle_band_mastery;
                 DROP TABLE mistake_puzzles;
                 DROP INDEX idx_attempts_profile_puzzle;
                 DROP INDEX idx_pathway_nodes_source;
                 DROP INDEX idx_pathway_edges_child;
                 ALTER TABLE puzzles DROP COLUMN rating_deviation;
                 ALTER TABLE puzzles DROP COLUMN opening_tags;
                 ALTER TABLE puzzle_attempts DROP COLUMN attempted_move;
                 ALTER TABLE puzzle_attempts DROP COLUMN source;
                 ALTER TABLE review_moves DROP COLUMN alternatives;
                 ALTER TABLE pathway_nodes DROP COLUMN source_key;
                 ALTER TABLE pathway_nodes DROP COLUMN layer;
                 ALTER TABLE pathway_nodes DROP COLUMN sort_order;
                 ALTER TABLE player_profile DROP COLUMN reviewed_games;
                 ALTER TABLE player_profile DROP COLUMN recompute_count;
                 PRAGMA user_version = 4;",
            )
            .unwrap();
        let keep = {
            db.conn()
                .execute(
                    "INSERT INTO linked_accounts (profile_id, platform, username, created_at)
                     VALUES (?1, 'chesscom', 'First', 10)",
                    params![profile],
                )
                .unwrap();
            db.conn().last_insert_rowid()
        };
        let drop = {
            db.conn()
                .execute(
                    "INSERT INTO linked_accounts (profile_id, platform, username, created_at)
                     VALUES (?1, 'chesscom', 'Second', 20)",
                    params![profile],
                )
                .unwrap();
            db.conn().last_insert_rowid()
        };
        db.conn()
            .execute(
                "INSERT INTO games (profile_id, account_id, platform, url, white, black, result, pgn, imported_at)
                 VALUES (?1, ?2, 'chesscom', 'https://www.chess.com/game/live/9', 'Second', 'Them', '1-0', '1. e4 1-0', 1)",
                params![profile, drop],
            )
            .unwrap();
        let game_id = db.conn().last_insert_rowid();

        let mut db = db;
        db.migrate().unwrap();

        let accounts = db.linked_accounts(profile).unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].id, keep);
        assert_eq!(accounts[0].username, "First");
        // The game imported through the dropped duplicate now points at the
        // surviving account, so it does not silently vanish from the account.
        let account_id: Option<i64> = db
            .conn()
            .query_row(
                "SELECT account_id FROM games WHERE id = ?1",
                params![game_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(account_id, Some(keep));
        // And the rule now holds at the database level.
        let raw = db.conn().execute(
            "INSERT INTO linked_accounts (profile_id, platform, username, created_at)
             VALUES (?1, 'chesscom', 'Third', 30)",
            params![profile],
        );
        assert!(raw.is_err());
    }
}
