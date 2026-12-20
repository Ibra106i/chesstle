//! Screen 5: Accounts & Import, with the game archive.
//!
//! Three pieces, in order: the linked-account card (Chess.com and Lichess,
//! each with its status, last sync and secondary Sync/Import controls), one
//! filter row, and the game archive as fixed-height virtualized rows with a
//! final-position thumbnail, both players, result, accuracy/Review and date.
//! Selecting rows reveals a compact action bar whose only primary button
//! queues the selection (or opens Review when a row is clicked).
//!
//! Sync, link validation, filter persistence and the queue are the same
//! worker jobs as before; the import itself still runs off the interface
//! thread in [`crate::import::worker`], and PGN files go through the same
//! `db_job` path. Only rows intersected by the scroll viewport (plus a small
//! buffer) are painted, and replays for thumbnails are parsed lazily in
//! batches, so a large archive scrolls smoothly.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Rect, RichText, Sense,
    Stroke, Ui, pos2, vec2,
};
use shakmaty::Color as PieceColour;

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::{fonts, icons};
use crate::data::catalog::{
    CatalogRow, Replay, move_count_label, replay_final, termination_label,
};
use crate::data::library::LinkedAccount;
use crate::data::pgn_import::{PgnImportReport, import_pgn_file};
use crate::data::{format_date, parse_date};
use crate::import::lichess::StreamFormat;
use crate::import::sync::AccountTarget;
use crate::import::worker::{SyncJob, SyncRequest};
use crate::import::{ImportFilters, Platform, PlayerResult, TimeClass, validate_username};
use crate::jobs::Job;
use crate::theme::{
    ARCHIVE_ACTION_BAR_H, ARCHIVE_BUFFER_ROWS, ARCHIVE_CARD_GAP, ARCHIVE_CHECK_W,
    ARCHIVE_DATE_W, ARCHIVE_FILTER_GAP, ARCHIVE_FILTER_H, ARCHIVE_LINE_GAP, ARCHIVE_LINE_H,
    ARCHIVE_META_SIZE, ARCHIVE_PLAYER_SIZE, ARCHIVE_PROGRESS_H, ARCHIVE_REPLAY_BATCH,
    ARCHIVE_RESULT_ICON, ARCHIVE_RESULT_W, ARCHIVE_ROW_GAP, ARCHIVE_ROW_H, ARCHIVE_ROW_PAD_X,
    ARCHIVE_SEARCH_W, ARCHIVE_SMALL_SIZE, ARCHIVE_SORT_W, ARCHIVE_SOURCE_W, ARCHIVE_SQ,
    ARCHIVE_SQ_GAP, ARCHIVE_THUMB, ARCHIVE_THUMB_GAP, ARCHIVE_TIME_W, ARCHIVE_TOP_ROW_H, Theme,
};
use crate::ui::board;
use crate::ui::screens::game_review::ReviewScreen;
use crate::ui::widgets::{self, ButtonKind};

/// The Lichess token, stored per profile and never written to a log or a run.
pub const TOKEN_KEY: &str = "lichess.token";
/// The filters, as JSON, so the importer and the queue agree after a restart.
pub const FILTERS_KEY: &str = "import.filters";
/// Which Lichess export to read: NDJSON carries more per game, PGN is the
/// fallback the same endpoint offers.
pub const FORMAT_KEY: &str = "lichess.format";

const RESULT_FILTER_W: f32 = 112.0;
const PLATFORM_LABEL_W: f32 = 84.0;
const SYNC_BUTTON_W: f32 = 118.0;
const TOGGLE_TRACK_W: f32 = 32.0;
const TOGGLE_TRACK_H: f32 = 18.0;
const TOGGLE_KNOB: f32 = 12.0;
const TOGGLE_GAP: f32 = 6.0;
const TOGGLE_LABEL_W: f32 = 96.0;
const SEARCH_MIN_W: f32 = 132.0;
const ELO_W: f32 = 48.0;
const DIFF_W: f32 = 42.0;
const MOVE_W: f32 = 64.0;
const TERM_W: f32 = 104.0;
const THUMB_HOVER_RADIUS: f32 = 4.0;
const ROW_INNER_PAD_Y: f32 = 4.0;
const CELL_GAP: f32 = 5.0;
const CHECKBOX_SIZE: f32 = 18.0;
const CHECKBOX_RADIUS: f32 = 4.0;
const CHECKBOX_STROKE: f32 = 2.0;
const CHECKBOX_INSET: f32 = 3.2;
const CHECKBOX_CENTER_OFFSET: f32 = 1.8;
const PROGRESS_SEGMENT: f32 = 0.32;
const PROGRESS_SPEED: f32 = 0.42;
const PROGRESS_RADIUS: u8 = 2;
const ROW_RADIUS: u8 = 8;
const CLOCK_ICON: f32 = 12.0;
const CLOCK_LABEL_H: f32 = 13.0;
const ICON_TOP_GAP: f32 = 8.0;
const META_TOP_GAP: f32 = 6.0;
const EMPTY_ROW_H: f32 = 64.0;

type ReplayBatch = (Vec<i64>, Job<Result<Vec<(i64, Option<Replay>)>, String>>);

/// Screen-local state, kept on the app so a route change does not lose typing.
pub struct AccountsUi {
    pub username: String,
    pub lichess_username: String,
    pub error: Option<String>,
    pub token: String,
    pub token_seeded: bool,
    pub filters: ImportFilters,
    /// Which Lichess export the importer should read.
    pub format: StreamFormat,
    pub seeded: bool,
    #[allow(dead_code)]
    pub since_text: String,
    #[allow(dead_code)]
    pub until_text: String,
    #[allow(dead_code)]
    pub min_elo_text: String,
    #[allow(dead_code)]
    pub max_elo_text: String,
    #[allow(dead_code)]
    pub max_games_text: String,
    #[allow(dead_code)]
    pub opening_text: String,
    pub notice: Option<String>,
    /// Imported games for the archive, read off the interface thread.
    rows: Vec<CatalogRow>,
    rows_loaded: bool,
    rows_profile: i64,
    rows_dirty: bool,
    rows_job: Option<Job<Result<Vec<CatalogRow>, String>>>,
    rows_rev: u64,
    was_syncing: bool,
    /// Saved filters/format/token loaded on a worker (DB + JSON parse).
    seed_job: Option<Job<Result<SeedData, String>>>,
    /// The one blocking action in flight (link or queue).
    action_job: Option<Job<Result<AccountsDone, String>>>,
    action_kind: Option<ActionKind>,
    /// Archive filters, search and sort. Applied in [`AccountsUi::refresh_view`].
    filter: ArchiveFilter,
    selected: HashSet<i64>,
    visible: Vec<usize>,
    view_key: Option<ViewKey>,
    replays: HashMap<i64, Option<Replay>>,
    replay_jobs: Vec<ReplayBatch>,
    replay_pending: HashSet<i64>,
    replay_requests: Vec<i64>,
    pieces: crate::assets::pieces::PieceArt,
    pieces_rev: Option<u64>,
    /// A PGN file import running on a worker, with the file name for the
    /// progress line.
    pgn_job: Option<Job<Result<PgnImportReport, String>>>,
    pgn_name: Option<String>,
    last_profile: i64,
}

impl Default for AccountsUi {
    fn default() -> Self {
        Self {
            username: String::new(),
            lichess_username: String::new(),
            error: None,
            token: String::new(),
            token_seeded: false,
            filters: ImportFilters::default(),
            format: StreamFormat::NdJson,
            seeded: false,
            since_text: String::new(),
            until_text: String::new(),
            min_elo_text: String::new(),
            max_elo_text: String::new(),
            max_games_text: String::new(),
            opening_text: String::new(),
            notice: None,
            rows: Vec::new(),
            rows_loaded: false,
            rows_profile: 0,
            rows_dirty: false,
            rows_job: None,
            rows_rev: 0,
            was_syncing: false,
            seed_job: None,
            action_job: None,
            action_kind: None,
            filter: ArchiveFilter::default(),
            selected: HashSet::new(),
            visible: Vec::new(),
            view_key: None,
            replays: HashMap::new(),
            replay_jobs: Vec::new(),
            replay_pending: HashSet::new(),
            replay_requests: Vec::new(),
            pieces: crate::assets::pieces::PieceArt::new(),
            pieces_rev: None,
            pgn_job: None,
            pgn_name: None,
            last_profile: 0,
        }
    }
}

/// Which results the archive shows, from the active profile's point of view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArchiveResult {
    #[default]
    All,
    Wins,
    Losses,
    Draws,
}

impl ArchiveResult {
    pub const ALL: [ArchiveResult; 4] = [
        ArchiveResult::All,
        ArchiveResult::Wins,
        ArchiveResult::Losses,
        ArchiveResult::Draws,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ArchiveResult::All => "All results",
            ArchiveResult::Wins => "Wins",
            ArchiveResult::Losses => "Losses",
            ArchiveResult::Draws => "Draws",
        }
    }

    fn matches(self, result: PlayerResult) -> bool {
        match self {
            ArchiveResult::All => true,
            ArchiveResult::Wins => result == PlayerResult::Win,
            ArchiveResult::Losses => result == PlayerResult::Loss,
            ArchiveResult::Draws => result == PlayerResult::Draw,
        }
    }
}

/// Where an archived game came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArchiveSource {
    #[default]
    All,
    ChessCom,
    Lichess,
    Pgn,
}

impl ArchiveSource {
    pub const ALL: [ArchiveSource; 4] = [
        ArchiveSource::All,
        ArchiveSource::ChessCom,
        ArchiveSource::Lichess,
        ArchiveSource::Pgn,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ArchiveSource::All => "All sources",
            ArchiveSource::ChessCom => "Chess.com",
            ArchiveSource::Lichess => "Lichess",
            ArchiveSource::Pgn => "PGN",
        }
    }

    fn matches(self, row: &CatalogRow) -> bool {
        match self {
            ArchiveSource::All => true,
            ArchiveSource::ChessCom => row_source(row) == ArchiveSource::ChessCom,
            ArchiveSource::Lichess => row_source(row) == ArchiveSource::Lichess,
            ArchiveSource::Pgn => row_source(row) == ArchiveSource::Pgn,
        }
    }
}

