//! Game Catalog: every Chess.com and Lichess game imported into this profile.
//!
//! The list is the player's own library: final position, both players, the
//! result, the opening, the termination and, once a review exists, the
//! accuracy. Nothing here is invented: every field is read from the stored
//! game by [`crate::data::catalog`], the final board is replayed from the
//! stored PGN once and cached, and a review is opened from storage rather than
//! recalculated here.
//!
//! Rows are reserved as empty rectangles and only painted when they are inside
//! the scroll viewport, so a library of a thousand games scrolls as cheaply as
//! one of ten.

use std::collections::{HashMap, HashSet};

use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2,
};
use shakmaty::Color as PieceColour;

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::data::catalog::{
    CatalogRow, CatalogSort, CatalogTab, FAVOURITES_KEY, Replay, encode_favourites, filter_counts,
    move_count_label, parse_favourites, replay_final, visible_indices,
};
use crate::data::format_date;
use crate::import::{Platform, PlayerResult};
use crate::jobs::Job;
use crate::theme::Theme;
use crate::ui::board;
use crate::ui::screens::game_review::ReviewScreen;
use crate::ui::widgets::{self, ButtonKind};

const ROW_H: f32 = 176.0;
const ROW_PAD_X: f32 = 14.0;
const ROW_PAD_Y: f32 = 13.0;
const THUMB: f32 = 150.0;
const BADGE_W: f32 = 84.0;
const ACTIONS_W: f32 = 124.0;

const GRID_MIN_W: f32 = 320.0;
const GRID_GAP: f32 = 14.0;
const GRID_CARD_H: f32 = 300.0;
const GRID_THUMB: f32 = 124.0;

/// Replays parsed for a batch of visible catalog rows: their ids and the job.
type ReplayBatch = (Vec<i64>, Job<Result<Vec<(i64, Option<Replay>)>, String>>);

/// Screen state, kept across navigation so filters, search, favourites and
/// cached final positions survive a trip to another screen.
pub struct CatalogUi {
    pub rows: Vec<CatalogRow>,
    pub loaded: bool,
    pub tab: CatalogTab,
    pub platform: Option<Platform>,
    pub sort: CatalogSort,
    pub search: String,
    search_focus: bool,
    pub view_grid: bool,
    pub selected: HashSet<i64>,
    pub favourites: HashSet<i64>,
    pub fav_loaded: bool,
    pub replays: HashMap<i64, Option<Replay>>,
    /// Catalog rows being read on a worker for the first load or a reload.
    rows_job: Option<Job<Result<Vec<CatalogRow>, String>>>,
    /// In-flight PGN replay parses, batched per frame for the visible rows
    /// without a cached final position; finished results land in `replays`.
    replay_jobs: Vec<ReplayBatch>,
    replay_pending: HashSet<i64>,
    replay_requests: Vec<i64>,
    /// Saved favourites loaded off the interface thread (JSON parse).
    fav_job: Option<Job<Result<HashSet<i64>, String>>>,
    /// Latest favourites set waiting to be written after the current save.
    fav_dirty: Option<HashSet<i64>>,
    fav_save_job: Option<Job<Result<(), String>>>,
    /// Queue-selected write running on a worker.
    queue_job: Option<Job<Result<usize, String>>>,
    pub pieces: crate::assets::pieces::PieceArt,
    pub pieces_rev: Option<u64>,
    pub error: Option<String>,
    pub notice: Option<String>,
    /// Filtered, sorted row indices and per-tab counts, rebuilt only when a
    /// filter, search, sort, favourites or row set changes.
    visible: Vec<usize>,
    counts: [usize; 7],
    view_key: Option<FilterKey>,
    rows_rev: u64,
}

#[derive(Debug, PartialEq, Eq)]
struct FilterKey {
    tab: CatalogTab,
    platform: Option<Platform>,
    sort: CatalogSort,
    search: String,
    fav_len: usize,
    rows_rev: u64,
}

impl CatalogUi {
    fn refresh_view(&mut self) {
        let key = FilterKey {
            tab: self.tab,
            platform: self.platform,
            sort: self.sort,
            search: self.search.clone(),
            fav_len: self.favourites.len(),
            rows_rev: self.rows_rev,
        };
        if self.view_key.as_ref() == Some(&key) {
            return;
        }
        self.counts = filter_counts(&self.rows, self.platform, &self.search, &self.favourites);
        self.visible = visible_indices(
            &self.rows,
            self.tab,
            self.platform,
            self.sort,
            &self.search,
            &self.favourites,
        );
        self.view_key = Some(key);
    }
}

impl Default for CatalogUi {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            loaded: false,
            tab: CatalogTab::All,
            platform: None,
            sort: CatalogSort::Newest,
            search: String::new(),
            search_focus: false,
            view_grid: false,
            selected: HashSet::new(),
            favourites: HashSet::new(),
            fav_loaded: false,
            replays: HashMap::new(),
            rows_job: None,
            replay_jobs: Vec::new(),
            replay_pending: HashSet::new(),
            replay_requests: Vec::new(),
            fav_job: None,
            fav_dirty: None,
            fav_save_job: None,
            queue_job: None,
            pieces: crate::assets::pieces::PieceArt::new(),
            pieces_rev: None,
            error: None,
            notice: None,
            visible: Vec::new(),
            counts: [0; 7],
            view_key: None,
            rows_rev: 0,
        }
    }
}

/// What the rows asked for this frame. Applied after the list so drawing can
/// borrow the rows and the replay cache at the same time.
/// Keyboard actions for the Game Catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogKey {
    FocusSearch,
    OpenFirst,
    ToggleSelectFirst,
    QueueSelected,
    ClearFilters,
}

pub fn handle_shortcut(app: &mut App, key: CatalogKey, ctx: &egui::Context) {
    let mut state = std::mem::take(&mut app.catalog_ui);
    state.refresh_view();
    match key {
        CatalogKey::FocusSearch => state.search_focus = true,
        CatalogKey::OpenFirst => {
            if let Some(id) = state
                .visible
                .first()
                .and_then(|&idx| state.rows.get(idx))
                .map(|row| row.id)
            {
                if app.review.is_none() {
                    app.review = Some(ReviewScreen::default());
                }
                if let Some(mut screen) = app.review.take() {
                    screen.auto_selected = true;
                    screen.open_game(app, id);
                    app.review = Some(screen);
                }
                app.catalog_ui = state;
                app.navigate(Route::GameReview, ctx);
                return;
            }
        }
        CatalogKey::ToggleSelectFirst => {
            if let Some(id) = state
                .visible
                .first()
                .and_then(|&idx| state.rows.get(idx))
                .map(|row| row.id)
                && !state.selected.remove(&id)
            {
                state.selected.insert(id);
            }
        }
        CatalogKey::QueueSelected => {
            if state.queue_job.is_none() {
                let profile = app.active_profile;
                let mut ids: Vec<i64> = state.selected.iter().copied().collect();
                ids.sort_unstable();
                if !ids.is_empty() {
                    state.notice = Some("Adding selected games to the review queue…".into());
                    state.queue_job = Some(app.db_job(move |db| {
                        db.enqueue_games(profile, &ids)
                            .map_err(|e| format!("Could not add games to the queue: {e}"))
                    }));
                }
            }
        }
        CatalogKey::ClearFilters => {
            state.tab = CatalogTab::All;
            state.platform = None;
            state.sort = CatalogSort::Newest;
            state.search.clear();
            state.notice = None;
        }
    }
    app.catalog_ui = state;
}