/// Date order for the archive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArchiveSort {
    #[default]
    Newest,
    Oldest,
}

impl ArchiveSort {
    pub const ALL: [ArchiveSort; 2] = [ArchiveSort::Newest, ArchiveSort::Oldest];

    pub fn label(self) -> &'static str {
        match self {
            ArchiveSort::Newest => "Newest first",
            ArchiveSort::Oldest => "Oldest first",
        }
    }
}

/// The archive's filter row as one comparable value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArchiveFilter {
    pub result: ArchiveResult,
    pub source: ArchiveSource,
    pub time_class: Option<TimeClass>,
    pub reviewed_only: bool,
    pub sort: ArchiveSort,
    pub search: String,
}

impl ArchiveFilter {
    fn matches(&self, row: &CatalogRow, accounts: &[LinkedAccount]) -> bool {
        if !self.result.matches(row_result(row, accounts)) {
            return false;
        }
        if !self.source.matches(row) {
            return false;
        }
        if let Some(class) = self.time_class
            && row.time_class != Some(class)
        {
            return false;
        }
        if self.reviewed_only && !row_is_reviewed(row) {
            return false;
        }
        let query = self.search.trim().to_lowercase();
        if !query.is_empty() {
            let haystack = [
                row.white.to_lowercase(),
                row.black.to_lowercase(),
                row.opening.to_lowercase(),
            ];
            if !haystack.iter().any(|field| field.contains(&query)) {
                return false;
            }
        }
        true
    }
}

#[derive(Clone, PartialEq, Eq)]
struct ViewKey {
    filter: ArchiveFilter,
    rows_rev: u64,
}

#[derive(Clone, Copy)]
enum ActionKind {
    Link,
    Queue,
}

struct SeedData {
    filters: ImportFilters,
    format: StreamFormat,
    token: String,
}

enum AccountsDone {
    Linked {
        name: String,
        platform: Platform,
        account_id: i64,
        /// A re-link of an account that already synced resumes from here; a
        /// fresh link has no cursor and reads the whole archive.
        since: Option<i64>,
    },
    Queued(usize),
}

/// What the archive rows asked for this frame. Applied after drawing so the
/// rows and replay cache can be borrowed together.
#[derive(Default)]
struct RowActions {
    review: Option<i64>,
    toggle_select: Option<i64>,
}

impl AccountsUi {
    /// Capture-only readiness probe: the saved state, the games table read and
    /// any PGN import have both landed.
    #[cfg(feature = "capture-tool")]
    pub(crate) fn capture_loaded(&self) -> bool {
        self.seeded
            && self.seed_job.is_none()
            && self.token_seeded
            && self.rows_loaded
            && self.rows_job.is_none()
            && self.action_job.is_none()
            && self.pgn_job.is_none()
    }

    /// Read the stored filters and token once, off the interface thread: the
    /// JSON parse is blocking work.
    fn seed(&mut self, app: &mut App) {
        if self.seeded {
            return;
        }
        self.seeded = true;
        let profile = app.active_profile;
        self.seed_job = Some(app.db_job(move |db| {
            let filters = db
                .get_setting(profile, FILTERS_KEY)
                .ok()
                .flatten()
                .map(|text| ImportFilters::from_json(&text))
                .unwrap_or_default();
            let format = match db.get_setting(profile, FORMAT_KEY).ok().flatten() {
                Some(text) if text == StreamFormat::Pgn.accept() => StreamFormat::Pgn,
                _ => StreamFormat::NdJson,
            };
            let token = db
                .get_setting(profile, TOKEN_KEY)
                .ok()
                .flatten()
                .unwrap_or_default();
            Ok(SeedData {
                filters,
                format,
                token,
            })
        }));
    }

    /// Start reading the imported games table when it is missing or stale.
    fn refresh_rows(&mut self, app: &mut App) {
        let profile = app.active_profile;
        if self.last_profile != profile {
            // A different profile sees a different archive: drop selection,
            // cached positions and any row-specific work from the old one.
            self.last_profile = profile;
            self.selected.clear();
            self.replays.clear();
            self.replay_pending.clear();
            self.replay_requests.clear();
            self.replay_jobs.clear();
            self.rows_dirty = true;
            self.rows_loaded = false;
            self.view_key = None;
        }
        if self.rows_job.is_some() {
            return;
        }
        if self.rows_loaded && !self.rows_dirty && self.rows_profile == profile {
            return;
        }
        self.rows_profile = profile;
        self.rows_dirty = false;
        self.rows_job = Some(app.db_job(move |db| {
            db.catalog_rows(profile)
                .map_err(|e| format!("Could not read the imported games: {e}"))
        }));
    }

    /// Rebuild the filtered, sorted row index when the filter or rows change.
    fn refresh_view(&mut self, accounts: &[LinkedAccount]) {
        let key = ViewKey {
            filter: self.filter.clone(),
            rows_rev: self.rows_rev,
        };
        if self.view_key.as_ref() == Some(&key) {
            return;
        }
        let mut visible: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| self.filter.matches(row, accounts))
            .map(|(idx, _)| idx)
            .collect();
        let newest = self.filter.sort == ArchiveSort::Newest;
        visible.sort_by(|&a, &b| {
            let ra = &self.rows[a];
            let rb = &self.rows[b];
            let ta = ra.played_at.unwrap_or(ra.imported_at);
            let tb = rb.played_at.unwrap_or(rb.imported_at);
            let ord = ta.cmp(&tb).then_with(|| ra.id.cmp(&rb.id));
            if newest { ord.reverse() } else { ord }
        });
        self.visible = visible;
        self.view_key = Some(key);
    }

    /// Apply finished worker results once per frame.
    fn pump(&mut self, app: &mut App) {
        if let Some(job) = self.rows_job.as_mut()
            && let Some(result) = job.poll()
        {
            self.rows_job = None;
            self.rows_loaded = true;
            match result {
                Ok(rows) => {
                    self.rows = rows;
                    self.rows_rev = self.rows_rev.wrapping_add(1);
                    self.view_key = None;
                    let ids: HashSet<i64> = self.rows.iter().map(|r| r.id).collect();
                    self.selected.retain(|id| ids.contains(id));
                    self.replays.retain(|id, _| ids.contains(id));
                    self.rows_dirty = false;
                }
                Err(message) => self.error = Some(message),
            }
        }
        if let Some(job) = self.seed_job.as_mut()
            && let Some(result) = job.poll()
        {
            self.seed_job = None;
            if let Ok(seed) = result {
                self.filters = seed.filters;
                self.format = seed.format;
                if !self.token_seeded || self.token.is_empty() {
                    self.token = seed.token;
                }
                self.token_seeded = true;
                self.sync_text_from_filters();
            }
        }
        if let Some(job) = self.pgn_job.as_mut()
            && let Some(result) = job.poll()
        {
            self.pgn_job = None;
            self.pgn_name = None;
            match result {
                Ok(report) => {
                    let msg = format!("PGN import finished: {}.", report.summary());
                    app.toast(msg.clone(), false);
                    self.notice = Some(msg);
                    self.error = None;
                    self.rows_dirty = true;
                }
                Err(message) => {
                    self.notice = None;
                    self.error = Some(message.clone());
                    app.toast(message, true);
                }
            }
        }
        if let Some(job) = self.action_job.as_mut()
            && let Some(result) = job.poll()
        {
            self.action_job = None;
            let kind = self.action_kind.take();
            match result {
                Ok(AccountsDone::Linked {
                    name,
                    platform,
                    account_id,
                    since,
                }) => {
                    if self.username.trim() == name {
                        self.username.clear();
                    }
                    if self.lichess_username.trim() == name {
                        self.lichess_username.clear();
                    }
                    self.error = None;
                    // Linking is asking to import: do not leave the player
                    // looking at "never synced" and waiting for a second,
                    // easy-to-miss click on the row's Sync button.
                    let already_running = app.sync_job.is_some();
                    let target = AccountTarget {
                        account_id,
                        platform,
                        username: name.clone(),
                        since,
                    };
                    start_sync(app, self, target);
                    self.notice = Some(if already_running {
                        format!(
                            "{name} linked, but another import is already running. Select Sync games on the row once it finishes."
                        )
                    } else {
                        format!("{name} linked. Importing its games now.")
                    });
                }
                Ok(AccountsDone::Queued(0)) => {
                    let msg = "Those games are already in the review queue.".to_string();
                    app.toast(msg.clone(), false);
                    self.notice = Some(msg);
                }
                Ok(AccountsDone::Queued(n)) => {
                    self.rows_dirty = true;
                    self.selected.clear();
                    app.toast(format!("{n} games queued for review."), false);
                }
                Err(message) => match kind {
                    Some(ActionKind::Link) => self.error = Some(message),
                    _ => app.toast(message, true),
                },
            }
        }
        let mut i = 0;
        while i < self.replay_jobs.len() {
            if let Some(result) = self.replay_jobs[i].1.poll() {
                let (ids, _) = self.replay_jobs.remove(i);
                for id in &ids {
                    self.replay_pending.remove(id);
                }
                match result {
                    Ok(done) => {
                        for (id, replay) in done {
                            self.replays.insert(id, replay);
                        }
                    }
                    Err(_) => {
                        for id in ids {
                            self.replays.insert(id, None);
                        }
                    }
                }
            } else {
                i += 1;
            }
        }
    }

    fn start_action<F>(&mut self, app: &mut App, kind: ActionKind, work: F)
    where
        F: FnOnce(&mut crate::data::Db) -> Result<AccountsDone, String> + Send + 'static,
    {
        if self.action_job.is_some() {
            return;
        }
        self.action_kind = Some(kind);
        self.action_job = Some(app.db_job(work));
    }

    fn sync_text_from_filters(&mut self) {
        self.since_text = self.filters.since.map(format_date).unwrap_or_default();
        self.until_text = self.filters.until.map(format_date).unwrap_or_default();
        self.min_elo_text = self
            .filters
            .min_opponent_elo
            .map(|v| v.to_string())
            .unwrap_or_default();
        self.max_elo_text = self
            .filters
            .max_opponent_elo
            .map(|v| v.to_string())
            .unwrap_or_default();
        self.max_games_text = self
            .filters
            .max_games
            .map(|v| v.to_string())
            .unwrap_or_default();
        self.opening_text = self.filters.opening.clone().unwrap_or_default();
    }

    /// Read the text fields back into the structured filters.
    ///
    /// A date that cannot be parsed is not silently dropped: the field is
    /// marked and the previous value stays, so a typo cannot quietly widen an
    /// import to every game.
    #[cfg_attr(not(test), allow(dead_code))]
    fn commit_text(&mut self) -> Result<(), String> {
        let mut next = self.filters.clone();
        next.since = self.optional_date(&self.since_text, "Since")?;
        next.until = self.optional_date(&self.until_text, "Until")?;
        next.min_opponent_elo = self.optional_number(&self.min_elo_text, "Minimum Elo")?;
        next.max_opponent_elo = self.optional_number(&self.max_elo_text, "Maximum Elo")?;
        next.max_games = self
            .optional_number::<u32>(&self.max_games_text, "Maximum games")?
            .filter(|v| *v > 0);
        let opening = self.opening_text.trim();
        next.opening = (!opening.is_empty()).then(|| opening.to_string());
        if let (Some(a), Some(b)) = (next.min_opponent_elo, next.max_opponent_elo)
            && a > b
        {
            return Err("The Elo range is inverted.".into());
        }
        if let (Some(a), Some(b)) = (next.since, next.until)
            && a > b
        {
            return Err("The date range is inverted.".into());
        }
        self.filters = next;
        Ok(())
    }

    #[cfg_attr(not(test), allow(dead_code))]
    fn optional_date(&self, text: &str, name: &str) -> Result<Option<i64>, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        parse_date(text)
            .map(Some)
            .ok_or_else(|| format!("{name} must be a date like 2024-03-02."))
    }

    #[cfg_attr(not(test), allow(dead_code))]
    fn optional_number<T: std::str::FromStr>(
        &self,
        text: &str,
        name: &str,
    ) -> Result<Option<T>, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        text.parse::<T>()
            .map(Some)
            .map_err(|_| format!("{name} must be a whole number."))
    }
}

/// Keyboard actions for Accounts & Import.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountsKey {
    SyncFirst,
}

pub fn handle_shortcut(app: &mut App, key: AccountsKey) {
    match key {
        AccountsKey::SyncFirst => {
            let mut state = std::mem::take(&mut app.accounts_ui);
            state.seed(app);
            state.pump(app);
            let accounts = app
                .db
                .linked_accounts(app.active_profile)
                .unwrap_or_default();
            if let Some(account) = accounts.first() {
                let target = AccountTarget {
                    account_id: account.id,
                    platform: account.platform,
                    username: account.username.clone(),
                    since: account.last_sync_at,
                };
                start_sync(app, &mut state, target);
            } else {
                state.error = Some("Link a Chess.com or Lichess username first.".into());
            }
            app.accounts_ui = state;
        }
    }
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let board_theme = app.board_theme();
    let mut state = std::mem::take(&mut app.accounts_ui);
    state.seed(app);
    state.pump(app);

    let syncing = app.sync_job.is_some();
    if state.was_syncing && !syncing {
        state.rows_dirty = true;
    }
    state.was_syncing = syncing;
    state.refresh_rows(app);
    board::sync_pieces(&mut state.pieces, &mut state.pieces_rev, app);

    let accounts = app
        .db
        .linked_accounts(app.active_profile)
        .unwrap_or_default();
    state.refresh_view(&accounts);

    page_header(
        ui,
        &theme,
        "Accounts & Import",
        "Link Chess.com and Lichess usernames, import PGN files and keep your games in sync.",
        |_ui| {},
    );

    let mut link: Option<(Platform, String)> = None;
    let mut sync: Option<AccountTarget> = None;
    let mut import_pgn = false;
    let mut cancel_sync = false;

    accounts_card(
        app,
        ui,
        &theme,
        &mut state,
        &accounts,
        &mut link,
        &mut sync,
        &mut import_pgn,
        &mut cancel_sync,
    );

    if let Some(error) = state.error.clone() {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(2.0);
            trunc_label(ui, &error, fonts::prose(12.0), theme.bad.c());
        });
    }
    if let Some(notice) = state.notice.clone() {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(2.0);
            trunc_label(ui, &notice, fonts::prose(12.0), theme.text_dim.c());
        });
    }

    ui.add_space(ARCHIVE_CARD_GAP);

    let mut clear_selection = false;
    let mut queue_selected = false;
    filter_row(
        ui,
        &theme,
        &mut state.filter,
        &mut clear_selection,
        &mut queue_selected,
        state.selected.len(),
    );
    state.view_key = None;
    state.refresh_view(&accounts);
    ui.add_space(ARCHIVE_CARD_GAP);

    let actions = archive_list(ui, &theme, &board_theme, &mut state, &accounts);

    // Parse final positions for newly visible rows in one worker job per batch.
    let profile = app.active_profile;
    let requests = std::mem::take(&mut state.replay_requests);
    if !requests.is_empty() {
        let mut batch = Vec::new();
        for id in requests {
            if state.replay_pending.contains(&id) || state.replays.contains_key(&id) {
                continue;
            }
            if !state.rows.iter().any(|r| r.id == id) {
                continue;
            }
            if !batch.contains(&id) && batch.len() < ARCHIVE_REPLAY_BATCH {
                batch.push(id);
            }
        }
        if !batch.is_empty() {
            for id in &batch {
                state.replay_pending.insert(*id);
            }
            let work_ids = batch.clone();
            let job = app.db_job(move |db| {
                Ok(work_ids
                    .into_iter()
                    .map(|id| {
                        let replay = db
                            .game_pgn(profile, id)
                            .ok()
                            .flatten()
                            .and_then(|pgn| replay_final(&pgn));
                        (id, replay)
                    })
                    .collect())
            });
            state.replay_jobs.push((batch, job));
        }
    }

    if let Some(id) = actions.toggle_select {
        if !state.selected.remove(&id) {
            state.selected.insert(id);
        }
    }
    if let Some(id) = actions.review {
        open_review(app, id);
        app.navigate(Route::GameReview, ui.ctx());
    }
    if clear_selection {
        state.selected.clear();
    }
    if queue_selected && !state.selected.is_empty() && state.action_job.is_none() {
        let profile = app.active_profile;
        let mut ids: Vec<i64> = state.selected.iter().copied().collect();
        ids.sort_unstable();
        state.start_action(app, ActionKind::Queue, move |db| {
            let n = db
                .enqueue_games(profile, &ids)
                .map_err(|e| format!("Could not add games to the queue: {e}"))?;
            Ok(AccountsDone::Queued(n))
        });
    }
    if let Some((platform, name)) = link {
        match validate_username(platform, &name) {
            Ok(clean) => {
                let profile = app.active_profile;
                let to_store = clean.clone();
                state.start_action(app, ActionKind::Link, move |db| {
                    let account_id = db
                        .link_account(profile, platform, &to_store)
                        .map_err(|e| e.to_string())?;
                    let accounts = db.linked_accounts(profile).map_err(|e| e.to_string())?;
                    let since = resume_since(&accounts, account_id);
                    Ok(AccountsDone::Linked {
                        name: clean,
                        platform,
                        account_id,
                        since,
                    })
                });
                if platform == Platform::ChessCom {
                    state.username.clear();
                } else {
                    state.lichess_username.clear();
                }
                state.error = None;
            }
            Err(message) => state.error = Some(message),
        }
    }
    if let Some(target) = sync {
        start_sync(app, &mut state, target);
    }
    if import_pgn {
        if state.pgn_job.is_none()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("PGN", &["pgn"])
                .pick_file()
        {
            let profile = app.active_profile;
            state.pgn_name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned());
            state.error = None;
            state.pgn_job = Some(app.db_job(move |db| import_pgn_file(db, profile, &path)));
        }
    }
    if cancel_sync && let Some(job) = app.sync_job.as_mut() {
        job.cancel();
    }

    app.accounts_ui = state;
}

fn open_review(app: &mut App, id: i64) {
    if app.review.is_none() {
        app.review = Some(ReviewScreen::default());
    }
    if let Some(mut screen) = app.review.take() {
        screen.auto_selected = true;
        screen.open_game(app, id);
        app.review = Some(screen);
    }
}