#[derive(Default)]
struct Actions {
    review: Option<i64>,
    toggle_fav: Option<i64>,
    toggle_sel: Option<i64>,
    queue_selected: bool,
    open_queue: bool,
    clear_filters: bool,
    retry: bool,
    goto_accounts: bool,
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let _span = tracing::trace_span!("catalog_draw").entered();
    let theme = app.theme().clone();
    let board_theme = app.board_theme();
    let profile = app.active_profile;
    let locale = app.locale;
    let mut state = std::mem::take(&mut app.catalog_ui);

    if !state.loaded && state.rows_job.is_none() {
        state.loaded = true;
        state.error = None;
        state.rows_job = Some(app.db_job(move |db| {
            db.catalog_rows(profile)
                .map_err(|e| format!("Could not read the catalog: {e}"))
        }));
    }
    // Pump finished worker results before the view cache is refreshed so new
    // rows, favourites and replays appear in the same frame they arrive.
    pump_catalog_jobs(app, &mut state);
    if !state.fav_loaded {
        state.fav_loaded = true;
        let read_error = locale.pick("Could not read favourites", "Could not read favorites");
        state.fav_job = Some(app.db_job(move |db| {
            let text = db
                .get_setting(profile, FAVOURITES_KEY)
                .map_err(|e| format!("{read_error}: {e}"))?;
            Ok(parse_favourites(text.as_deref()))
        }));
        pump_catalog_jobs(app, &mut state);
    }
    if let Some(job) = state.fav_job.as_mut()
        && let Some(result) = job.poll()
    {
        state.fav_job = None;
        match result {
            Ok(favs) => state.favourites = favs,
            Err(e) => {
                state.error.get_or_insert(e);
            }
        }
    }
    board::sync_pieces(&mut state.pieces, &mut state.pieces_rev, app);

    let chesscom = state
        .rows
        .iter()
        .filter(|r| r.platform == Platform::ChessCom)
        .count();
    let lichess = state.rows.len() - chesscom;
    page_header(
        ui,
        &theme,
        "Game Catalog",
        "Every imported Chess.com and Lichess game, with its final position, speed, result and opening.",
        |ui| {
            widgets::chip(
                ui,
                &theme,
                &format!("{} games", state.rows.len()),
                theme.text_dim.c(),
            );
            if chesscom > 0 {
                widgets::chip(
                    ui,
                    &theme,
                    &format!("Chess.com {chesscom}"),
                    theme.text_dim.c(),
                );
            }
            if lichess > 0 {
                widgets::chip(
                    ui,
                    &theme,
                    &format!("Lichess {lichess}"),
                    theme.text_dim.c(),
                );
            }
        },
    );

    let mut actions = Actions::default();

    if state.error.is_some() && state.rows.is_empty() {
        let message = state.error.clone().unwrap_or_default();
        error_banner(ui, &theme, &message, &mut actions);
    } else if state.rows.is_empty() && state.rows_job.is_some() {
        widgets::card(ui, &theme, 24.0, |ui| {
            ui.set_min_height(140.0);
            ui.vertical_centered(|ui| {
                ui.add_space(26.0);
                ui.spinner();
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Loading your games…")
                        .font(fonts::heading(14.0))
                        .color(theme.text_dim.c()),
                );
            });
        });
    } else if state.rows.is_empty() {
        widgets::card(ui, &theme, 24.0, |ui| {
            ui.set_min_height(190.0);
            ui.vertical_centered(|ui| {
                ui.add_space(22.0);
                ui.label(
                    RichText::new("No games in the catalog yet")
                        .font(fonts::heading(18.0))
                        .color(theme.text.c()),
                );
                ui.add_space(6.0);
                ui.allocate_ui_with_layout(
                    vec2(660.0, 40.0),
                    egui::Layout::top_down(egui::Align::Center),
                    |ui| {
                        ui.label(
                            RichText::new(
                                "Link a Chess.com or Lichess account and import your games. One account per platform, two in total. Every game you import lands here with its final position, result and opening.",
                            )
                            .font(fonts::prose(13.0))
                            .color(theme.text_dim.c()),
                        );
                    },
                );
            });
            ui.add_space(18.0);
            ui.vertical_centered(|ui| {
                if widgets::button(
                    ui,
                    &theme,
                    "Import from Accounts & Import",
                    ButtonKind::Primary,
                )
                .clicked()
                {
                    actions.goto_accounts = true;
                }
            });
        });
    } else {
        state.refresh_view();
        filters_card(ui, &theme, locale, &mut state, &mut actions);
        // A tab, platform, sort or search change inside the card takes effect
        // in the same frame without rebuilding when nothing changed.
        state.refresh_view();
        ui.add_space(10.0);
        if let Some(msg) = state.notice.clone() {
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                ui.label(
                    RichText::new(msg)
                        .font(fonts::heading(12.0))
                        .color(theme.text_dim.c()),
                );
            });
            ui.add_space(4.0);
        }
        if let Some(err) = state.error.clone() {
            error_banner(ui, &theme, &err, &mut actions);
        }
        if state.visible.is_empty() {
            no_matches_card(ui, &theme, locale, &state, &mut actions);
        } else if state.view_grid {
            draw_grid(ui, &theme, &board_theme, &mut state, &mut actions);
        } else {
            draw_list(ui, &theme, &board_theme, &mut state, &mut actions);
        }
    }

    if let Some(id) = actions.toggle_fav {
        if !state.favourites.remove(&id) {
            state.favourites.insert(id);
        }
        if state.fav_save_job.is_some() {
            state.fav_dirty = Some(state.favourites.clone());
        } else {
            let current = state.favourites.clone();
            start_favourites_save(app, &mut state, current);
        }
    }
    if let Some(id) = actions.toggle_sel
        && !state.selected.remove(&id)
    {
        state.selected.insert(id);
    }
    if actions.clear_filters {
        state.tab = CatalogTab::All;
        state.platform = None;
        state.sort = CatalogSort::Newest;
        state.search.clear();
        state.notice = None;
    }
    if actions.retry {
        state.rows_job = None;
        state.loaded = false;
        state.error = None;
    }
    if actions.queue_selected && state.queue_job.is_none() {
        let mut ids: Vec<i64> = state.selected.iter().copied().collect();
        ids.sort_unstable();
        if !ids.is_empty() {
            state.notice = Some("Adding selected games to the review queue…".into());
            state.queue_job = Some(app.db_job(move |db| {
                db.enqueue_games(profile, &ids)
                    .map_err(|e| format!("Could not add games to the queue: {e}"))
            }));
        }
    }
    pump_catalog_jobs(app, &mut state);

    // Start PGN replay parses for rows that asked for one this frame. One
    // worker job opens the database once for the whole batch instead of once
    // per visible row.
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
            if !batch.contains(&id) {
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

    let review = actions.review;
    let open_queue = actions.open_queue;
    let goto_accounts = actions.goto_accounts;
    if let Some(id) = review {
        if app.review.is_none() {
            app.review = Some(ReviewScreen::default());
        }
        if let Some(mut screen) = app.review.take() {
            screen.auto_selected = true;
            screen.open_game(app, id);
            app.review = Some(screen);
        }
    }
    app.catalog_ui = state;
    if goto_accounts {
        app.navigate(Route::Accounts, ui.ctx());
    } else if open_queue {
        app.navigate(Route::ReviewQueue, ui.ctx());
    } else if review.is_some() {
        app.navigate(Route::GameReview, ui.ctx());
    }
}