/// The two linked-account rows, Import PGN and the slim sync progress strip.
#[allow(clippy::too_many_arguments)]
fn accounts_card(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    state: &mut AccountsUi,
    accounts: &[LinkedAccount],
    link: &mut Option<(Platform, String)>,
    sync: &mut Option<AccountTarget>,
    import_pgn: &mut bool,
    cancel_sync: &mut bool,
) {
    let syncing_any = app.sync_job.is_some();
    let pgn_running = state.pgn_job.is_some();

    widgets::card_sized(ui, theme, crate::theme::CARD_PAD, None, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "LINKED ACCOUNTS");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let resp = if pgn_running {
                    widgets::disabled_button(ui, theme, "Importing PGN…")
                } else {
                    widgets::button_with_icon(
                        ui,
                        theme,
                        "download",
                        "Import PGN",
                        ButtonKind::Secondary,
                    )
                };
                if resp.clicked() {
                    *import_pgn = true;
                }
            });
        });
        ui.add_space(4.0);

        for platform in [Platform::ChessCom, Platform::Lichess] {
            let account = accounts.iter().find(|a| a.platform == platform);
            ui.push_id(("account-row", platform.label()), |ui| {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), ARCHIVE_TOP_ROW_H),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_width(ui.available_width());
                        match account {
                            Some(account) => {
                                let avail = ui.available_width();
                                let sync_w = SYNC_BUTTON_W;
                                let left_w = (avail - sync_w - 8.0).max(220.0);
                                ui.allocate_ui_with_layout(
                                    vec2(left_w, ARCHIVE_TOP_ROW_H),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.set_width(left_w);
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        ui.allocate_ui_with_layout(
                                            vec2(PLATFORM_LABEL_W, ARCHIVE_TOP_ROW_H),
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.set_width(PLATFORM_LABEL_W);
                                                trunc_label(
                                                    ui,
                                                    platform.label(),
                                                    fonts::heading(ARCHIVE_PLAYER_SIZE),
                                                    theme.text_dim.c(),
                                                );
                                            },
                                        );
                                        let name_w = 180.0;
                                        ui.allocate_ui_with_layout(
                                            vec2(name_w, ARCHIVE_TOP_ROW_H),
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.set_width(name_w);
                                                trunc_label(
                                                    ui,
                                                    &account.username,
                                                    fonts::heading(ARCHIVE_PLAYER_SIZE),
                                                    theme.text.c(),
                                                );
                                            },
                                        );
                                        let (status, colour) = account_status(account, theme);
                                        widgets::chip(ui, theme, &status, colour);
                                        let last_sync = match account.last_sync_at {
                                            Some(at) => format!("Last sync {}", relative(at)),
                                            None => "Never synced".to_string(),
                                        };
                                        ui.label(
                                            RichText::new(last_sync)
                                                .font(fonts::prose(ARCHIVE_SMALL_SIZE))
                                                .color(theme.text_dim.c()),
                                        );
                                    },
                                );
                                ui.allocate_ui_with_layout(
                                    vec2(sync_w, ARCHIVE_TOP_ROW_H),
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.set_width(sync_w);
                                        if syncing_any {
                                            widgets::disabled_button(ui, theme, "Sync games");
                                        } else if widgets::button(
                                            ui,
                                            theme,
                                            "Sync games",
                                            ButtonKind::Secondary,
                                        )
                                        .clicked()
                                        {
                                            *sync = Some(AccountTarget {
                                                account_id: account.id,
                                                platform: account.platform,
                                                username: account.username.clone(),
                                                since: account.last_sync_at,
                                            });
                                        }
                                    },
                                );
                            }
                            None => {
                                ui.allocate_ui_with_layout(
                                    vec2(PLATFORM_LABEL_W, ARCHIVE_TOP_ROW_H),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.set_width(PLATFORM_LABEL_W);
                                        trunc_label(
                                            ui,
                                            platform.label(),
                                            fonts::heading(ARCHIVE_PLAYER_SIZE),
                                            theme.text_dim.c(),
                                        );
                                    },
                                );
                                ui.add_space(2.0);
                                let (field, hint) = match platform {
                                    Platform::ChessCom => {
                                        (&mut state.username, "Chess.com username")
                                    }
                                    Platform::Lichess => {
                                        (&mut state.lichess_username, "Lichess username")
                                    }
                                };
                                let entry = widgets::text_field_sized(
                                    ui,
                                    theme,
                                    field,
                                    hint,
                                    false,
                                    220.0,
                                );
                                let submitted = entry.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                ui.add_space(6.0);
                                if widgets::button(
                                    ui,
                                    theme,
                                    "Connect",
                                    ButtonKind::Secondary,
                                )
                                .clicked()
                                    || submitted
                                {
                                    *link = Some((platform, field.trim().to_string()));
                                }
                            }
                        }
                    },
                );
            });
            if platform == Platform::ChessCom {
                ui.add_space(2.0);
            }
        }

        let job_line = app.sync_job.as_ref().map(|job| {
            (
                job.username.clone(),
                job.progress.stage.clone(),
                job.progress.seen,
                job.progress.added,
                job.progress.skipped,
                job.elapsed().as_secs(),
                job.is_cancelled(),
            )
        });
        if let Some((username, stage, seen, added, skipped, elapsed, cancelled)) = job_line {
            ui.add_space(6.0);
            indeterminate_progress(ui, theme, ui.available_width(), ARCHIVE_PROGRESS_H);
            ui.add_space(4.0);
            let stage = if stage.is_empty() {
                "starting".to_string()
            } else {
                stage
            };
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if cancelled { "Stopping…" } else { "Cancel" };
                    if widgets::button(ui, theme, label, ButtonKind::Ghost).clicked() && !cancelled
                    {
                        *cancel_sync = true;
                    }
                    ui.add_space(4.0);
                    trunc_label(
                        ui,
                        &format!(
                            "Importing {username} · {stage} · {seen} read · {added} stored · {skipped} skipped · {elapsed}s"
                        ),
                        fonts::prose(ARCHIVE_SMALL_SIZE),
                        theme.text_dim.c(),
                    );
                });
            });
        }
        if let Some(name) = state.pgn_name.clone() {
            ui.add_space(6.0);
            indeterminate_progress(ui, theme, ui.available_width(), ARCHIVE_PROGRESS_H);
            ui.add_space(4.0);
            trunc_label(
                ui,
                &format!("Importing PGN file {name}…"),
                fonts::prose(ARCHIVE_SMALL_SIZE),
                theme.text_dim.c(),
            );
        }
    });
}

fn account_status(account: &LinkedAccount, theme: &Theme) -> (String, Color32) {
    match account.last_status.as_deref() {
        Some("failed") => ("Failed".into(), theme.bad.c()),
        Some("running") | Some("started") => ("Syncing".into(), theme.accent.c()),
        _ if account.has_synced() => ("Synced".into(), theme.good.c()),
        _ => ("Not synced".into(), theme.text_dim.c()),
    }
}

/// Slim non-blocking progress bar: one accent segment sliding across the rail.
fn indeterminate_progress(ui: &mut Ui, theme: &Theme, width: f32, height: f32) {
    ui.ctx().request_repaint();
    let (rect, _) = ui.allocate_exact_size(vec2(width.max(1.0), height), Sense::hover());
    let cr = CornerRadius::same(PROGRESS_RADIUS);
    ui.painter()
        .rect_filled(rect, cr, theme.text.with_alpha(18));
    let seg_w = (rect.width() * PROGRESS_SEGMENT).min(rect.width());
    let t = (ui.input(|i| i.time) * PROGRESS_SPEED as f64).fract() as f32;
    let x = rect.left() + (rect.width() - seg_w) * t;
    let seg = Rect::from_min_size(pos2(x, rect.top()), vec2(seg_w, rect.height()));
    ui.painter().rect_filled(seg, cr, theme.accent.c());
}

/// The single filter row: search, result, source, time class, Reviewed only,
/// sort. When rows are selected a compact action bar sits right below it.
fn filter_row(
    ui: &mut Ui,
    theme: &Theme,
    filter: &mut ArchiveFilter,
    clear_selection: &mut bool,
    queue_selected: &mut bool,
    selected_count: usize,
) {
    let fixed = RESULT_FILTER_W
        + ARCHIVE_SOURCE_W
        + ARCHIVE_TIME_W
        + TOGGLE_TRACK_W
        + TOGGLE_GAP
        + TOGGLE_LABEL_W
        + ARCHIVE_SORT_W
        + ARCHIVE_FILTER_GAP * 5.0;
    let search_w = ARCHIVE_SEARCH_W
        .min((ui.available_width() - fixed).max(SEARCH_MIN_W));

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = ARCHIVE_FILTER_GAP;
        widgets::text_field_sized(
            ui,
            theme,
            &mut filter.search,
            "Search player or opening",
            false,
            search_w,
        );

        let mut result = filter.result;
        egui::ComboBox::from_id_salt("archive-result")
            .width(RESULT_FILTER_W)
            .selected_text(result.label())
            .show_ui(ui, |ui| {
                for option in ArchiveResult::ALL {
                    if widgets::selectable_row(ui, theme, option == result, option.label())
                        .clicked()
                    {
                        result = option;
                    }
                }
            });
        filter.result = result;

        let mut source = filter.source;
        egui::ComboBox::from_id_salt("archive-source")
            .width(ARCHIVE_SOURCE_W)
            .selected_text(source.label())
            .show_ui(ui, |ui| {
                for option in ArchiveSource::ALL {
                    if widgets::selectable_row(ui, theme, option == source, option.label())
                        .clicked()
                    {
                        source = option;
                    }
                }
            });
        filter.source = source;

        let time_label = filter.time_class.map(TimeClass::label).unwrap_or("All time");
        egui::ComboBox::from_id_salt("archive-time")
            .width(ARCHIVE_TIME_W)
            .selected_text(time_label)
            .show_ui(ui, |ui| {
                if widgets::selectable_row(ui, theme, filter.time_class.is_none(), "All time")
                    .clicked()
                {
                    filter.time_class = None;
                }
                for class in TimeClass::ALL {
                    if widgets::selectable_row(
                        ui,
                        theme,
                        filter.time_class == Some(class),
                        class.label(),
                    )
                    .clicked()
                    {
                        filter.time_class = Some(class);
                    }
                }
            });

        archive_toggle(ui, theme, &mut filter.reviewed_only, "Reviewed only");

        let mut sort = filter.sort;
        egui::ComboBox::from_id_salt("archive-sort")
            .width(ARCHIVE_SORT_W)
            .selected_text(sort.label())
            .show_ui(ui, |ui| {
                for option in ArchiveSort::ALL {
                    if widgets::selectable_row(ui, theme, option == sort, option.label())
                        .clicked()
                    {
                        sort = option;
                    }
                }
            });
        filter.sort = sort;
    });

    if selected_count > 0 {
        ui.add_space(ARCHIVE_FILTER_GAP);
        widgets::card_sized(
            ui,
            theme,
            8.0,
            Some(ARCHIVE_ACTION_BAR_H),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{selected_count} selected"))
                            .font(fonts::heading(ARCHIVE_PLAYER_SIZE))
                            .color(theme.text.c()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::button(
                            ui,
                            theme,
                            "Review selected",
                            ButtonKind::Primary,
                        )
                        .clicked()
                        {
                            *queue_selected = true;
                        }
                        ui.add_space(6.0);
                        if widgets::button(ui, theme, "Clear", ButtonKind::Ghost).clicked() {
                            *clear_selection = true;
                        }
                    });
                });
            },
        );
    }
}

/// Compact labeled switch sized for the filter row (the shared toggle is
/// full-width and would break the single line).
fn archive_toggle(ui: &mut Ui, theme: &Theme, on: &mut bool, label: &str) -> bool {
    let font = fonts::heading(11.5);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), theme.text_dim.c())
        .size()
        .x;
    let w = TOGGLE_TRACK_W + TOGGLE_GAP + text_w;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ARCHIVE_FILTER_H), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let track = Rect::from_center_size(
        pos2(rect.left() + TOGGLE_TRACK_W / 2.0, rect.center().y),
        vec2(TOGGLE_TRACK_W, TOGGLE_TRACK_H),
    );
    let cr = CornerRadius::same((TOGGLE_TRACK_H / 2.0) as u8);
    if *on {
        ui.painter().rect_filled(track, cr, theme.accent.c());
    } else {
        ui.painter().rect_filled(track, cr, theme.surface_3.c());
        ui.painter().rect_stroke(
            track,
            cr,
            Stroke::new(1.0, theme.border.c()),
            egui::StrokeKind::Inside,
        );
    }
    let knob_x = if *on {
        track.right() - TOGGLE_KNOB / 2.0 - 2.0
    } else {
        track.left() + TOGGLE_KNOB / 2.0 + 2.0
    };
    let knob_colour = if *on {
        theme.on_accent()
    } else {
        theme.text_dim.c()
    };
    ui.painter()
        .circle_filled(pos2(knob_x, track.center().y), TOGGLE_KNOB / 2.0, knob_colour);
    ui.painter().text(
        pos2(track.right() + TOGGLE_GAP, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        theme.text_dim.c(),
    );
    if resp.has_focus() {
        ui.painter().rect_stroke(
            track.expand(2.0),
            cr,
            Stroke::new(1.5, theme.accent_highlight.c()),
            egui::StrokeKind::Outside,
        );
    }
    if resp.clicked() {
        *on = !*on;
        true
    } else {
        false
    }
}

/// The virtualized archive list. Only rows intersecting the viewport plus a
/// small buffer are painted; the block itself reserves the full height so the
/// shell's scroll bar is accurate.
fn archive_list(
    ui: &mut Ui,
    theme: &Theme,
    board_theme: &Theme,
    state: &mut AccountsUi,
    accounts: &[LinkedAccount],
) -> RowActions {
    let mut actions = RowActions::default();
    let width = ui.available_width();
    let pitch = ARCHIVE_ROW_H + ARCHIVE_ROW_GAP;
    let count = state.visible.len();

    if count == 0 {
        let (rect, _) = ui.allocate_exact_size(vec2(width, EMPTY_ROW_H), Sense::hover());
        ui.painter().text(
            pos2(rect.left() + 4.0, rect.center().y),
            Align2::LEFT_CENTER,
            "No games match these filters.",
            fonts::prose(ARCHIVE_META_SIZE),
            theme.text_dim.c(),
        );
        return actions;
    }

    let total_h = count as f32 * pitch;
    let (_, block) = ui.allocate_space(vec2(width, total_h));
    let raw = visible_row_range(ui.clip_rect(), block.top(), pitch, count);
    let range = buffered_range(raw, count, ARCHIVE_BUFFER_ROWS);

    for pos in range {
        let Some(&idx) = state.visible.get(pos) else {
            continue;
        };
        let Some(row) = state.rows.get(idx) else {
            continue;
        };
        let rect = Rect::from_min_size(
            pos2(block.left(), block.top() + pos as f32 * pitch),
            vec2(width, ARCHIVE_ROW_H),
        );
        draw_archive_row(
            ui,
            theme,
            board_theme,
            rect,
            row,
            accounts,
            state.selected.contains(&row.id),
            &state.replays,
            &mut state.replay_pending,
            &mut state.replay_requests,
            &mut state.pieces,
            &mut actions,
        );
    }
    actions
}

/// Expand a visible row range by `buffer` rows on each side.
fn buffered_range(visible: Range<usize>, count: usize, buffer: usize) -> Range<usize> {
    if visible.is_empty() || count == 0 {
        return 0..0;
    }
    let start = visible.start.saturating_sub(buffer);
    let end = (visible.end + buffer).min(count);
    start..end
}

/// Row indices whose fixed-pitch rects intersect `clip`, given the block's
/// top edge. Used to skip off-screen rows without laying out or painting them.
fn visible_row_range(clip: Rect, top: f32, pitch: f32, count: usize) -> Range<usize> {
    if count == 0 || pitch <= 0.0 {
        return 0..0;
    }
    let first = ((clip.top() - top) / pitch).floor().max(0.0) as usize;
    if first >= count {
        return 0..0;
    }
    let last = (((clip.bottom() - top) / pitch).ceil().max(0.0) as usize).min(count);
    if last <= first { 0..0 } else { first..last }
}