fn start_favourites_save(app: &mut App, state: &mut CatalogUi, favourites: HashSet<i64>) {
    let profile = app.active_profile;
    let save_error = app
        .locale
        .pick("Could not save favourites", "Could not save favorites");
    state.fav_save_job = Some(app.db_job(move |db| {
        db.set_setting(profile, FAVOURITES_KEY, &encode_favourites(&favourites))
            .map_err(|e| format!("{save_error}: {e}"))
    }));
}

/// Apply finished favourites, queue and replay results.
fn pump_catalog_jobs(app: &mut App, state: &mut CatalogUi) {
    if let Some(job) = state.rows_job.as_mut()
        && let Some(result) = job.poll()
    {
        state.rows_job = None;
        match result {
            Ok(rows) => {
                state.rows = rows;
                state.rows_rev = state.rows_rev.wrapping_add(1);
                state.error = None;
                let ids: HashSet<i64> = state.rows.iter().map(|r| r.id).collect();
                state.selected.retain(|id| ids.contains(id));
                state.replays.retain(|id, _| ids.contains(id));
            }
            Err(e) => state.error = Some(e),
        }
    }
    if let Some(job) = state.fav_save_job.as_mut()
        && let Some(result) = job.poll()
    {
        state.fav_save_job = None;
        if let Err(e) = result {
            app.toast(e, true);
        } else if let Some(next) = state.fav_dirty.take() {
            start_favourites_save(app, state, next);
        }
    }
    if let Some(job) = state.queue_job.as_mut()
        && let Some(result) = job.poll()
    {
        state.queue_job = None;
        match result {
            Ok(0) => {
                let msg = "Those games are already in the review queue.".to_string();
                app.toast(msg.clone(), false);
                state.notice = Some(msg);
            }
            Ok(n) => {
                let msg = format!("{n} game(s) added to the review queue.");
                app.toast(msg.clone(), false);
                state.notice = Some(msg);
                state.selected.clear();
                state.rows_job = None;
                state.loaded = false;
            }
            Err(e) => {
                state.notice = None;
                app.toast(e, true);
            }
        }
    }
    let mut i = 0;
    while i < state.replay_jobs.len() {
        if let Some(result) = state.replay_jobs[i].1.poll() {
            let (ids, _) = state.replay_jobs.remove(i);
            for id in &ids {
                state.replay_pending.remove(id);
            }
            match result {
                Ok(done) => {
                    for (id, replay) in done {
                        state.replays.insert(id, replay);
                    }
                }
                Err(_) => {
                    for id in ids {
                        state.replays.insert(id, None);
                    }
                }
            }
        } else {
            i += 1;
        }
    }
}

fn error_banner(ui: &mut Ui, theme: &Theme, message: &str, actions: &mut Actions) {
    widgets::card(ui, theme, 14.0, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(message)
                    .font(fonts::prose(13.0))
                    .color(theme.bad.c()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, theme, "Retry", ButtonKind::Secondary).clicked() {
                    actions.retry = true;
                }
            });
        });
    });
    ui.add_space(widgets::GAP);
}

fn no_matches_card(
    ui: &mut Ui,
    theme: &Theme,
    locale: crate::locale::Locale,
    state: &CatalogUi,
    actions: &mut Actions,
) {
    let message = if state.tab == CatalogTab::Favourites {
        locale.pick(
            "No favourites yet. Tap the heart on a game to keep it here.",
            "No favorites yet. Tap the heart on a game to keep it here.",
        )
    } else {
        "No games match these filters. Try another tab, platform or search."
    };
    widgets::card(ui, theme, 22.0, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(14.0);
            ui.label(
                RichText::new(message)
                    .font(fonts::heading(14.0))
                    .color(theme.text_dim.c()),
            );
            ui.add_space(12.0);
            if widgets::button(ui, theme, "Clear filters", ButtonKind::Secondary).clicked() {
                actions.clear_filters = true;
            }
            ui.add_space(8.0);
        });
    });
}

fn count_label(tab: CatalogTab, n: usize, locale: crate::locale::Locale) -> String {
    match tab {
        CatalogTab::All => format!("All Games ({n})"),
        CatalogTab::Favourites => format!("{} ({n})", tab.label_in(locale)),
        other => format!("{} Games ({n})", other.label_in(locale)),
    }
}

fn queue_label(n: usize) -> String {
    if n > 0 {
        format!("Queue selected ({n})")
    } else {
        "Queue selected".to_string()
    }
}