#[allow(clippy::too_many_arguments)]
fn draw_archive_row(
    ui: &mut Ui,
    theme: &Theme,
    board_theme: &Theme,
    rect: Rect,
    row: &CatalogRow,
    accounts: &[LinkedAccount],
    is_selected: bool,
    replays: &HashMap<i64, Option<Replay>>,
    replay_pending: &mut HashSet<i64>,
    replay_requests: &mut Vec<i64>,
    pieces: &mut crate::assets::pieces::PieceArt,
    actions: &mut RowActions,
) {
    let hover_resp = ui.interact(
        rect,
        ui.scope_id().with(("archive-row-bg", row.id)),
        Sense::hover(),
    );
    paint_row_card(ui.painter(), theme, rect, hover_resp.hovered(), is_selected);

    let inner = rect.shrink2(vec2(ARCHIVE_ROW_PAD_X, ROW_INNER_PAD_Y));
    let inner_w = inner.width();
    let inner_h = inner.height();
    let player_colour = resolved_colour(row, accounts);
    let flip = player_colour == Some(PieceColour::Black);

    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("archive-row", row.id))
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Min)),
    );
    child.spacing_mut().item_spacing.x = ARCHIVE_THUMB_GAP;

    // Left: final-position thumbnail, then a small clock line underneath.
    let mut thumb_clicked = false;
    let mut meta = (None, false, false);
    child.allocate_ui_with_layout(
        vec2(ARCHIVE_THUMB, inner_h),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(ARCHIVE_THUMB);
            ui.spacing_mut().item_spacing.y = ARCHIVE_LINE_GAP;
            let (thumb_rect, thumb_resp) =
                ui.allocate_exact_size(vec2(ARCHIVE_THUMB, ARCHIVE_THUMB), Sense::click());
            let (plies, checkmate, stalemate) = {
                if !replays.contains_key(&row.id) {
                    if !replay_pending.contains(&row.id) {
                        replay_requests.push(row.id);
                    }
                    let start = shakmaty::Board::new();
                    board::thumbnail(
                        ui.painter(),
                        board_theme,
                        pieces,
                        ui.ctx(),
                        &start,
                        thumb_rect,
                        flip,
                    );
                    (None, false, false)
                } else {
                    let replay = replays.get(&row.id).and_then(|r| r.as_ref());
                    let start = shakmaty::Board::new();
                    let board = replay.map(|r| &r.board).unwrap_or(&start);
                    board::thumbnail(
                        ui.painter(),
                        board_theme,
                        pieces,
                        ui.ctx(),
                        board,
                        thumb_rect,
                        flip,
                    );
                    match replay {
                        Some(r) => (Some(r.plies), r.checkmate, r.stalemate),
                        None => (None, false, false),
                    }
                }
            };
            meta = (plies, checkmate, stalemate);
            if thumb_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                ui.painter().rect_filled(
                    thumb_rect,
                    CornerRadius::same(THUMB_HOVER_RADIUS as u8),
                    theme.bg.with_alpha(110),
                );
                ui.painter().text(
                    thumb_rect.center(),
                    Align2::CENTER_CENTER,
                    "Review",
                    fonts::heading(12.5),
                    theme.accent_highlight.c(),
                );
            }
            if thumb_resp.clicked() {
                thumb_clicked = true;
            }
            ui.allocate_ui_with_layout(
                vec2(ARCHIVE_THUMB, CLOCK_LABEL_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(ARCHIVE_THUMB);
                    ui.spacing_mut().item_spacing.x = 3.0;
                    clock_icon(ui, theme.text_dim.c(), CLOCK_ICON);
                    trunc_label(
                        ui,
                        &row.clock_label(),
                        fonts::mono(ARCHIVE_SMALL_SIZE),
                        theme.text_dim.c(),
                    );
                },
            );
        },
    );

    let (plies, checkmate, stalemate) = meta;

    // Center: both players, rating changes, opening, move count, termination.
    let center_w = (inner_w
        - ARCHIVE_THUMB
        - ARCHIVE_RESULT_W
        - ARCHIVE_DATE_W
        - ARCHIVE_CHECK_W
        - ARCHIVE_THUMB_GAP * 4.0)
        .max(120.0);
    child.allocate_ui_with_layout(
        vec2(center_w, inner_h),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(center_w);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(ICON_TOP_GAP);
            player_line(
                ui,
                theme,
                theme_row_player(row, PieceColour::White),
                PieceColour::White,
                center_w,
            );
            ui.add_space(ARCHIVE_LINE_GAP);
            player_line(
                ui,
                theme,
                theme_row_player(row, PieceColour::Black),
                PieceColour::Black,
                center_w,
            );
            ui.add_space(META_TOP_GAP);
            ui.allocate_ui_with_layout(
                vec2(center_w, ARCHIVE_LINE_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(center_w);
                    ui.spacing_mut().item_spacing.x = CELL_GAP;
                    let moves = match plies {
                        Some(p) => move_count_label(p),
                        None => "…".to_string(),
                    };
                    let term = termination_text(row, checkmate, stalemate);
                    let term_w = if term.is_some() { TERM_W } else { 0.0 };
                    let opening_w = (center_w - MOVE_W - term_w - 18.0).max(60.0);
                    ui.allocate_ui_with_layout(
                        vec2(opening_w, ARCHIVE_LINE_H),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_width(opening_w);
                            trunc_label(
                                ui,
                                &row.opening,
                                fonts::heading(ARCHIVE_META_SIZE),
                                theme.text.c(),
                            );
                        },
                    );
                    ui.label(
                        RichText::new("·")
                            .font(fonts::heading(ARCHIVE_META_SIZE))
                            .color(theme.text_dim.c()),
                    );
                    ui.allocate_ui_with_layout(
                        vec2(MOVE_W, ARCHIVE_LINE_H),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_width(MOVE_W);
                            trunc_label(
                                ui,
                                &moves,
                                fonts::mono(11.0),
                                theme.text_dim.c(),
                            );
                        },
                    );
                    if let Some(term) = term {
                        ui.label(
                            RichText::new("·")
                                .font(fonts::heading(ARCHIVE_META_SIZE))
                                .color(theme.text_dim.c()),
                        );
                        ui.allocate_ui_with_layout(
                            vec2(term_w, ARCHIVE_LINE_H),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_width(term_w);
                                trunc_label(
                                    ui,
                                    &term,
                                    fonts::heading(ARCHIVE_META_SIZE),
                                    theme.text_dim.c(),
                                );
                            },
                        );
                    }
                },
            );
        },
    );

    // Result column: POV icon + score, then accuracy or a secondary Review
    // button (never a primary button: only the action bar uses that green).
    let mut review_clicked = false;
    child.allocate_ui_with_layout(
        vec2(ARCHIVE_RESULT_W, inner_h),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            ui.set_width(ARCHIVE_RESULT_W);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(12.0);
            let result = row_result(row, accounts);
            let (icon_name, colour) = match result {
                PlayerResult::Win => ("result-win", theme.good.c()),
                PlayerResult::Loss => ("result-loss", theme.bad.c()),
                PlayerResult::Draw => ("result-draw", theme.text_dim.c()),
                PlayerResult::Unknown => ("result-draw", theme.text_dim.c()),
            };
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                let (icon_rect, _) = ui.allocate_exact_size(
                    vec2(ARCHIVE_RESULT_ICON, ARCHIVE_RESULT_ICON),
                    Sense::hover(),
                );
                icons::paint(ui, icon_name, icon_rect, colour);
                ui.label(
                    RichText::new(score_text(&row.result))
                        .font(fonts::mono(13.0))
                        .color(theme.text.c()),
                );
            });
            ui.add_space(6.0);
            if let Some(acc) = archive_accuracy_text(row) {
                trunc_label(ui, &acc, fonts::mono(ARCHIVE_SMALL_SIZE), theme.text_dim.c());
            } else if review_button(ui, theme) {
                review_clicked = true;
            }
        },
    );

    // Date column.
    child.allocate_ui_with_layout(
        vec2(ARCHIVE_DATE_W, inner_h),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.set_width(ARCHIVE_DATE_W);
            ui.label(
                RichText::new(format_date(row.played_at.unwrap_or(row.imported_at)))
                    .font(fonts::mono(10.5))
                    .color(theme.text_dim.c()),
            );
        },
    );

    // Selection checkbox.
    let mut toggled = false;
    child.allocate_ui_with_layout(
        vec2(ARCHIVE_CHECK_W, inner_h),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.set_width(ARCHIVE_CHECK_W);
            if archive_checkbox(ui, theme, is_selected) {
                toggled = true;
            }
        },
    );

    let row_resp = ui.interact(
        rect,
        ui.scope_id().with(("archive-row-click", row.id)),
        Sense::click(),
    );
    if hover_resp.hovered() || row_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if toggled {
        actions.toggle_select = Some(row.id);
    } else if thumb_clicked || review_clicked || row_resp.clicked() {
        actions.review = Some(row.id);
    }
}

/// The row reference passed to the player line helper.
fn theme_row_player(row: &CatalogRow, colour: PieceColour) -> PlayerSide<'_> {
    let (name, elo, diff) = match colour {
        PieceColour::White => (&row.white, row.white_elo, row.white_rating_diff),
        PieceColour::Black => (&row.black, row.black_elo, row.black_rating_diff),
    };
    PlayerSide { name, elo, diff }
}

struct PlayerSide<'a> {
    name: &'a str,
    elo: Option<i64>,
    diff: Option<i32>,
}

fn player_line(ui: &mut Ui, theme: &Theme, side: PlayerSide<'_>, colour: PieceColour, width: f32) {
    let PlayerSide { name, elo, diff } = side;
    ui.allocate_ui_with_layout(
        vec2(width, ARCHIVE_LINE_H),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = ARCHIVE_SQ_GAP;
            let (sq, _) =
                ui.allocate_exact_size(vec2(ARCHIVE_SQ, ARCHIVE_SQ), Sense::hover());
            let fill = match colour {
                PieceColour::White => theme.board_light.c(),
                PieceColour::Black => theme.surface.c(),
            };
            ui.painter().rect_filled(
                sq,
                CornerRadius::same(2),
                fill,
            );
            ui.painter().rect_stroke(
                sq,
                CornerRadius::same(2),
                Stroke::new(1.0, theme.border.c()),
                egui::StrokeKind::Inside,
            );
            let reserved = ELO_W + DIFF_W + CELL_GAP * 2.0;
            let name_w = (width - ARCHIVE_SQ - reserved - ARCHIVE_SQ_GAP * 3.0).max(40.0);
            ui.allocate_ui_with_layout(
                vec2(name_w, ARCHIVE_LINE_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(name_w);
                    trunc_label(
                        ui,
                        name,
                        fonts::heading(ARCHIVE_PLAYER_SIZE),
                        theme.text.c(),
                    );
                },
            );
            ui.allocate_ui_with_layout(
                vec2(ELO_W, ARCHIVE_LINE_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(ELO_W);
                    if let Some(elo) = elo {
                        ui.label(
                            RichText::new(format!("({elo})"))
                                .font(fonts::mono(11.0))
                                .color(theme.text_dim.c()),
                        );
                    }
                },
            );
            if let Some(d) = diff {
                let (text, colour) = if d > 0 {
                    (format!("+{d}"), theme.good.c())
                } else if d < 0 {
                    (format!("{d}"), theme.bad.c())
                } else {
                    ("0".to_string(), theme.text_dim.c())
                };
                ui.allocate_ui_with_layout(
                    vec2(DIFF_W, ARCHIVE_LINE_H),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_width(DIFF_W);
                        trunc_label(ui, &text, fonts::mono(11.0), colour);
                    },
                );
            }
        },
    );
}

/// A compact 18 px checkbox; checked uses the accent fill and the on-accent
/// check icon.
fn archive_checkbox(ui: &mut Ui, theme: &Theme, checked: bool) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(vec2(ARCHIVE_CHECK_W, CHECKBOX_SIZE), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let box_rect = Rect::from_center_size(rect.center(), vec2(CHECKBOX_SIZE, CHECKBOX_SIZE));
    let cr = CornerRadius::same(CHECKBOX_RADIUS as u8);
    if checked {
        ui.painter().rect_filled(box_rect, cr, theme.accent.c());
        let c = box_rect.center();
        let ink = theme.on_accent();
        let p = ui.painter();
        p.line_segment(
            [
                pos2(c.x - CHECKBOX_INSET * 1.4, c.y + 0.2),
                pos2(c.x - CHECKBOX_INSET * 0.3, c.y + CHECKBOX_INSET),
            ],
            Stroke::new(CHECKBOX_STROKE, ink),
        );
        p.line_segment(
            [
                pos2(c.x - CHECKBOX_INSET * 0.3, c.y + CHECKBOX_INSET),
                pos2(c.x + CHECKBOX_INSET * 1.5, c.y - CHECKBOX_CENTER_OFFSET),
            ],
            Stroke::new(CHECKBOX_STROKE, ink),
        );
    } else {
        ui.painter().rect_filled(box_rect, cr, theme.surface.c());
        ui.painter().rect_stroke(
            box_rect,
            cr,
            Stroke::new(
                1.0,
                if resp.hovered() {
                    theme.accent_highlight.c()
                } else {
                    theme.border.c()
                },
            ),
            egui::StrokeKind::Inside,
        );
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            box_rect.expand(1.5),
            cr,
            Stroke::new(1.5, theme.accent_highlight.c()),
            egui::StrokeKind::Outside,
        );
    }
    resp.clicked()
}

/// Secondary "Review" button in a row. Deliberately neutral (secondary
/// surface), so the only green button on the screen is "Review selected".
fn review_button(ui: &mut Ui, theme: &Theme) -> bool {
    widgets::button(ui, theme, "Review", ButtonKind::Secondary).clicked()
}