fn filters_card(
    ui: &mut Ui,
    theme: &Theme,
    locale: crate::locale::Locale,
    state: &mut CatalogUi,
    actions: &mut Actions,
) {
    let counts = state.counts;
    let visible_count = state.visible.len();
    widgets::card(ui, theme, 16.0, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            paint_tabs(ui, theme, locale, &mut state.tab, &counts);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let w = (ui.available_width() - 10.0).clamp(200.0, 300.0);
                let response = widgets::text_field_sized(
                    ui,
                    theme,
                    &mut state.search,
                    "Search players, openings, ECO…",
                    false,
                    w,
                );
                if state.search_focus {
                    response.request_focus();
                    state.search_focus = false;
                }
            });
        });
        ui.add_space(8.0);
        widgets::divider(ui, theme);
        ui.add_space(8.0);
        let has_filters = state.tab != CatalogTab::All
            || state.platform.is_some()
            || state.sort != CatalogSort::Newest
            || !state.search.trim().is_empty();
        ui.horizontal(|ui| {
            let plat_text = state.platform.map(|p| p.label()).unwrap_or("All platforms");
            egui::ComboBox::from_id_salt("catalog-platform")
                .selected_text(
                    RichText::new(plat_text)
                        .font(fonts::heading(12.5))
                        .color(theme.text.c()),
                )
                .width(138.0)
                .show_ui(ui, |ui| {
                    if widgets::selectable_row(ui, theme, state.platform.is_none(), "All platforms")
                        .clicked()
                    {
                        state.platform = None;
                    }
                    for p in Platform::ALL {
                        if widgets::selectable_row(ui, theme, state.platform == Some(p), p.label())
                            .clicked()
                        {
                            state.platform = Some(p);
                        }
                    }
                });
            ui.add_space(4.0);
            ui.label(
                RichText::new(count_label(state.tab, visible_count, locale))
                    .font(fonts::heading(13.0))
                    .color(theme.text.c()),
            );
            ui.add_space(4.0);
            egui::ComboBox::from_id_salt("catalog-sort")
                .selected_text(
                    RichText::new(state.sort.label())
                        .font(fonts::heading(12.0))
                        .color(theme.text_dim.c()),
                )
                .width(172.0)
                .show_ui(ui, |ui| {
                    for sort in CatalogSort::ALL {
                        if widgets::selectable_row(ui, theme, state.sort == sort, sort.label())
                            .clicked()
                        {
                            state.sort = sort;
                        }
                    }
                });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, theme, "Open review queue", ButtonKind::Ghost).clicked() {
                    actions.open_queue = true;
                }
                let n = state.selected.len();
                if queue_selected_button(ui, theme, n > 0, &queue_label(n)) {
                    actions.queue_selected = true;
                }
                view_toggle(ui, theme, &mut state.view_grid);
                if has_filters
                    && widgets::button(ui, theme, "Clear filters", ButtonKind::Ghost).clicked()
                {
                    actions.clear_filters = true;
                }
            });
        });
    });
}

fn paint_tabs(
    ui: &mut Ui,
    theme: &Theme,
    locale: crate::locale::Locale,
    current: &mut CatalogTab,
    counts: &[usize],
) {
    for (i, tab) in CatalogTab::ALL.into_iter().enumerate() {
        let active = *current == tab;
        let text_colour = if active {
            theme.accent.c()
        } else {
            theme.text_dim.c()
        };
        let label = ui.painter().layout_no_wrap(
            tab.label_in(locale).to_owned(),
            fonts::heading(13.0),
            text_colour,
        );
        let count = ui.painter().layout_no_wrap(
            counts.get(i).copied().unwrap_or(0).to_string(),
            fonts::mono(10.5),
            if active {
                theme.accent_highlight.c()
            } else {
                theme.text_dim.c().gamma_multiply(0.8)
            },
        );
        let pad_x = 12.0;
        let gap = 5.0;
        let text_size = label.size();
        let count_size = count.size();
        let w = pad_x * 2.0 + text_size.x + gap + count_size.x;
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let cr = CornerRadius::same(6);
        if active {
            ui.painter()
                .rect_filled(rect, cr, theme.accent.with_alpha(14));
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, cr, theme.text.with_alpha(8));
        }
        ui.painter().galley(
            pos2(rect.left() + pad_x, rect.center().y - text_size.y / 2.0),
            label,
            Color32::PLACEHOLDER,
        );
        ui.painter().galley(
            pos2(
                rect.left() + pad_x + text_size.x + gap,
                rect.center().y - count_size.y / 2.0,
            ),
            count,
            Color32::PLACEHOLDER,
        );
        if active {
            let y = rect.bottom() - 2.0;
            ui.painter().line_segment(
                [pos2(rect.left() + pad_x, y), pos2(rect.right() - pad_x, y)],
                Stroke::new(2.0, theme.accent.c()),
            );
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                cr,
                Stroke::new(1.5, theme.accent_highlight.c()),
                egui::StrokeKind::Inside,
            );
        }
        if resp.clicked() && !active {
            *current = tab;
        }
    }
}

fn queue_selected_button(ui: &mut Ui, theme: &Theme, enabled: bool, label: &str) -> bool {
    let colour = if enabled {
        theme.accent_highlight.c()
    } else {
        theme.text_dim.c().gamma_multiply(0.7)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::heading(13.0), colour);
    let size = galley.size() + vec2(30.0, 18.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let cr = CornerRadius::same(8);
    let fill = if !enabled {
        theme.text.with_alpha(8)
    } else if resp.is_pointer_button_down_on() {
        theme.accent.with_alpha(44)
    } else if resp.hovered() {
        theme.accent.with_alpha(28)
    } else {
        theme.accent.with_alpha(16)
    };
    ui.painter().rect_filled(rect, cr, fill);
    ui.painter().rect_stroke(
        rect,
        cr,
        Stroke::new(
            1.0,
            if enabled {
                theme.accent.with_alpha(140)
            } else {
                theme.border.c()
            },
        ),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, colour);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(1.5),
            cr,
            Stroke::new(1.5, theme.accent_highlight.c()),
            egui::StrokeKind::Outside,
        );
    }
    enabled && resp.clicked()
}

fn view_toggle(ui: &mut Ui, theme: &Theme, grid: &mut bool) -> bool {
    let mut clicked: Option<bool> = None;
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for is_grid in [false, true] {
            let active = *grid == is_grid;
            let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let cr = CornerRadius::same(6);
            if active {
                ui.painter()
                    .rect_filled(rect, cr, theme.accent.with_alpha(20));
                ui.painter().rect_stroke(
                    rect,
                    cr,
                    Stroke::new(1.0, theme.accent.with_alpha(150)),
                    egui::StrokeKind::Inside,
                );
            } else if resp.hovered() {
                ui.painter().rect_filled(rect, cr, theme.text.with_alpha(8));
            }
            let col = if active {
                theme.accent.c()
            } else {
                theme.text_dim.c()
            };
            let c = rect.center();
            if is_grid {
                for (dx, dy) in [(-4.5f32, -4.5f32), (2.5, -4.5), (-4.5, 2.5), (2.5, 2.5)] {
                    let cell = Rect::from_min_size(pos2(c.x + dx, c.y + dy), vec2(5.0, 5.0));
                    ui.painter().rect_filled(cell, CornerRadius::same(0), col);
                }
            } else {
                for i in 0..3 {
                    let y = c.y - 4.0 + i as f32 * 4.0;
                    ui.painter().line_segment(
                        [pos2(c.x - 5.0, y), pos2(c.x + 5.0, y)],
                        Stroke::new(1.6, col),
                    );
                }
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(
                    rect,
                    cr,
                    Stroke::new(1.5, theme.accent_highlight.c()),
                    egui::StrokeKind::Inside,
                );
            }
            if resp.clicked() && !active {
                clicked = Some(is_grid);
            }
        }
    });
    if let Some(g) = clicked {
        *grid = g;
        true
    } else {
        false
    }
}

/// Row indices whose fixed-pitch rects intersect `clip`, given the block's
/// top edge. Used to skip off-screen rows without laying out or painting them.
fn visible_row_range(clip: Rect, top: f32, pitch: f32, count: usize) -> std::ops::Range<usize> {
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

fn draw_list(
    ui: &mut Ui,
    theme: &Theme,
    board_theme: &Theme,
    state: &mut CatalogUi,
    actions: &mut Actions,
) {
    let _span = tracing::trace_span!("catalog_list").entered();
    let CatalogUi {
        rows,
        replays,
        replay_pending,
        replay_requests,
        pieces,
        favourites,
        selected,
        visible,
        ..
    } = state;
    let width = ui.available_width();
    let pitch = ROW_H + 4.0 + 12.0;
    let total_h = visible.len() as f32 * pitch;
    let (_, block) = ui.allocate_space(vec2(width, total_h));
    let range = visible_row_range(ui.clip_rect(), block.top(), pitch, visible.len());
    for pos in range {
        let Some(&idx) = visible.get(pos) else {
            continue;
        };
        let Some(row) = rows.get(idx) else { continue };
        let rect = Rect::from_min_size(
            pos2(block.left(), block.top() + pos as f32 * pitch),
            vec2(width, ROW_H),
        );
        let bg_resp = ui.interact(
            rect,
            ui.scope_id().with(("catalog-row-bg", row.id)),
            Sense::hover(),
        );
        paint_row_card(ui.painter(), theme, rect, bg_resp.hovered());

        let inner = rect.shrink2(vec2(ROW_PAD_X, ROW_PAD_Y));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("catalog-row", row.id))
                .max_rect(inner)
                .layout(egui::Layout::left_to_right(egui::Align::Min)),
        );
        child.spacing_mut().item_spacing.x = 14.0;

        let (thumb_rect, thumb_resp) =
            child.allocate_exact_size(vec2(THUMB, THUMB), Sense::click());
        let (plies, checkmate, stalemate) = {
            if !replays.contains_key(&row.id) {
                if !replay_pending.contains(&row.id) {
                    replay_requests.push(row.id);
                }
                let start = shakmaty::Board::new();
                board::thumbnail(
                    child.painter(),
                    board_theme,
                    pieces,
                    child.ctx(),
                    &start,
                    thumb_rect,
                    row.player_colour == Some(PieceColour::Black),
                );
                (None, false, false)
            } else {
                let replay = replays.get(&row.id).and_then(|r| r.as_ref());
                let start = shakmaty::Board::new();
                let board = replay.map(|r| &r.board).unwrap_or(&start);
                board::thumbnail(
                    child.painter(),
                    board_theme,
                    pieces,
                    child.ctx(),
                    board,
                    thumb_rect,
                    row.player_colour == Some(PieceColour::Black),
                );
                match replay {
                    Some(r) => (Some(r.plies), r.checkmate, r.stalemate),
                    None => (None, false, false),
                }
            }
        };
        if thumb_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            child.painter().rect_filled(
                thumb_rect,
                CornerRadius::same(4),
                theme.bg.with_alpha(110),
            );
            child.painter().text(
                thumb_rect.center(),
                Align2::CENTER_CENTER,
                "Review",
                fonts::heading(13.0),
                theme.accent_highlight.c(),
            );
        }
        if thumb_resp.clicked() {
            actions.review = Some(row.id);
        }

        let inner_w = inner.width();
        let middle_w = (inner_w - THUMB - BADGE_W - ACTIONS_W - 14.0 * 3.0).max(200.0);

        child.allocate_ui_with_layout(
            vec2(middle_w, THUMB),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(middle_w);
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.horizontal(|ui| {
                    clock_icon(ui, theme.text_dim.c());
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(row.clock_label())
                            .font(fonts::heading(12.5))
                            .color(theme.text.c()),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(row.platform.label().to_uppercase())
                            .font(fonts::heading(9.5))
                            .color(theme.text_dim.c()),
                    );
                    if row.rated {
                        ui.label(
                            RichText::new("· RATED")
                                .font(fonts::heading(9.5))
                                .color(theme.text_dim.c()),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(st) = row.queue_state.as_deref()
                            && st != "done"
                        {
                            let (label, colour) = queue_chip(theme, st);
                            widgets::chip(ui, theme, &label, colour);
                        }
                        if let Some(acc) = row.player_accuracy() {
                            widgets::chip(
                                ui,
                                theme,
                                &format!("{acc:.1}% accuracy"),
                                theme.text_dim.c(),
                            );
                        }
                    });
                });
                ui.add_space(8.0);
                player_line(ui, theme, row, PieceColour::White);
                ui.add_space(5.0);
                player_line(ui, theme, row, PieceColour::Black);
                let used = 20.0 + 8.0 + 22.0 + 5.0 + 22.0;
                ui.add_space((THUMB - used - 19.0).max(0.0));
                ui.horizontal(|ui| {
                    let opening_w = (middle_w - 238.0).max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(opening_w, 19.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            book_icon(ui, theme.text_dim.c());
                            ui.add_space(1.0);
                            trunc_label(ui, &row.opening, fonts::heading(12.0), theme.text.c());
                        },
                    );
                    ui.label(
                        RichText::new("·")
                            .font(fonts::heading(11.0))
                            .color(theme.text_dim.c()),
                    );
                    let moves = match plies {
                        Some(p) => move_count_label(p),
                        None => "no moves".to_string(),
                    };
                    ui.label(
                        RichText::new(moves)
                            .font(fonts::mono(11.0))
                            .color(theme.text_dim.c()),
                    );
                    if let Some(term) = termination_text(row, checkmate, stalemate) {
                        ui.label(
                            RichText::new("·")
                                .font(fonts::heading(11.0))
                                .color(theme.text_dim.c()),
                        );
                        ui.label(
                            RichText::new(term)
                                .font(fonts::heading(11.5))
                                .color(theme.text_dim.c()),
                        );
                    }
                });
            },
        );

        let (badge_col, _) = child.allocate_exact_size(vec2(BADGE_W, THUMB), Sense::hover());
        let badge_rect = Rect::from_center_size(
            pos2(badge_col.center().x, badge_col.center().y - 9.0),
            vec2(70.0, 42.0),
        );
        paint_result_badge(child.painter(), theme, badge_rect, row);
        let res = row.player_result();
        if res != PlayerResult::Unknown {
            child.painter().text(
                pos2(badge_col.center().x, badge_col.center().y + 24.0),
                Align2::CENTER_CENTER,
                res.label().to_uppercase(),
                fonts::heading(9.5),
                outcome_colour(theme, res),
            );
        }

        child.allocate_ui_with_layout(
            vec2(ACTIONS_W, THUMB),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(ACTIONS_W);
                ui.spacing_mut().item_spacing.y = 0.0;
                if review_button(ui, theme) {
                    actions.review = Some(row.id);
                }
                ui.add_space(9.0);
                ui.horizontal(|ui| {
                    if heart_toggle(ui, theme, favourites.contains(&row.id)) {
                        actions.toggle_fav = Some(row.id);
                    }
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format_date(row.played_at.unwrap_or(row.imported_at)))
                            .font(fonts::mono(11.0))
                            .color(theme.text_dim.c()),
                    );
                });
                ui.add_space(8.0);
                if check_row(ui, theme, selected.contains(&row.id), "Select") {
                    actions.toggle_sel = Some(row.id);
                }
            },
        );
    }
}