fn paint_row_card(
    painter: &egui::Painter,
    theme: &Theme,
    rect: Rect,
    hovered: bool,
    selected: bool,
) {
    let cr = CornerRadius::same(ROW_RADIUS);
    painter.rect_filled(rect, cr, widgets::panel_fill(theme));
    if selected {
        painter.rect_filled(rect, cr, theme.accent.with_alpha(22));
    } else if hovered {
        painter.rect_filled(rect, cr, theme.accent.with_alpha(10));
    }
    let stroke = if selected {
        theme.accent.with_alpha(160)
    } else if hovered {
        theme.accent.with_alpha(110)
    } else {
        theme.border.c()
    };
    painter.rect_stroke(
        rect,
        cr,
        Stroke::new(if selected { 1.5 } else { 1.0 }, stroke),
        egui::StrokeKind::Inside,
    );
    let y = rect.top() + 0.5;
    painter.line_segment(
        [pos2(rect.left() + ROW_RADIUS as f32, y), rect.center_top()],
        Stroke::new(1.0, theme.text.with_alpha(30)),
    );
    painter.line_segment(
        [rect.center_top(), pos2(rect.right() - ROW_RADIUS as f32, y)],
        Stroke::new(1.0, theme.text.with_alpha(8)),
    );
}

fn clock_icon(ui: &mut Ui, colour: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let c = rect.center();
    let r = size * 0.3;
    let p = ui.painter();
    p.circle_stroke(c, r, Stroke::new(1.1, colour));
    p.line_segment([c, pos2(c.x, c.y - r * 0.55)], Stroke::new(1.1, colour));
    p.line_segment(
        [c, pos2(c.x + r * 0.4, c.y + r * 0.2)],
        Stroke::new(1.1, colour),
    );
}

fn trunc_label(ui: &mut Ui, text: &str, font: FontId, colour: Color32) {
    ui.add(egui::Label::new(RichText::new(text).font(font).color(colour)).truncate());
}

/// Where a row's game came from: PGN rows are identified by their stable
/// `pgn://` URL before falling back to the platform column.
fn row_source(row: &CatalogRow) -> ArchiveSource {
    if row.url.starts_with("pgn://") {
        return ArchiveSource::Pgn;
    }
    match row.platform {
        Platform::ChessCom => ArchiveSource::ChessCom,
        Platform::Lichess => ArchiveSource::Lichess,
    }
}

/// The active profile's side in a row. Synced rows already store it; imported
/// PGN rows have no account colour, so a linked username matching White or
/// Black resolves the point of view for them too.
fn resolved_colour(row: &CatalogRow, accounts: &[LinkedAccount]) -> Option<PieceColour> {
    if let Some(colour) = row.player_colour {
        return Some(colour);
    }
    if !row.url.starts_with("pgn://") {
        return None;
    }
    let white = row.white.trim();
    let black = row.black.trim();
    for account in accounts {
        let name = account.username.trim();
        if name.is_empty() {
            continue;
        }
        if name.eq_ignore_ascii_case(white) && !name.eq_ignore_ascii_case(black) {
            return Some(PieceColour::White);
        }
        if name.eq_ignore_ascii_case(black) && !name.eq_ignore_ascii_case(white) {
            return Some(PieceColour::Black);
        }
    }
    None
}

/// Result from the active profile's point of view. Falls back to a neutral
/// draw for `1/2-1/2` and unknown otherwise, never inventing a side.
fn row_result(row: &CatalogRow, accounts: &[LinkedAccount]) -> PlayerResult {
    if row.player_colour.is_some() {
        return row.player_result();
    }
    match resolved_colour(row, accounts) {
        Some(colour) => row.result_for(colour),
        None => row.player_result(),
    }
}

/// A game is reviewed when a review stored an accuracy for either side.
fn row_is_reviewed(row: &CatalogRow) -> bool {
    row.accuracy_white.is_some() || row.accuracy_black.is_some()
}

/// Both stored accuracies when both exist, otherwise the one that does.
fn archive_accuracy_text(row: &CatalogRow) -> Option<String> {
    match (row.accuracy_white, row.accuracy_black) {
        (Some(w), Some(b)) => Some(format!("{w:.1}% · {b:.1}%")),
        (Some(v), None) | (None, Some(v)) => Some(format!("{v:.1}%")),
        (None, None) => None,
    }
}

fn score_text(result: &str) -> &str {
    match result {
        "1-0" | "0-1" | "1/2-1/2" => result,
        _ => "-",
    }
}

fn termination_text(row: &CatalogRow, checkmate: bool, stalemate: bool) -> Option<String> {
    if let Some(t) = row.termination.as_deref() {
        if let Some(label) = termination_label(t) {
            return Some(label.to_string());
        }
    }
    if checkmate {
        return Some("Checkmate".into());
    }
    if stalemate {
        return Some("Stalemate".into());
    }
    match row.result.as_str() {
        "1/2-1/2" => Some("Draw".into()),
        _ => None,
    }
}

/// The sync cursor to resume from after linking `account_id`.
///
/// A freshly linked account has not synced yet, so this resolves to `None`
/// and the importer reads the whole archive. Re-linking an account that already
/// synced returns its existing row and its `last_sync_at`, so only newer games
/// are fetched.
fn resume_since(accounts: &[LinkedAccount], account_id: i64) -> Option<i64> {
    accounts
        .iter()
        .find(|a| a.id == account_id)
        .and_then(|a| a.last_sync_at)
}

/// The request a Sync click (or a fresh link) hands to the import worker.
fn sync_request_for(app: &App, state: &AccountsUi, target: AccountTarget) -> SyncRequest {
    let mut request = SyncRequest::new(target);
    request.filters = state.filters.clone();
    request.format = state.format;
    // Connected Lichess accounts keep their access token in the credential
    // store; older profiles may still have a token in settings.
    request.token = app
        .lichess_access_token(app.active_profile)
        .filter(|t| !t.trim().is_empty());
    if request.target.platform == Platform::ChessCom {
        // Chess.com's public API takes no token; sending one would be noise.
        request.token = None;
    }
    request
}

fn start_sync(app: &mut App, state: &mut AccountsUi, target: AccountTarget) {
    if app.sync_job.is_some() {
        state.error = Some("An import is already running. Wait for it or cancel it.".into());
        return;
    }
    let request = sync_request_for(app, state, target);
    let username = request.target.username.clone();
    let job: SyncJob = SyncJob::spawn(app.db_path.clone(), app.active_profile, request);
    app.sync_job = Some(job);
    state.error = None;
    app.toast(format!("Importing games from {username}…"), false);
}

/// "3 minutes ago", from a stored timestamp.
fn relative(secs: i64) -> String {
    let delta = crate::data::now() - secs;
    if delta < 0 {
        return "just now".into();
    }
    let minutes = delta / 60;
    let hours = minutes / 60;
    let days = hours / 24;
    match (days, hours, minutes) {
        (d, _, _) if d >= 1 => format!("{d} day{} ago", plural(d)),
        (_, h, _) if h >= 1 => format!("{h} hour{} ago", plural(h)),
        (_, _, m) if m >= 1 => format!("{m} minute{} ago", plural(m)),
        _ => "just now".into(),
    }
}