fn draw_grid(
    ui: &mut Ui,
    theme: &Theme,
    board_theme: &Theme,
    state: &mut CatalogUi,
    actions: &mut Actions,
) {
    let _span = tracing::trace_span!("catalog_grid").entered();
    let CatalogUi {
        rows,
        replays,
        replay_pending,
        replay_requests,
        pieces,
        favourites,
        selected,
        visible,
        ..
    } = state;
    let avail = ui.available_width();
    let cols = (((avail + GRID_GAP) / (GRID_MIN_W + GRID_GAP)).floor() as usize).clamp(1, 4);
    let card_w = ((avail - GRID_GAP * (cols as f32 - 1.0)) / cols as f32)
        .floor()
        .max(240.0);
    let pitch = GRID_CARD_H + 4.0;
    let row_count = visible.len().div_ceil(cols);
    let (_, block) = ui.allocate_space(vec2(avail, row_count as f32 * pitch));
    let range = visible_row_range(ui.clip_rect(), block.top(), pitch, row_count);

    for row_i in range {
        let start = row_i * cols;
        let end = (start + cols).min(visible.len());
        let chunk = &visible[start..end];
        let row_rect = Rect::from_min_size(
            pos2(block.left(), block.top() + row_i as f32 * pitch),
            vec2(avail, GRID_CARD_H),
        );
        for (slot, &idx) in chunk.iter().enumerate() {
            let Some(row) = rows.get(idx) else { continue };
            let rect = Rect::from_min_size(
                pos2(
                    row_rect.left() + slot as f32 * (card_w + GRID_GAP),
                    row_rect.top(),
                ),
                vec2(card_w, GRID_CARD_H),
            );
            let card_resp = ui.interact(
                rect,
                ui.scope_id().with(("catalog-grid", row.id)),
                Sense::hover(),
            );
            paint_row_card(ui.painter(), theme, rect, card_resp.hovered());

            let inner = rect.shrink2(vec2(14.0, 13.0));
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("catalog-grid-card", row.id))
                    .max_rect(inner)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.spacing_mut().item_spacing.y = 6.0;
            let card_inner_w = child.available_width();

            let mut meta = (None, false, false);
            child.allocate_ui_with_layout(
                vec2(card_inner_w, GRID_THUMB),
                egui::Layout::left_to_right(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let (thumb_rect, thumb_resp) =
                        ui.allocate_exact_size(vec2(GRID_THUMB, GRID_THUMB), Sense::click());
                    meta = {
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
                                row.player_colour == Some(PieceColour::Black),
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
                                row.player_colour == Some(PieceColour::Black),
                            );
                            match replay {
                                Some(r) => (Some(r.plies), r.checkmate, r.stalemate),
                                None => (None, false, false),
                            }
                        }
                    };
                    if thumb_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(
                            thumb_rect,
                            CornerRadius::same(4),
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
                        actions.review = Some(row.id);
                    }
                    let side_w = ui.available_width();
                    ui.allocate_ui_with_layout(
                        vec2(side_w, GRID_THUMB),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(side_w);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.horizontal(|ui| {
                                clock_icon(ui, theme.text_dim.c());
                                ui.add_space(2.0);
                                trunc_label(
                                    ui,
                                    &row.clock_label(),
                                    fonts::heading(12.0),
                                    theme.text.c(),
                                );
                            });
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(row.platform.label().to_uppercase())
                                        .font(fonts::heading(9.5))
                                        .color(theme.text_dim.c()),
                                );
                                if row.rated {
                                    ui.label(
                                        RichText::new("· RATED")
                                            .font(fonts::heading(9.5))
                                            .color(theme.text_dim.c()),
                                    );
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format_date(
                                                row.played_at.unwrap_or(row.imported_at),
                                            ))
                                            .font(fonts::mono(10.0))
                                            .color(theme.text_dim.c()),
                                        );
                                    },
                                );
                            });
                            ui.add_space(9.0);
                            ui.horizontal(|ui| {
                                let (badge_rect, _) =
                                    ui.allocate_exact_size(vec2(70.0, 36.0), Sense::hover());
                                paint_result_badge(ui.painter(), theme, badge_rect, row);
                                let res = row.player_result();
                                if res != PlayerResult::Unknown {
                                    ui.label(
                                        RichText::new(res.label().to_uppercase())
                                            .font(fonts::heading(10.0))
                                            .color(outcome_colour(theme, res)),
                                    );
                                }
                            });
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                if let Some(acc) = row.player_accuracy() {
                                    widgets::chip(
                                        ui,
                                        theme,
                                        &format!("{acc:.1}%"),
                                        theme.text_dim.c(),
                                    );
                                }
                                if let Some(st) = row.queue_state.as_deref()
                                    && st != "done"
                                {
                                    let (label, colour) = queue_chip(theme, st);
                                    widgets::chip(ui, theme, &label, colour);
                                }
                            });
                        },
                    );
                },
            );

            let (plies, checkmate, stalemate) = meta;
            player_line(&mut child, theme, row, PieceColour::White);
            player_line(&mut child, theme, row, PieceColour::Black);
            child.horizontal(|ui| {
                book_icon(ui, theme.text_dim.c());
                ui.add_space(1.0);
                trunc_label(ui, &row.opening, fonts::heading(12.0), theme.text.c());
            });
            child.horizontal(|ui| {
                let moves = match plies {
                    Some(p) => move_count_label(p),
                    None => "no moves".to_string(),
                };
                ui.label(
                    RichText::new(moves)
                        .font(fonts::mono(11.0))
                        .color(theme.text_dim.c()),
                );
                if let Some(term) = termination_text(row, checkmate, stalemate) {
                    ui.label(
                        RichText::new("·")
                            .font(fonts::heading(11.0))
                            .color(theme.text_dim.c()),
                    );
                    trunc_label(ui, &term, fonts::heading(11.5), theme.text_dim.c());
                }
            });
            child.horizontal(|ui| {
                if heart_toggle(ui, theme, favourites.contains(&row.id)) {
                    actions.toggle_fav = Some(row.id);
                }
                ui.add_space(2.0);
                if check_row(ui, theme, selected.contains(&row.id), "Select") {
                    actions.toggle_sel = Some(row.id);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if review_button(ui, theme) {
                        actions.review = Some(row.id);
                    }
                });
            });
        }
        ui.add_space(GRID_GAP);
    }
}

fn paint_row_card(painter: &egui::Painter, theme: &Theme, rect: Rect, hovered: bool) {
    let radius = theme.radius.clamp(0.0, 8.0) as u8;
    let cr = CornerRadius::same(radius);
    painter.rect_filled(rect, cr, widgets::panel_fill(theme));
    if hovered {
        painter.rect_filled(rect, cr, theme.accent.with_alpha(10));
    }
    painter.rect_stroke(
        rect,
        cr,
        Stroke::new(
            1.0,
            if hovered {
                theme.accent.with_alpha(110)
            } else {
                theme.border.c()
            },
        ),
        egui::StrokeKind::Inside,
    );
    let y = rect.top() + 0.5;
    painter.line_segment(
        [pos2(rect.left() + radius as f32, y), rect.center_top()],
        Stroke::new(1.0, theme.text.with_alpha(30)),
    );
    painter.line_segment(
        [rect.center_top(), pos2(rect.right() - radius as f32, y)],
        Stroke::new(1.0, theme.text.with_alpha(8)),
    );
}

fn player_line(ui: &mut Ui, theme: &Theme, row: &CatalogRow, colour: PieceColour) {
    let (name, elo, diff) = match colour {
        PieceColour::White => (&row.white, row.white_elo, row.white_rating_diff),
        PieceColour::Black => (&row.black, row.black_elo, row.black_rating_diff),
    };
    let is_player = row.player_colour == Some(colour);
    ui.horizontal(|ui| {
        let (sq, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
        let fill = match colour {
            PieceColour::White => theme.board_light.c(),
            PieceColour::Black => theme.surface.c(),
        };
        ui.painter().rect_filled(sq, CornerRadius::same(2), fill);
        ui.painter().rect_stroke(
            sq,
            CornerRadius::same(2),
            Stroke::new(1.0, theme.border.c()),
            egui::StrokeKind::Inside,
        );

        let (avatar, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
        ui.painter()
            .circle_filled(avatar.center(), 11.0, theme.text.with_alpha(16));
        ui.painter().circle_stroke(
            avatar.center(),
            11.0,
            Stroke::new(1.0, theme.border.c()),
        );
        let initial: String = name
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_else(|| "?".into());
        ui.painter().text(
            avatar.center(),
            Align2::CENTER_CENTER,
            initial,
            fonts::heading(10.5),
            theme.text.c(),
        );

        trunc_label(ui, name, fonts::heading(13.5), theme.text.c());
        if let Some(elo) = elo {
            ui.label(
                RichText::new(format!("({elo})"))
                    .font(fonts::mono(11.5))
                    .color(theme.text_dim.c()),
            );
        }
        if is_player {
            let res = row.result_for(colour);
            if res != PlayerResult::Unknown {
                ui.label(
                    RichText::new(res.label())
                        .font(fonts::heading(10.5))
                        .color(outcome_colour(theme, res)),
                );
            }
        }
        if let Some(d) = diff {
            let colour = if d == 0 {
                theme.text_dim.c()
            } else {
                theme.text.c()
            };
            ui.label(
                RichText::new(format!("{d:+}"))
                    .font(fonts::mono(11.0))
                    .color(colour),
            );
        }
    });
}

/// A single-line label that ellipsises instead of wrapping or overflowing.
fn trunc_label(ui: &mut Ui, text: &str, font: FontId, colour: Color32) {
    ui.add(egui::Label::new(RichText::new(text).font(font).color(colour)).truncate());
}

fn outcome_colour(theme: &Theme, result: PlayerResult) -> Color32 {
    match result {
        PlayerResult::Win => theme.good.c(),
        PlayerResult::Loss => theme.bad.c(),
        PlayerResult::Draw => theme.accent.c(),
        PlayerResult::Unknown => theme.text_dim.c(),
    }
}

fn result_text(result: &str) -> &str {
    match result {
        "1-0" | "0-1" | "1/2-1/2" | "*" => result,
        "" => "*",
        other => other,
    }
}

fn paint_result_badge(painter: &egui::Painter, theme: &Theme, rect: Rect, row: &CatalogRow) {
    let colour = outcome_colour(theme, row.player_result());
    let cr = CornerRadius::same(8);
    painter.rect_filled(rect, cr, colour.gamma_multiply(0.16));
    painter.rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, colour.gamma_multiply(0.5)),
        egui::StrokeKind::Inside,
    );
    let text = result_text(&row.result);
    let shown = if text == "*" { "-" } else { text };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        shown,
        fonts::mono(14.0),
        colour,
    );
}

fn termination_text(row: &CatalogRow, checkmate: bool, stalemate: bool) -> Option<String> {
    if let Some(t) = row.termination.as_deref() {
        return Some(t.to_string());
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

fn queue_chip(theme: &Theme, state: &str) -> (String, Color32) {
    match state {
        "pending" => ("queued".into(), theme.text_dim.c()),
        "running" => ("reviewing".into(), theme.text_dim.c()),
        "done" => ("reviewed".into(), theme.text_dim.c()),
        "failed" => ("review failed".into(), theme.bad.c()),
        "skipped" => ("skipped".into(), theme.text_dim.c()),
        other => (other.to_string(), theme.text_dim.c()),
    }
}

fn clock_icon(ui: &mut Ui, colour: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
    let c = rect.center();
    let p = ui.painter();
    p.circle_stroke(c, 5.2, Stroke::new(1.3, colour));
    p.line_segment([c, pos2(c.x, c.y - 2.9)], Stroke::new(1.3, colour));
    p.line_segment([c, pos2(c.x + 2.1, c.y + 1.0)], Stroke::new(1.3, colour));
}

fn book_icon(ui: &mut Ui, colour: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
    let p = ui.painter();
    let r = rect.shrink(1.0);
    let mid = r.center().x;
    let hinge = r.top() + r.height() * 0.16;
    let bottom = r.bottom();
    let left = vec![
        pos2(r.left(), r.top() + 1.0),
        pos2(mid - 0.8, hinge),
        pos2(mid - 0.8, bottom),
        pos2(r.left(), bottom - 1.5),
    ];
    let right = vec![
        pos2(mid + 0.8, hinge),
        pos2(r.right(), r.top() + 1.0),
        pos2(r.right(), bottom - 1.5),
        pos2(mid + 0.8, bottom),
    ];
    p.add(egui::Shape::convex_polygon(
        left,
        colour.gamma_multiply(0.82),
        Stroke::NONE,
    ));
    p.add(egui::Shape::convex_polygon(right, colour, Stroke::NONE));
}

fn review_button(ui: &mut Ui, theme: &Theme) -> bool {
    let w = 112.0f32.min(ui.available_width());
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let cr = CornerRadius::same(8);
    let fill = if resp.is_pointer_button_down_on() {
        theme.accent.with_alpha(44)
    } else if resp.hovered() {
        theme.accent.with_alpha(28)
    } else {
        theme.accent.with_alpha(14)
    };
    ui.painter().rect_filled(rect, cr, fill);
    ui.painter().rect_stroke(
        rect,
        cr,
        Stroke::new(
            1.0,
            theme
                .accent
                .with_alpha(if resp.hovered() { 200 } else { 120 }),
        ),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "Review",
        fonts::heading(13.0),
        theme.accent_highlight.c(),
    );
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(1.5),
            cr,
            Stroke::new(1.5, theme.accent_highlight.c()),
            egui::StrokeKind::Outside,
        );
    }
    resp.clicked()
}