fn plural(n: i64) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_fields_round_trip_through_the_filters() {
        let mut state = AccountsUi {
            since_text: "2024-01-01".into(),
            until_text: "2024-06-30".into(),
            min_elo_text: "1200".into(),
            max_elo_text: "1900".into(),
            max_games_text: "50".into(),
            opening_text: " Sicilian ".into(),
            ..Default::default()
        };
        state.commit_text().unwrap();
        assert_eq!(state.filters.since, parse_date("2024-01-01"));
        assert_eq!(state.filters.until, parse_date("2024-06-30"));
        assert_eq!(state.filters.min_opponent_elo, Some(1200));
        assert_eq!(state.filters.max_opponent_elo, Some(1900));
        assert_eq!(state.filters.max_games, Some(50));
        assert_eq!(state.filters.opening.as_deref(), Some("Sicilian"));
        // Six fields were typed, but the two Elo bounds are one filter, so the
        // readout says five. The count is the number of filters, not of boxes.
        assert_eq!(state.filters.active_count(), 5);
    }

    #[test]
    fn a_typo_in_a_date_is_reported_and_the_old_value_kept() {
        let mut state = AccountsUi {
            since_text: "2024-01-01".into(),
            ..Default::default()
        };
        state.commit_text().unwrap();
        let pinned = state.filters.since;

        state.since_text = "2024-13-45".into();
        let err = state.commit_text().unwrap_err();
        assert!(err.contains("Since"), "{err}");
        // The bad text did not reach the filters.
        assert_eq!(state.filters.since, pinned);
    }

    #[test]
    fn an_inverted_range_is_refused() {
        let mut state = AccountsUi {
            since_text: "2024-06-01".into(),
            until_text: "2024-01-01".into(),
            ..Default::default()
        };
        assert!(state.commit_text().unwrap_err().contains("inverted"));
    }

    #[test]
    fn empty_fields_clear_the_filters() {
        let mut state = AccountsUi {
            since_text: "2024-01-01".into(),
            ..Default::default()
        };
        state.filters.rated_only = true;
        state.commit_text().unwrap();
        assert_eq!(state.filters.since, parse_date("2024-01-01"));

        state.since_text.clear();
        state.opening_text = "   ".into();
        state.commit_text().unwrap();
        assert_eq!(state.filters.since, None);
        assert_eq!(state.filters.opening, None);
    }

    #[test]
    fn zero_max_games_means_every_game() {
        let mut state = AccountsUi {
            max_games_text: "0".into(),
            ..Default::default()
        };
        state.commit_text().unwrap();
        assert_eq!(state.filters.max_games, None);
    }

    fn linked(id: i64, last_sync_at: Option<i64>) -> LinkedAccount {
        LinkedAccount {
            id,
            platform: Platform::ChessCom,
            username: "Ibra1006i".into(),
            last_sync_at,
            created_at: 0,
            games: 0,
            last_status: None,
        }
    }

    #[test]
    fn resume_cursor_keeps_a_synced_accounts_timestamp() {
        let accounts = vec![linked(1, None), linked(2, Some(1_700_000_000))];
        assert_eq!(resume_since(&accounts, 1), None);
        assert_eq!(resume_since(&accounts, 2), Some(1_700_000_000));
        assert_eq!(resume_since(&accounts, 99), None);
    }

    #[test]
    fn link_auto_sync_request_carries_the_new_account_and_no_chesscom_token() {
        let app = crate::app::test_support::test_app();
        let profile = app.active_profile;
        app.db
            .set_setting(profile, TOKEN_KEY, "lip_secret")
            .unwrap();
        let state = AccountsUi::default();
        let target = AccountTarget {
            account_id: 7,
            platform: Platform::ChessCom,
            username: "Ibra1006i".into(),
            since: Some(1_700_000_000),
        };
        let request = sync_request_for(&app, &state, target);
        assert_eq!(request.target.account_id, 7);
        assert_eq!(request.target.platform, Platform::ChessCom);
        assert_eq!(request.target.username, "Ibra1006i");
        assert_eq!(request.target.since, Some(1_700_000_000));
        assert_eq!(request.token, None);
    }

    #[test]
    fn relative_times_read_naturally() {
        let now = crate::data::now();
        assert_eq!(relative(now), "just now");
        assert_eq!(relative(now - 60), "1 minute ago");
        assert_eq!(relative(now - 120), "2 minutes ago");
        assert_eq!(relative(now - 3_600), "1 hour ago");
        assert_eq!(relative(now - 90_000), "1 day ago");
        assert_eq!(relative(now - 200_000), "2 days ago");
    }

    fn catalog_row(
        queue_state: Option<&str>,
        player_colour: Option<PieceColour>,
        accuracy_white: Option<f64>,
        accuracy_black: Option<f64>,
    ) -> CatalogRow {
        CatalogRow {
            id: 1,
            platform: Platform::ChessCom,
            url: "https://example.test/g/1".into(),
            white: "Me".into(),
            black: "Them".into(),
            white_elo: Some(1500),
            black_elo: Some(1510),
            result: "1-0".into(),
            time_control: Some("600".into()),
            time_class: Some(TimeClass::Rapid),
            player_colour,
            rated: true,
            eco: Some("C50".into()),
            opening: "Italian Game".into(),
            played_at: Some(1_700_000_000),
            imported_at: 1_700_000_100,
            account_username: Some("me".into()),
            accuracy_white,
            accuracy_black,
            queue_state: queue_state.map(str::to_string),
            termination: Some("Normal".into()),
            white_rating_diff: Some(0),
            black_rating_diff: Some(0),
        }
    }

    #[test]
    fn reviewed_and_accuracy_follow_stored_accuracies() {
        let white = Some(PieceColour::White);
        let reviewed = catalog_row(Some("done"), white, Some(80.0), Some(70.0));
        assert!(row_is_reviewed(&reviewed));
        assert_eq!(archive_accuracy_text(&reviewed).as_deref(), Some("80.0% · 70.0%"));

        let black_only = catalog_row(None, Some(PieceColour::Black), None, Some(61.5));
        assert!(row_is_reviewed(&black_only));
        assert_eq!(archive_accuracy_text(&black_only).as_deref(), Some("61.5%"));

        let unreviewed = catalog_row(None, white, None, None);
        assert!(!row_is_reviewed(&unreviewed));
        assert_eq!(archive_accuracy_text(&unreviewed), None);
    }

    #[test]
    fn result_filter_matches_the_profile_point_of_view() {
        let white_row = catalog_row(None, Some(PieceColour::White), None, None);
        let black_row = catalog_row(None, Some(PieceColour::Black), None, None);
        // White won, so black's player result is a loss.
        assert_eq!(row_result(&white_row, &[]), PlayerResult::Win);
        assert_eq!(row_result(&black_row, &[]), PlayerResult::Loss);

        let mut filter = ArchiveFilter {
            result: ArchiveResult::Wins,
            ..Default::default()
        };
        assert!(filter.matches(&white_row, &[]));
        assert!(!filter.matches(&black_row, &[]));
        filter.result = ArchiveResult::Losses;
        assert!(!filter.matches(&white_row, &[]));
        assert!(filter.matches(&black_row, &[]));
    }

    #[test]
    fn pgn_rows_resolve_their_side_from_linked_usernames_and_stay_neutral_otherwise() {
        let mut pgn = catalog_row(None, None, None, None);
        pgn.url = "pgn://abc".into();
        pgn.platform = Platform::ChessCom;
        pgn.white = "Ibra1006i".into();
        pgn.black = "Opponent".into();
        pgn.result = "1-0".into();

        assert_eq!(row_source(&pgn), ArchiveSource::Pgn);
        assert_eq!(row_result(&pgn, &[]), PlayerResult::Unknown);

        let accounts = vec![linked(1, None)];
        assert_eq!(resolved_colour(&pgn, &accounts), Some(PieceColour::White));
        assert_eq!(row_result(&pgn, &accounts), PlayerResult::Win);

        let mut draw = pgn.clone();
        draw.result = "1/2-1/2".into();
        assert_eq!(row_result(&draw, &accounts), PlayerResult::Draw);

        let mut no_match = pgn.clone();
        no_match.white = "Someone".into();
        no_match.black = "Else".into();
        assert_eq!(row_result(&no_match, &accounts), PlayerResult::Unknown);
    }

    #[test]
    fn source_and_search_filters_narrow_the_archive() {
        let mut pgn = catalog_row(None, Some(PieceColour::White), None, None);
        pgn.url = "pgn://abc".into();
        pgn.opening = "Sicilian Defence".into();
        let mut lichess = catalog_row(None, Some(PieceColour::White), None, None);
        lichess.platform = Platform::Lichess;
        lichess.url = "https://lichess.org/abc".into();
        lichess.white = "Magnus".into();
        lichess.time_class = Some(TimeClass::Blitz);

        assert_eq!(row_source(&pgn), ArchiveSource::Pgn);
        assert_eq!(row_source(&lichess), ArchiveSource::Lichess);

        let mut filter = ArchiveFilter {
            source: ArchiveSource::Pgn,
            ..Default::default()
        };
        assert!(filter.matches(&pgn, &[]));
        assert!(!filter.matches(&lichess, &[]));

        filter.source = ArchiveSource::Lichess;
        assert!(!filter.matches(&pgn, &[]));
        assert!(filter.matches(&lichess, &[]));

        filter.source = ArchiveSource::All;
        filter.search = "  magnus ".into();
        assert!(filter.matches(&lichess, &[]));
        assert!(!filter.matches(&pgn, &[]));

        filter.search = "sicilian".into();
        assert!(filter.matches(&pgn, &[]));
        assert!(!filter.matches(&lichess, &[]));

        filter.search.clear();
        filter.time_class = Some(TimeClass::Blitz);
        assert!(filter.matches(&lichess, &[]));
        assert!(!filter.matches(&pgn, &[]));
    }

    #[test]
    fn reviewed_only_filter_uses_stored_accuracies() {
        let reviewed = catalog_row(None, Some(PieceColour::White), Some(82.0), None);
        let plain = catalog_row(None, Some(PieceColour::White), None, None);
        let filter = ArchiveFilter {
            reviewed_only: true,
            ..Default::default()
        };
        assert!(filter.matches(&reviewed, &[]));
        assert!(!filter.matches(&plain, &[]));
    }

    #[test]
    fn view_sorts_by_date_newest_or_oldest_and_rebuilds_on_change() {
        let mut state = AccountsUi::default();
        let mut a = catalog_row(None, Some(PieceColour::White), None, None);
        a.id = 1;
        a.played_at = Some(100);
        let mut b = catalog_row(None, Some(PieceColour::White), None, None);
        b.id = 2;
        b.played_at = Some(300);
        let mut c = catalog_row(None, Some(PieceColour::White), None, None);
        c.id = 3;
        c.played_at = Some(200);
        state.rows = vec![a, b, c];
        state.refresh_view(&[]);
        assert_eq!(state.visible, vec![1, 2, 0]);
        state.filter.sort = ArchiveSort::Oldest;
        state.refresh_view(&[]);
        assert_eq!(state.visible, vec![0, 2, 1]);
        state.filter.search = "nobody".into();
        state.refresh_view(&[]);
        assert!(state.visible.is_empty());
    }

    #[test]
    fn visible_row_range_skips_offscreen_rows() {
        let clip = Rect::from_min_max(pos2(0.0, 100.0), pos2(400.0, 300.0));
        // Pitch 104: rows 0..3 intersect y=100..300 partially/fully.
        let range = visible_row_range(clip, 0.0, 104.0, 100);
        assert_eq!(range, 0..3);
        let range = visible_row_range(clip, 1000.0, 104.0, 100);
        assert_eq!(range, 0..0);
        let range = visible_row_range(clip, 0.0, 104.0, 0);
        assert_eq!(range, 0..0);
        let range = visible_row_range(clip, 0.0, 0.0, 10);
        assert_eq!(range, 0..0);
    }

    #[test]
    fn buffer_expands_the_visible_range_without_leaving_the_rows() {
        assert_eq!(buffered_range(0..0, 100, 4), 0..0);
        assert_eq!(buffered_range(0..0, 0, 4), 0..0);
        assert_eq!(buffered_range(10..12, 100, 4), 6..16);
        assert_eq!(buffered_range(0..3, 100, 4), 0..7);
        assert_eq!(buffered_range(97..100, 100, 4), 93..100);
        assert_eq!(buffered_range(0..5, 2, 4), 0..2);
    }

    #[test]
    fn truncate_keeps_short_names_and_marks_cut_names() {
        assert_eq!(truncate("short", 10), "short");
        assert_eq!(truncate("exactly", 7), "exactly");
        assert_eq!(truncate("abcdef", 4), "abc…");
        assert_eq!(truncate("", 3), "");
        let cut = truncate("ééééé", 3);
        assert_eq!(cut, "éé…");
        assert!(cut.chars().count() <= 3);
        assert!(truncate("a much longer name", 8).chars().count() <= 8);
    }
}