fn heart_toggle(ui: &mut Ui, theme: &Theme, filled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let colour = if filled {
        theme.bad.c()
    } else if resp.hovered() {
        theme.text.c()
    } else {
        theme.text_dim.c()
    };
    paint_heart(ui.painter(), rect.center(), 8.0, colour, filled);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.5, theme.accent_highlight.c()),
            egui::StrokeKind::Inside,
        );
    }
    resp.clicked()
}

fn paint_heart(painter: &egui::Painter, center: Pos2, r: f32, colour: Color32, filled: bool) {
    let left = pos2(center.x - r * 0.45, center.y - r * 0.20);
    let right = pos2(center.x + r * 0.45, center.y - r * 0.20);
    let lobe = r * 0.55;
    let tip = pos2(center.x, center.y + r * 0.95);
    if filled {
        painter.circle_filled(left, lobe, colour);
        painter.circle_filled(right, lobe, colour);
        painter.add(egui::Shape::convex_polygon(
            vec![
                pos2(center.x, center.y - r * 0.42),
                pos2(center.x + r * 0.72, center.y + r * 0.05),
                tip,
                pos2(center.x - r * 0.72, center.y + r * 0.05),
            ],
            colour,
            Stroke::NONE,
        ));
    } else {
        // The classic heart curve as a closed outline: two lobes meeting at a
        // notch on top and a point at the bottom, without overlapping strokes.
        let s = r / 16.0;
        let points: Vec<Pos2> = (0..44)
            .map(|i| {
                let t = i as f32 / 44.0 * std::f32::consts::TAU;
                let x = 16.0 * t.sin().powi(3);
                let y = 13.0 * t.cos()
                    - 5.0 * (2.0 * t).cos()
                    - 2.0 * (3.0 * t).cos()
                    - (4.0 * t).cos();
                pos2(center.x + x * s, center.y - (y + 2.5) * s)
            })
            .collect();
        painter.add(egui::Shape::closed_line(points, Stroke::new(1.4, colour)));
    }
}

fn check_row(ui: &mut Ui, theme: &Theme, checked: bool, label: &str) -> bool {
    let font: FontId = fonts::heading(11.5);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), theme.text_dim.c())
        .size()
        .x;
    let w = 18.0 + 7.0 + text_w;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let box_rect =
        Rect::from_center_size(pos2(rect.left() + 8.0, rect.center().y), vec2(16.0, 16.0));
    let cr = CornerRadius::same(4);
    if checked {
        ui.painter().rect_filled(box_rect, cr, theme.accent.c());
        let c = box_rect.center();
        let ink = theme.on_accent();
        ui.painter().line_segment(
            [pos2(c.x - 3.8, c.y + 0.2), pos2(c.x - 1.2, c.y + 2.8)],
            Stroke::new(2.0, ink),
        );
        ui.painter().line_segment(
            [pos2(c.x - 1.2, c.y + 2.8), pos2(c.x + 4.0, c.y - 2.8)],
            Stroke::new(2.0, ink),
        );
    } else {
        ui.painter()
            .rect_filled(box_rect, cr, theme.bg.c().gamma_multiply(1.5));
        ui.painter().rect_stroke(
            box_rect,
            cr,
            Stroke::new(
                1.0,
                if resp.hovered() {
                    theme.accent.c()
                } else {
                    theme.text_dim.c().gamma_multiply(0.75)
                },
            ),
            egui::StrokeKind::Inside,
        );
    }
    let colour = if checked || resp.hovered() {
        theme.text.c()
    } else {
        theme.text_dim.c()
    };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, colour);
    ui.painter().galley(
        pos2(
            box_rect.right() + 7.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        colour,
    );
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.5, theme.accent_highlight.c()),
            egui::StrokeKind::Inside,
        );
    }
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::TimeClass;
    use shakmaty::Color;

    fn test_row(id: i64, class: Option<TimeClass>, day: i64, opening: &str) -> CatalogRow {
        CatalogRow {
            id,
            platform: Platform::ChessCom,
            url: format!("https://example.test/{id}"),
            white: format!("White{id}"),
            black: format!("Black{id}"),
            white_elo: Some(1500),
            black_elo: Some(1500),
            result: "1-0".into(),
            time_control: Some("600".into()),
            time_class: class,
            player_colour: Some(Color::White),
            rated: true,
            eco: Some("B22".into()),
            opening: opening.into(),
            played_at: Some(day),
            imported_at: day,
            account_username: Some("me".into()),
            accuracy_white: None,
            accuracy_black: None,
            queue_state: None,
            termination: None,
            white_rating_diff: None,
            black_rating_diff: None,
        }
    }

    #[test]
    fn catalog_view_cache_rebuilds_only_when_filters_change() {
        let mut state = CatalogUi {
            rows: vec![
                test_row(1, Some(TimeClass::Blitz), 100, "Sicilian Defense"),
                test_row(2, Some(TimeClass::Rapid), 200, "Caro-Kann Defense"),
            ],
            ..CatalogUi::default()
        };
        state.refresh_view();
        assert_eq!(state.visible, vec![1, 0]);
        assert_eq!(state.counts[0], 2);
        let rapid_idx = CatalogTab::ALL
            .iter()
            .position(|&t| t == CatalogTab::Rapid)
            .unwrap();
        assert_eq!(state.counts[rapid_idx], 1);
        let key_after_first = state.view_key.take().unwrap();
        state.refresh_view();
        assert_eq!(state.view_key.as_ref().unwrap(), &key_after_first);

        state.tab = CatalogTab::Rapid;
        state.refresh_view();
        assert_eq!(state.visible, vec![1]);
        state.search = "sicilian".into();
        state.refresh_view();
        assert!(state.visible.is_empty());
        state.search.clear();
        state.favourites.insert(2);
        state.refresh_view();
        state.tab = CatalogTab::Favourites;
        state.refresh_view();
        assert_eq!(state.visible, vec![1]);

        // Reloading rows bumps the revision and rebuilds the view.
        state.rows_rev += 1;
        state
            .rows
            .push(test_row(3, Some(TimeClass::Rapid), 300, "Italian Game"));
        state.favourites.insert(3);
        state.refresh_view();
        assert_eq!(state.visible.len(), 2);
    }

    #[test]
    fn visible_row_range_skips_offscreen_rows() {
        let clip = Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0));
        let range = visible_row_range(clip, 0.0, 192.0, 5000);
        assert_eq!(range, 0..6);
        let scrolled = visible_row_range(clip, -10_000.0, 192.0, 5000);
        assert!(scrolled.start >= 52 && scrolled.end <= 58, "{scrolled:?}");
        assert!(scrolled.len() <= 7);
        // Past the end there is nothing to paint.
        assert_eq!(visible_row_range(clip, -2_000_000.0, 192.0, 5000), 0..0);
        // A clip above the block yields an empty range.
        assert_eq!(visible_row_range(clip, 2000.0, 192.0, 5000), 0..0);
        assert_eq!(visible_row_range(clip, 0.0, 192.0, 0), 0..0);
    }
}
