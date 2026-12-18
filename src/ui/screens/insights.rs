//! Screen 6: Insights, weakness report, repertoire and mistake practice.
//!
//! Every figure on this screen comes from the stored games and reviews
//! through [`crate::data::analytics`]. Charts are flat egui painter drawings
//! paired with text summaries and tables, so no value is only visible as a
//! shape. A weakness source button opens the stored game at that exact ply in
//! Game Review.

use std::time::{SystemTime, UNIX_EPOCH};

use egui::{
    Align2, Color32, CornerRadius, FontId, Key, Modifiers, RichText, Sense, Stroke, Ui, pos2, vec2,
};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::data::analytics::{
    AnalyticsData, ColourStats, GamePhase, InsightsSnapshot, MistakePracticeRequest, OutcomeCounts,
    PlatformFilter, RepertoireLine, WeaknessBucket,
};
use crate::data::format_date;
use crate::data::puzzles::ThemeStats;
use crate::jobs::Job;
use crate::learn::pathway::PlayerProfileSnapshot;
use crate::theme::Theme;
use crate::ui::screens::game_review::ReviewScreen;
use crate::ui::widgets::{self, ButtonKind};

/// Preset ranges offered above the dashboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RangePreset {
    #[default]
    All,
    Days30,
    Days90,
    Year,
    Custom,
}

impl RangePreset {
    pub const ALL: [RangePreset; 5] = [
        RangePreset::All,
        RangePreset::Days30,
        RangePreset::Days90,
        RangePreset::Year,
        RangePreset::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RangePreset::All => "All time",
            RangePreset::Days30 => "Last 30 days",
            RangePreset::Days90 => "Last 90 days",
            RangePreset::Year => "Last year",
            RangePreset::Custom => "Custom",
        }
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Resolve a preset or custom range. Custom bounds are inclusive whole days.
pub fn range_for(
    preset: RangePreset,
    custom_from: &str,
    custom_to: &str,
    now: i64,
) -> Result<crate::data::analytics::DateRange, String> {
    use crate::data::analytics::DateRange;
    let today = now.div_euclid(86_400) * 86_400;
    let days = match preset {
        RangePreset::All => return Ok(DateRange::all()),
        RangePreset::Days30 => 30,
        RangePreset::Days90 => 90,
        RangePreset::Year => 365,
        RangePreset::Custom => {
            let from = parse_bound(custom_from, false)?;
            let to = parse_bound(custom_to, true)?;
            if let (Some(from), Some(to)) = (from, to)
                && from > to
            {
                return Err("The from date is after the to date.".into());
            }
            return Ok(DateRange::new(from, to));
        }
    };
    Ok(DateRange::new(Some(today - (days - 1) * 86_400), None))
}

fn parse_bound(text: &str, end_of_day: bool) -> Result<Option<i64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let midnight =
        crate::data::parse_date(text).ok_or_else(|| "Use dates in YYYY-MM-DD form.".to_string())?;
    Ok(Some(if end_of_day {
        midnight + 86_399
    } else {
        midnight
    }))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SnapshotKey {
    profile_id: i64,
    filter: PlatformFilter,
    range: crate::data::analytics::DateRange,
}

/// Screen state kept across navigation. Filters and the repertoire side stay
/// as the player left them; loaded rows are replaced when the profile changes
/// or the database moves.
pub struct InsightsUi {
    pub filter: PlatformFilter,
    pub preset: RangePreset,
    pub custom_from: String,
    pub custom_to: String,
    pub range_error: Option<String>,
    pub repertoire_white: bool,
    pub snapshot: Option<InsightsSnapshot>,
    snapshot_key: Option<SnapshotKey>,
    pub data: Option<AnalyticsData>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
    job: Option<Job<Result<AnalyticsData, String>>>,
    job_rev: u64,
    data_rev: u64,
    // F43/F51: per-theme puzzle accuracy and the stored player profile.
    theme_stats: Vec<ThemeStats>,
    player_profile: Option<PlayerProfileSnapshot>,
    player_recompute_count: i64,
    extra_job: Option<Job<Result<InsightsExtra, String>>>,
    extra_key: Option<(u64, i64)>,
}

struct InsightsExtra {
    theme_stats: Vec<ThemeStats>,
    player_profile: Option<PlayerProfileSnapshot>,
    player_recompute_count: i64,
}

impl Default for InsightsUi {
    fn default() -> Self {
        Self {
            filter: PlatformFilter::Combined,
            preset: RangePreset::All,
            custom_from: String::new(),
            custom_to: String::new(),
            range_error: None,
            repertoire_white: true,
            snapshot: None,
            snapshot_key: None,
            data: None,
            loaded: false,
            loading: false,
            error: None,
            job: None,
            job_rev: 0,
            data_rev: 0,
            theme_stats: Vec::new(),
            player_profile: None,
            player_recompute_count: 0,
            extra_job: None,
            extra_key: None,
        }
    }
}

impl InsightsUi {
    /// Pump the background read once. Safe to call every frame.
    pub fn poll_io(&mut self) {
        let Some(job) = self.job.as_mut() else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        self.job = None;
        self.loading = false;
        match result {
            Ok(data) => {
                self.data_rev = self.job_rev;
                self.data = Some(data);
                self.loaded = true;
                self.error = None;
                self.snapshot = None;
                self.snapshot_key = None;
            }
            Err(e) => {
                self.loaded = false;
                self.snapshot = None;
                self.snapshot_key = None;
                self.error = Some(e);
            }
        }
    }

    /// Start the first load, or a reload when stored data has changed.
    pub fn ensure_loaded(&mut self, app: &mut App) {
        if self.job.is_some() || self.error.is_some() {
            return;
        }
        let rev = crate::data::mutation_generation();
        if self.data.is_some() && self.data_rev == rev {
            return;
        }
        self.start_load(app);
    }

    fn start_load(&mut self, app: &mut App) {
        if self.job.is_some() {
            return;
        }
        let profile = app.active_profile;
        let rev = crate::data::mutation_generation();
        let job = app.db_job(move |db| {
            db.load_analytics(profile)
                .map_err(|e| format!("Could not read stored games and reviews: {e}"))
        });
        self.job = Some(job);
        self.job_rev = rev;
        self.loading = true;
        self.error = None;
    }

    /// Clear a failed load so the retry action can start a fresh read.
    pub fn retry(&mut self) {
        self.error = None;
        self.data = None;
        self.loaded = false;
        self.snapshot = None;
        self.snapshot_key = None;
        self.extra_key = None;
    }

    /// Load per-theme puzzle accuracy and the stored player profile on a
    /// worker whenever stored data or the profile changes.
    pub fn ensure_extra(&mut self, app: &mut App) {
        if self.extra_job.is_some() {
            return;
        }
        let rev = crate::data::mutation_generation();
        let key = (rev, app.active_profile);
        if self.extra_key == Some(key) {
            return;
        }
        self.extra_key = Some(key);
        let profile = app.active_profile;
        let job = app.db_job(move |db| {
            let theme_stats = db
                .puzzle_theme_stats(profile)
                .map_err(|e| format!("Could not read puzzle theme accuracy: {e}"))?;
            let player_profile = db
                .player_profile_snapshot(profile)
                .map_err(|e| format!("Could not read the player profile: {e}"))?;
            let player_recompute_count = db.player_profile_recompute_count(profile).unwrap_or(0);
            Ok(InsightsExtra {
                theme_stats,
                player_profile,
                player_recompute_count,
            })
        });
        self.extra_job = Some(job);
    }

    pub fn poll_extra(&mut self) {
        let Some(job) = self.extra_job.as_mut() else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        self.extra_job = None;
        if let Ok(extra) = result {
            self.theme_stats = extra.theme_stats;
            self.player_profile = extra.player_profile;
            self.player_recompute_count = extra.player_recompute_count;
        }
    }

    pub fn current_range(&self, now: i64) -> Result<crate::data::analytics::DateRange, String> {
        range_for(self.preset, &self.custom_from, &self.custom_to, now)
    }

    /// Recompute the snapshot when the profile, filter, range or data change.
    pub fn refresh_snapshot(&mut self, now: i64) {
        let range = match self.current_range(now) {
            Ok(range) => range,
            Err(e) => {
                self.range_error = Some(e);
                self.snapshot = None;
                self.snapshot_key = None;
                return;
            }
        };
        self.range_error = None;
        let Some(data) = self.data.as_ref() else {
            self.snapshot = None;
            self.snapshot_key = None;
            return;
        };
        let key = SnapshotKey {
            profile_id: data.profile_id,
            filter: self.filter,
            range,
        };
        if self.snapshot_key.as_ref() != Some(&key) {
            self.snapshot = Some(data.snapshot(self.filter, range));
            self.snapshot_key = Some(key);
        }
    }
}

/// Whether the Practice My Mistakes action can hand a non-empty request over.
fn practice_enabled(request: &MistakePracticeRequest) -> bool {
    !request.is_empty()
}

/// Open a source position in Game Review and go there.
pub(crate) fn open_source(app: &mut App, ctx: &egui::Context, game_id: i64, ply: usize) {
    if app.review.is_none() {
        app.review = Some(ReviewScreen::default());
    }
    if let Some(mut screen) = app.review.take() {
        screen.auto_selected = true;
        screen.open_at(app, game_id, ply);
        app.review = Some(screen);
    }
    app.navigate(Route::GameReview, ctx);
}

/// Hand the capped mistake request to the Puzzles screen.
pub(crate) fn start_mistake_practice(
    app: &mut App,
    ctx: &egui::Context,
    request: MistakePracticeRequest,
) {
    app.mistake_request = Some(request);
    app.navigate(Route::Puzzles, ctx);
}

/// Keyboard actions for Insights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsightsKey {
    ReProfile,
    PracticeMistakes,
    Retry,
}

pub fn handle_shortcut(app: &mut App, key: InsightsKey, ctx: &egui::Context) {
    match key {
        InsightsKey::ReProfile => {
            app.schedule_profile_recompute(true);
            app.toast("Re-profiling your games and pathway.", false);
        }
        InsightsKey::PracticeMistakes => {
            let mut state = std::mem::take(&mut app.insights);
            state.poll_io();
            state.ensure_loaded(app);
            state.poll_io();
            state.poll_extra();
            state.ensure_extra(app);
            state.poll_extra();
            let now = unix_now();
            state.refresh_snapshot(now);
            let request = state
                .snapshot
                .as_ref()
                .map(|snapshot| snapshot.mistake_request.clone())
                .filter(practice_enabled);
            app.insights = state;
            if let Some(request) = request {
                start_mistake_practice(app, ctx, request);
            } else {
                app.toast(
                    "No reviewed problem moves to practise yet. Review a game first.",
                    true,
                );
            }
        }
        InsightsKey::Retry => {
            app.insights.retry();
            ctx.request_repaint();
        }
    }
}

/// Draw the Insights screen.
pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let profile_name = app
        .profiles
        .iter()
        .find(|p| p.id == app.active_profile)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Profile".into());
    let now = unix_now();

    let mut state = std::mem::take(&mut app.insights);
    state.poll_io();
    state.ensure_loaded(app);
    state.poll_io();
    state.poll_extra();
    state.ensure_extra(app);
    state.poll_extra();

    let mut reprofile = false;
    page_header(
        ui,
        &theme,
        "Insights",
        "Statistics, repertoire and weaknesses derived from reviewed games.",
        |ui| {
            widgets::chip(
                ui,
                &theme,
                &format!("Profile: {profile_name}"),
                theme.text_dim.c(),
            );
            if widgets::button(ui, &theme, "Re-profile", ButtonKind::Secondary).clicked() {
                reprofile = true;
            }
        },
    );

    let mut open_review: Option<(i64, usize)> = None;
    let mut practice_request: Option<MistakePracticeRequest> = None;
    let mut retry = false;

    widgets::card(ui, &theme, 16.0, |ui| {
        draw_filters(ui, &theme, &mut state, now);
    });
    ui.add_space(widgets::GAP);

    state.refresh_snapshot(now);

    if let Some(err) = state.error.clone() {
        widgets::card(ui, &theme, 18.0, |ui| {
            widgets::section_label(ui, &theme, "Statistics unavailable");
            ui.add_space(8.0);
            ui.label(
                RichText::new(err)
                    .font(FontId::proportional(12.5))
                    .color(theme.bad.c()),
            );
            ui.add_space(10.0);
            if key_button(ui, &theme, "Retry", ButtonKind::Secondary) {
                retry = true;
            }
        });
    } else if state.data.is_none() {
        widgets::card(ui, &theme, 18.0, |ui| {
            widgets::section_label(ui, &theme, "Loading statistics");
            ui.add_space(8.0);
            ui.label(
                RichText::new("Reading stored games, reviews and ratings for this profile.")
                    .font(FontId::proportional(12.5))
                    .color(theme.text_dim.c()),
            );
        });
    } else if state.range_error.is_some() {
        widgets::card(ui, &theme, 18.0, |ui| {
            ui.label(
                RichText::new("Correct the custom date range to see statistics.")
                    .font(FontId::proportional(12.5))
                    .color(theme.text_dim.c()),
            );
        });
    } else if let Some(snapshot) = state.snapshot.as_ref() {
        if snapshot.games_total == 0 {
            draw_empty_state(ui, &theme, &state);
            ui.add_space(widgets::GAP);
            draw_player_profile_card(
                ui,
                &theme,
                state.player_profile.as_ref(),
                state.player_recompute_count,
            );
            ui.add_space(widgets::GAP);
            draw_puzzle_theme_card(ui, &theme, &state.theme_stats);
        } else {
            let mut side_white = state.repertoire_white;
            draw_practice_card(ui, &theme, snapshot, &mut practice_request);
            ui.add_space(widgets::GAP);
            draw_player_profile_card(
                ui,
                &theme,
                state.player_profile.as_ref(),
                state.player_recompute_count,
            );
            ui.add_space(widgets::GAP);
            draw_overview(ui, &theme, snapshot);
            ui.add_space(widgets::GAP);
            draw_rating_history(ui, &theme, snapshot);
            ui.add_space(widgets::GAP);
            draw_accuracy_trend(ui, &theme, snapshot);
            ui.add_space(widgets::GAP);
            draw_time_controls(ui, &theme, snapshot);
            ui.add_space(widgets::GAP);
            draw_openings(ui, &theme, snapshot);
            ui.add_space(widgets::GAP);
            draw_phase_accuracy(ui, &theme, snapshot);
            ui.add_space(widgets::GAP);
            draw_puzzle_theme_card(ui, &theme, &state.theme_stats);
            ui.add_space(widgets::GAP);
            draw_weakness_report(ui, &theme, snapshot, &mut open_review);
            ui.add_space(widgets::GAP);
            draw_repertoire(ui, &theme, snapshot, &mut side_white, &mut open_review);
            state.repertoire_white = side_white;
        }
    }

    app.insights = state;
    if retry {
        app.insights.retry();
        app.ctx.request_repaint();
    }
    if reprofile {
        app.schedule_profile_recompute(true);
        app.toast("Re-profiling your games and pathway.", false);
    }
    if let Some((game_id, ply)) = open_review {
        open_source(app, ui.ctx(), game_id, ply);
    }
    if let Some(request) = practice_request {
        start_mistake_practice(app, ui.ctx(), request);
    }
}

/// F51 player profile snapshot card: rating band, openings and the stored
/// time-trouble and first-mistake summary.
fn draw_player_profile_card(
    ui: &mut Ui,
    theme: &Theme,
    profile: Option<&PlayerProfileSnapshot>,
    recompute_count: i64,
) {
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Player profile");
        ui.add_space(6.0);
        let Some(profile) = profile else {
            ui.label(
                RichText::new(
                    "No player profile yet. Review a game, then press Re-profile to build your snapshot and pathway.",
                )
                .font(FontId::proportional(12.5))
                .color(theme.text_dim.c()),
            );
            return;
        };
        ui.horizontal_wrapped(|ui| {
            widgets::chip(
                ui,
                theme,
                &format!("Band {}", profile.rating_band),
                theme.accent.c(),
            );
            widgets::chip(
                ui,
                theme,
                &format!("{} reviewed games", profile.reviewed_games),
                theme.text_dim.c(),
            );
            if recompute_count > 0 {
                widgets::chip(
                    ui,
                    theme,
                    &format!("{} rebuilds", recompute_count),
                    theme.text_dim.c(),
                );
            }
        });
        ui.add_space(8.0);
        let theory = profile
            .first_theory_exit
            .clone()
            .unwrap_or_else(|| "No move left theory yet.".into());
        let drop = profile
            .first_big_drop
            .clone()
            .unwrap_or_else(|| "No big evaluation drop recorded yet.".into());
        ui.label(
            RichText::new(format!("First move out of theory: {theory}"))
                .font(FontId::proportional(12.0))
                .color(theme.text.c()),
        );
        ui.label(
            RichText::new(format!("First big evaluation drop: {drop}"))
                .font(FontId::proportional(12.0))
                .color(theme.text.c()),
        );
        let tt = &profile.time_trouble;
        let time_text = if tt.timeout_games == 0 && tt.theme_moves == 0 {
            "No time-trouble moments recorded in reviewed games.".to_string()
        } else {
            format!(
                "Time trouble: {} moves under pressure, {} timeouts in {} games, {} lost, average {:.2} win loss, score {}.",
                tt.theme_moves,
                tt.timeout_games,
                tt.timeout_losses.max(tt.timeout_games),
                tt.timeout_losses,
                tt.average_win_loss,
                tt.score_percent
                    .map(|s| format!("{s:.0}%"))
                    .unwrap_or_else(|| "not recorded".into()),
            )
        };
        ui.label(
            RichText::new(time_text)
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(6.0);
        let mut phases = Vec::new();
        if let Some(a) = profile.accuracy_opening {
            phases.push(format!("opening {a:.1}%"));
        }
        if let Some(a) = profile.accuracy_middlegame {
            phases.push(format!("middlegame {a:.1}%"));
        }
        if let Some(a) = profile.accuracy_endgame {
            phases.push(format!("endgame {a:.1}%"));
        }
        if !phases.is_empty() {
            ui.label(
                RichText::new(format!("Accuracy by phase: {}", phases.join(", ")))
                    .font(fonts::mono(11.0))
                    .color(theme.text_dim.c()),
            );
        }
        if !profile.openings_white.is_empty() || !profile.openings_black.is_empty() {
            ui.add_space(6.0);
            let mut lines = Vec::new();
            for side in [
                ("White", &profile.openings_white),
                ("Black", &profile.openings_black),
            ] {
                for row in side.1 {
                    lines.push(format!(
                        "{} {}: {} games, score {}, accuracy {}, theory exit {}, evaluation drop {}",
                        side.0,
                        row.opening,
                        row.games,
                        row.score_percent
                            .map(|s| format!("{s:.0}%"))
                            .unwrap_or_else(|| "not recorded".into()),
                        row.accuracy
                            .map(|s| format!("{s:.1}%"))
                            .unwrap_or_else(|| "not recorded".into()),
                        row.theory_exit.as_deref().unwrap_or("none"),
                        row.evaluation_fall.as_deref().unwrap_or("none"),
                    ));
                }
            }
            for line in lines.into_iter().take(4) {
                ui.label(
                    RichText::new(line)
                        .font(fonts::mono(10.5))
                        .color(theme.text_dim.c()),
                );
            }
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "The profile rebuilds after each sync and every 10 newly reviewed games. Re-profile rebuilds it now; pinned and skipped pathway steps survive.",
            )
            .font(FontId::proportional(11.0))
            .color(theme.text_dim.c()),
        );
    });
}

/// F43 theme accuracy card shared with the Puzzles screen.
fn draw_puzzle_theme_card(ui: &mut Ui, theme: &Theme, rows: &[ThemeStats]) {
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Puzzle accuracy by theme");
        ui.add_space(6.0);
        if rows.is_empty() {
            ui.label(
                RichText::new(
                    "No puzzle attempts yet. Solve puzzles in Puzzles to build theme accuracy, which feeds weakness scoring.",
                )
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
            );
            return;
        }
        let shown = rows.len().min(16);
        egui::Grid::new("insights-puzzle-theme-table")
            .num_columns(4)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                table_header(ui, theme, "Theme");
                table_header(ui, theme, "Attempts");
                table_header(ui, theme, "Solved");
                table_header(ui, theme, "Accuracy");
                ui.end_row();
                for row in &rows[..shown] {
                    table_cell(ui, theme, &row.theme);
                    table_cell(ui, theme, &row.attempts.to_string());
                    table_cell(ui, theme, &row.solved.to_string());
                    table_cell(ui, theme, &accuracy_label(row.accuracy()));
                    ui.end_row();
                }
            });
        if rows.len() > shown {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "Showing the {} most attempted of {} themes.",
                    shown,
                    rows.len()
                ))
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
            );
        }
    });
}

fn draw_empty_state(ui: &mut Ui, theme: &Theme, state: &InsightsUi) {
    let filtered_out = state.data.as_ref().map(|d| d.games.len()).unwrap_or(0);
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "No games in this filter");
        ui.add_space(8.0);
        let message = if filtered_out == 0 {
            "This profile has no stored games yet. Play a game or import from Accounts & Import to build Insights."
        } else {
            "No games match the selected platform and date range. Widen the date range or choose Combined."
        };
        ui.label(
            RichText::new(message)
                .font(FontId::proportional(12.5))
                .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        widgets::section_label(ui, theme, "Practice my mistakes");
        ui.add_space(6.0);
        widgets::disabled_button(ui, theme, "Practice My Mistakes");
        ui.add_space(6.0);
        ui.label(
            RichText::new("Review a game in Game Review to collect problem moves.")
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
    });
}

fn draw_filters(ui: &mut Ui, theme: &Theme, state: &mut InsightsUi, now: i64) {
    widgets::section_label(ui, theme, "Filters");
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        filter_caption(ui, theme, "Platform");
        for filter in PlatformFilter::ALL {
            let active = state.filter == filter;
            let kind = if active {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            };
            if key_button(ui, theme, filter.label(), kind) {
                state.filter = filter;
            }
        }
    });
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        filter_caption(ui, theme, "Date range");
        for preset in RangePreset::ALL {
            let active = state.preset == preset;
            let kind = if active {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            };
            if key_button(ui, theme, preset.label(), kind) {
                state.preset = preset;
            }
        }
    });
    if state.preset == RangePreset::Custom {
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            filter_caption(ui, theme, "From");
            widgets::text_field_sized(
                ui,
                theme,
                &mut state.custom_from,
                "YYYY-MM-DD",
                false,
                130.0,
            );
            ui.add_space(8.0);
            filter_caption(ui, theme, "To");
            widgets::text_field_sized(ui, theme, &mut state.custom_to, "YYYY-MM-DD", false, 130.0);
        });
    }
    ui.add_space(8.0);
    match state.current_range(now) {
        Ok(range) => {
            ui.label(
                RichText::new(range_summary(range))
                    .font(fonts::mono(11.0))
                    .color(theme.text_dim.c()),
            );
        }
        Err(err) => {
            ui.label(
                RichText::new(err)
                    .font(FontId::proportional(11.5))
                    .color(theme.bad.c()),
            );
        }
    }
}

fn filter_caption(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.label(
        RichText::new(text)
            .font(fonts::heading(11.0))
            .color(theme.text_dim.c()),
    );
    ui.add_space(4.0);
}

fn range_summary(range: crate::data::analytics::DateRange) -> String {
    if range.is_all() {
        return "All recorded dates".into();
    }
    match (range.from, range.to) {
        (None, None) => unreachable!("is_all handled above"),
        (Some(from), None) => format!("From {}", format_date(from)),
        (None, Some(to)) => format!("Through {}", format_date(to)),
        (Some(from), Some(to)) => format!("{} to {}", format_date(from), format_date(to)),
    }
}

fn key_button(ui: &mut Ui, theme: &Theme, label: &str, kind: ButtonKind) -> bool {
    let response = widgets::button(ui, theme, label, kind);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let activated_by_key = if response.has_focus() {
        ui.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Space)
        })
    } else {
        false
    };
    if response.clicked() {
        response.request_focus();
        true
    } else {
        activated_by_key
    }
}

fn compact_stat(ui: &mut Ui, theme: &Theme, label: &str, value: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(label)
                .font(fonts::heading(11.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(8.0);
        ui.label(
            RichText::new(value)
                .font(fonts::mono(13.0))
                .color(theme.text.c()),
        );
    });
}

fn draw_practice_card(
    ui: &mut Ui,
    theme: &Theme,
    snapshot: &InsightsSnapshot,
    practice_request: &mut Option<MistakePracticeRequest>,
) {
    let request = &snapshot.mistake_request;
    let enabled = practice_enabled(request);
    widgets::card(ui, theme, 18.0, |ui| {
        let width = ui.available_width();
        ui.horizontal_top(|ui| {
            let left = (width - 230.0).max(220.0);
            ui.allocate_ui_with_layout(
                vec2(left, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    widgets::section_label(ui, theme, "Practice my mistakes");
                    ui.add_space(6.0);
                    let summary = if enabled {
                        format!(
                            "{} reviewed problem moves from {} games are ready. Ordered by the expected score each move cost.",
                            request.len(),
                            request.source_games()
                        )
                    } else {
                        "No reviewed problem moves match the current filter yet.".into()
                    };
                    ui.label(
                        RichText::new(summary)
                            .font(FontId::proportional(12.5))
                            .color(theme.text.c()),
                    );
                    if enabled {
                        let themes = request.theme_counts();
                        if !themes.is_empty() {
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                for (theme_item, count) in themes {
                                    widgets::chip(
                                        ui,
                                        theme,
                                        &format!("{} {}", theme_item.label(), count),
                                        theme.accent.c(),
                                    );
                                }
                            });
                        } else if request.items.iter().all(|item| item.theme.is_none()) {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(
                                    "Stored reviews have no theme tags; practice still uses the stored problem moves.",
                                )
                                .font(FontId::proportional(11.5))
                                .color(theme.text_dim.c()),
                            );
                        }
                    }
                },
            );
            ui.add_space(16.0);
            ui.vertical(|ui| {
                if enabled {
                    if key_button(ui, theme, "Practice My Mistakes", ButtonKind::Primary) {
                        *practice_request = Some(request.clone());
                    }
                } else {
                    widgets::disabled_button(ui, theme, "Practice My Mistakes");
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Review a game in Game Review to collect problem moves.")
                            .font(FontId::proportional(11.5))
                            .color(theme.text_dim.c()),
                    );
                }
            });
        });
    });
}

fn record_label(outcomes: &OutcomeCounts) -> String {
    let mut text = format!(
        "{}W {}D {}L",
        outcomes.wins, outcomes.draws, outcomes.losses
    );
    if outcomes.unknown > 0 {
        text.push_str(&format!(", {} unattributed", outcomes.unknown));
    }
    text
}

fn score_label(outcomes: &OutcomeCounts) -> String {
    outcomes
        .score_percent()
        .map(|p| format!("{p:.1}%"))
        .unwrap_or_else(|| "not available".into())
}

fn accuracy_label(accuracy: Option<f64>) -> String {
    accuracy
        .map(|a| format!("{a:.1}%"))
        .unwrap_or_else(|| "not available".into())
}

fn combined_accuracy(snapshot: &InsightsSnapshot) -> Option<(f64, u32)> {
    let mut sum = 0.0;
    let mut samples = 0u32;
    for stats in [snapshot.white, snapshot.black] {
        if let Some(avg) = stats.average_accuracy
            && stats.accuracy_sample > 0
        {
            sum += avg * stats.accuracy_sample as f64;
            samples += stats.accuracy_sample;
        }
    }
    if samples == 0 {
        None
    } else {
        Some((sum / samples as f64, samples))
    }
}

fn draw_overview(ui: &mut Ui, theme: &Theme, snapshot: &InsightsSnapshot) {
    widgets::card(ui, theme, 18.0, |ui| {
        let width = ui.available_width();
        let reviewed = snapshot
            .games_total
            .saturating_sub(snapshot.games_without_review);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2((width * 0.36).max(220.0), 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    widgets::section_label(ui, theme, "Games");
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(snapshot.games_total.to_string())
                            .font(fonts::mono(30.0))
                            .color(theme.text.c()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(record_label(&snapshot.outcomes))
                            .font(fonts::mono(12.0))
                            .color(theme.text.c()),
                    );
                    ui.label(
                        RichText::new(format!("Score {}", score_label(&snapshot.outcomes)))
                            .font(FontId::proportional(11.5))
                            .color(theme.text_dim.c()),
                    );
                    ui.add_space(10.0);
                    outcome_bar(ui, theme, &snapshot.outcomes, (width * 0.36).max(200.0));
                },
            );
            ui.add_space(20.0);
            ui.vertical(|ui| {
                compact_stat(ui, theme, "Reviewed", &reviewed.to_string());
                match combined_accuracy(snapshot) {
                    Some((accuracy, samples)) => compact_stat(
                        ui,
                        theme,
                        "Average accuracy",
                        &format!("{accuracy:.1}% over {samples} reviewed games"),
                    ),
                    None => compact_stat(ui, theme, "Average accuracy", "not available"),
                }
                ui.add_space(8.0);
                colour_row(ui, theme, "White", &snapshot.white);
                ui.add_space(6.0);
                colour_row(ui, theme, "Black", &snapshot.black);
                if snapshot.games_without_colour > 0 {
                    ui.add_space(8.0);
                    compact_stat(
                        ui,
                        theme,
                        "Colour unknown",
                        &format!(
                            "{} games have no player colour recorded",
                            snapshot.games_without_colour
                        ),
                    );
                }
            });
        });
    });
}

fn colour_row(ui: &mut Ui, theme: &Theme, label: &str, stats: &ColourStats) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(label)
                .font(fonts::heading(11.0))
                .color(theme.text_dim.c()),
        );
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!(
                "{} games, {}, score {}, accuracy {}",
                stats.outcomes.games(),
                record_label(&stats.outcomes),
                score_label(&stats.outcomes),
                accuracy_label(stats.average_accuracy)
            ))
            .font(fonts::mono(11.5))
            .color(theme.text.c()),
        );
    });
}

fn outcome_bar(ui: &mut Ui, theme: &Theme, outcomes: &OutcomeCounts, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width.max(80.0), 8.0), Sense::hover());
    let cr = CornerRadius::same(2);
    ui.painter()
        .rect_filled(rect, cr, theme.text.with_alpha(14));
    let total = outcomes.games();
    if total == 0 {
        return;
    }
    let segments = [
        (outcomes.wins, theme.good.c()),
        (outcomes.draws, theme.text_dim.c()),
        (outcomes.losses, theme.bad.c()),
        (outcomes.unknown, theme.text.with_alpha(40)),
    ];
    let mut x = rect.left();
    for (count, colour) in segments {
        if count == 0 {
            continue;
        }
        let w = rect.width() * count as f32 / total as f32;
        let seg = egui::Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
        ui.painter().rect_filled(seg, cr, colour);
        x += w;
    }
}

fn series_color(theme: &Theme, index: usize) -> Color32 {
    let palette = [
        theme.accent.c(),
        theme.class[1].c(),
        theme.good.c(),
        theme.class[0].c(),
        theme.warn.c(),
        theme.class[4].c(),
        theme.bad.c(),
        theme.class[5].c(),
    ];
    palette[index % palette.len()]
}

fn legend_swatch(ui: &mut Ui, theme: &Theme, colour: Color32, label: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(12.0, 8.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(2), colour);
        ui.label(
            RichText::new(label)
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
        );
    });
}

fn line_chart(
    ui: &mut Ui,
    theme: &Theme,
    series: &[Vec<(f64, f64)>],
    y_bounds: Option<(f64, f64)>,
    y_label: &str,
    summary: &str,
    y_format: impl Fn(f64) -> String,
) {
    let width = ui.available_width().max(240.0);
    let height = 178.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, summary));
    let plot = egui::Rect::from_min_max(
        pos2(rect.left() + 52.0, rect.top() + 8.0),
        pos2(rect.right() - 10.0, rect.bottom() - 24.0),
    );
    let cr = CornerRadius::same(2);
    ui.painter().rect_filled(plot, cr, theme.surface.c());
    ui.painter().rect_stroke(
        plot,
        cr,
        Stroke::new(1.0, theme.glass_border.c()),
        egui::StrokeKind::Inside,
    );

    let x_min = series
        .iter()
        .flatten()
        .map(|p| p.0)
        .fold(f64::INFINITY, f64::min);
    let x_max = series
        .iter()
        .flatten()
        .map(|p| p.0)
        .fold(f64::NEG_INFINITY, f64::max);
    let (y_min, y_max) = match y_bounds {
        Some((lo, hi)) => (lo, hi),
        None => {
            let lo = series
                .iter()
                .flatten()
                .map(|p| p.1)
                .fold(f64::INFINITY, f64::min);
            let hi = series
                .iter()
                .flatten()
                .map(|p| p.1)
                .fold(f64::NEG_INFINITY, f64::max);
            if !lo.is_finite() || !hi.is_finite() {
                (0.0, 1.0)
            } else if (hi - lo).abs() < f64::EPSILON {
                (lo - 1.0, hi + 1.0)
            } else {
                let pad = (hi - lo) * 0.12;
                (lo - pad, hi + pad)
            }
        }
    };
    let (x_min, x_max) = if !x_min.is_finite() || !x_max.is_finite() {
        (0.0, 1.0)
    } else if (x_max - x_min).abs() < f64::EPSILON {
        (x_min - 86_400.0, x_max + 86_400.0)
    } else {
        (x_min, x_max)
    };
    let y_span = (y_max - y_min).max(f64::EPSILON);
    let x_span = (x_max - x_min).max(f64::EPSILON);

    for tick in 0..=3 {
        let t = tick as f64 / 3.0;
        let y = plot.bottom() - plot.height() * t as f32;
        ui.painter().line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, theme.glass_border.c()),
        );
        let value = y_min + y_span * t;
        ui.painter().text(
            pos2(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            y_format(value),
            fonts::mono(9.5),
            theme.text_dim.c(),
        );
    }

    ui.painter().text(
        pos2(plot.left(), rect.bottom() - 8.0),
        Align2::LEFT_CENTER,
        format_date(x_min as i64),
        fonts::mono(9.5),
        theme.text_dim.c(),
    );
    ui.painter().text(
        pos2(plot.right(), rect.bottom() - 8.0),
        Align2::RIGHT_CENTER,
        format_date(x_max as i64),
        fonts::mono(9.5),
        theme.text_dim.c(),
    );
    ui.painter().text(
        pos2(rect.left(), plot.top() - 1.0),
        Align2::LEFT_TOP,
        y_label,
        fonts::mono(9.5),
        theme.text_dim.c(),
    );

    for (index, points) in series.iter().enumerate() {
        let colour = series_color(theme, index);
        let screen: Vec<egui::Pos2> = points
            .iter()
            .map(|&(x, y)| {
                let px = plot.left() + ((x - x_min) / x_span) as f32 * plot.width();
                let py = plot.bottom() - ((y - y_min) / y_span) as f32 * plot.height();
                pos2(px, py)
            })
            .collect();
        for pair in screen.windows(2) {
            ui.painter()
                .line_segment([pair[0], pair[1]], Stroke::new(1.5, colour));
        }
        for point in screen {
            ui.painter().circle_filled(point, 2.4, colour);
        }
    }
}

fn draw_rating_history(ui: &mut Ui, theme: &Theme, snapshot: &InsightsSnapshot) {
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Rating history");
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Each series keeps its platform, account and time category separate. Ratings from different platforms are never merged.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        if snapshot.rating_series.is_empty() {
            ui.add_space(10.0);
            ui.label(
                RichText::new(
                    "No stored rating samples in this filter. Link and sync an account in Accounts & Import to record ratings.",
                )
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
            );
            return;
        }
        ui.add_space(10.0);
        let series: Vec<Vec<(f64, f64)>> = snapshot
            .rating_series
            .iter()
            .map(|s| {
                s.points
                    .iter()
                    .map(|p| (p.at as f64, p.rating as f64))
                    .collect()
            })
            .collect();
        let names: Vec<String> = snapshot
            .rating_series
            .iter()
            .map(|s| format!("{} ({} points)", s.source_label(), s.points.len()))
            .collect();
        let summary = format!(
            "Rating history chart with {} series: {}",
            names.len(),
            names.join("; ")
        );
        line_chart(ui, theme, &series, None, "Rating", &summary, |v| {
            format!("{v:.0}")
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for (index, s) in snapshot.rating_series.iter().enumerate() {
                legend_swatch(ui, theme, series_color(theme, index), &s.source_label());
            }
        });
        ui.add_space(8.0);
        egui::Grid::new("insights-rating-table")
            .num_columns(5)
            .spacing([16.0, 5.0])
            .show(ui, |ui| {
                table_header(ui, theme, "Source");
                table_header(ui, theme, "Samples");
                table_header(ui, theme, "First");
                table_header(ui, theme, "Latest");
                table_header(ui, theme, "Change");
                ui.end_row();
                for s in &snapshot.rating_series {
                    table_cell(ui, theme, &s.source_label());
                    table_cell(ui, theme, &s.points.len().to_string());
                    let first = s.points.first();
                    let last = s.points.last();
                    let first_text = first
                        .map(|p| format!("{} on {}", p.rating, format_date(p.at)))
                        .unwrap_or_else(|| "not available".into());
                    let last_text = last
                        .map(|p| format!("{} on {}", p.rating, format_date(p.at)))
                        .unwrap_or_else(|| "not available".into());
                    let change = match (first, last) {
                        (Some(a), Some(b)) => {
                            let delta = b.rating - a.rating;
                            if delta > 0 {
                                format!("+{delta}")
                            } else {
                                delta.to_string()
                            }
                        }
                        _ => "not available".into(),
                    };
                    table_cell(ui, theme, &first_text);
                    table_cell(ui, theme, &last_text);
                    table_cell(ui, theme, &change);
                    ui.end_row();
                }
            });
    });
}

fn draw_accuracy_trend(ui: &mut Ui, theme: &Theme, snapshot: &InsightsSnapshot) {
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Accuracy trend");
        ui.add_space(6.0);
        if snapshot.accuracy_trend.is_empty() {
            ui.label(
                RichText::new(
                    "No reviewed games in this filter. Run Game Review to record accuracy for a game.",
                )
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
            );
            return;
        }
        let points: Vec<(f64, f64)> = snapshot
            .accuracy_trend
            .iter()
            .map(|p| (p.at as f64, p.accuracy))
            .collect();
        let summary = format!(
            "Accuracy trend chart across {} reviewed games, from {:.1}% to {:.1}%",
            snapshot.accuracy_trend.len(),
            snapshot
                .accuracy_trend
                .iter()
                .map(|p| p.accuracy)
                .fold(f64::INFINITY, f64::min),
            snapshot
                .accuracy_trend
                .iter()
                .map(|p| p.accuracy)
                .fold(f64::NEG_INFINITY, f64::max)
        );
        line_chart(
            ui,
            theme,
            &[points],
            Some((0.0, 100.0)),
            "Accuracy",
            &summary,
            |v| format!("{v:.0}%"),
        );
        ui.add_space(8.0);
        let recent: Vec<_> = snapshot.accuracy_trend.iter().rev().take(8).collect();
        let heading = if snapshot.accuracy_trend.len() > recent.len() {
            format!(
                "Latest {} of {} reviewed games",
                recent.len(),
                snapshot.accuracy_trend.len()
            )
        } else {
            format!("{} reviewed games", snapshot.accuracy_trend.len())
        };
        ui.label(
            RichText::new(heading)
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
        ui.add_space(4.0);
        egui::Grid::new("insights-accuracy-table")
            .num_columns(4)
            .spacing([16.0, 5.0])
            .show(ui, |ui| {
                table_header(ui, theme, "Date");
                table_header(ui, theme, "Accuracy");
                table_header(ui, theme, "Opening");
                table_header(ui, theme, "Source");
                ui.end_row();
                for point in recent {
                    table_cell(ui, theme, &format_date(point.at));
                    table_cell(ui, theme, &format!("{:.1}%", point.accuracy));
                    table_cell(ui, theme, &point.opening);
                    table_cell(ui, theme, point.source.label());
                    ui.end_row();
                }
            });
    });
}

fn table_header(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.label(
        RichText::new(text)
            .font(fonts::heading(11.0))
            .color(theme.text_dim.c()),
    );
}

fn table_cell(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.label(
        RichText::new(text)
            .font(fonts::mono(11.0))
            .color(theme.text.c()),
    );
}

fn draw_time_controls(ui: &mut Ui, theme: &Theme, snapshot: &InsightsSnapshot) {
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Performance by time control");
        ui.add_space(8.0);
        if snapshot.by_time_class.is_empty() {
            ui.label(
                RichText::new("No games with a recorded time control in this filter.")
                    .font(FontId::proportional(12.0))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        egui::Grid::new("insights-time-table")
            .num_columns(5)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                table_header(ui, theme, "Time control");
                table_header(ui, theme, "Record");
                table_header(ui, theme, "Score");
                table_header(ui, theme, "Accuracy");
                table_header(ui, theme, "Outcomes");
                ui.end_row();
                for row in &snapshot.by_time_class {
                    table_cell(ui, theme, &row.label);
                    table_cell(ui, theme, &record_label(&row.outcomes));
                    table_cell(ui, theme, &score_label(&row.outcomes));
                    table_cell(ui, theme, &accuracy_label(row.average_accuracy));
                    outcome_bar(ui, theme, &row.outcomes, 150.0);
                    ui.end_row();
                }
            });
    });
}

fn draw_openings(ui: &mut Ui, theme: &Theme, snapshot: &InsightsSnapshot) {
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Performance by opening");
        ui.add_space(8.0);
        if snapshot.openings.is_empty() {
            ui.label(
                RichText::new("No openings recorded in this filter.")
                    .font(FontId::proportional(12.0))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        let shown = snapshot.openings.len().min(12);
        egui::Grid::new("insights-opening-table")
            .num_columns(5)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                table_header(ui, theme, "Opening");
                table_header(ui, theme, "Games");
                table_header(ui, theme, "Score");
                table_header(ui, theme, "Record");
                table_header(ui, theme, "Accuracy");
                ui.end_row();
                for row in &snapshot.openings[..shown] {
                    table_cell(ui, theme, &row.opening);
                    table_cell(ui, theme, &row.outcomes.games().to_string());
                    table_cell(ui, theme, &score_label(&row.outcomes));
                    table_cell(ui, theme, &record_label(&row.outcomes));
                    table_cell(ui, theme, &accuracy_label(row.average_accuracy));
                    ui.end_row();
                }
            });
        if snapshot.openings.len() > shown {
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
                    "Showing the {} most played of {} openings.",
                    shown,
                    snapshot.openings.len()
                ))
                .font(FontId::proportional(11.0))
                .color(theme.text_dim.c()),
            );
        }
    });
}

fn draw_phase_accuracy(ui: &mut Ui, theme: &Theme, snapshot: &InsightsSnapshot) {
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Accuracy by game phase");
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Opening is the matched theory depth, or 8 plies when no shipped line matched. Endgame starts when no queens remain and non-pawn material is 12 points or less.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        ui.add_space(10.0);
        let mut any_moves = false;
        for phase in GamePhase::ALL {
            let stat = snapshot.weaknesses.phase_accuracy.get(phase);
            if stat.moves > 0 {
                any_moves = true;
            }
            ui.horizontal_wrapped(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(110.0, 20.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.label(
                            RichText::new(phase.label())
                                .font(fonts::heading(12.0))
                                .color(theme.text.c()),
                        );
                    },
                );
                accuracy_bar(ui, theme, stat.average_accuracy, 260.0);
                let text = match stat.average_accuracy {
                    Some(value) => format!("{value:.1}% over {} moves", stat.moves),
                    None => "No reviewed moves".into(),
                };
                ui.label(
                    RichText::new(text)
                        .font(fonts::mono(11.0))
                        .color(theme.text_dim.c()),
                );
            });
            ui.add_space(6.0);
        }
        if !any_moves {
            ui.label(
                RichText::new(
                    "Phase accuracy needs reviewed moves. Review a game to fill this comparison.",
                )
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
            );
        }
    });
}

fn accuracy_bar(ui: &mut Ui, theme: &Theme, accuracy: Option<f64>, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 10.0), Sense::hover());
    let cr = CornerRadius::same(2);
    ui.painter()
        .rect_filled(rect, cr, theme.text.with_alpha(14));
    if let Some(value) = accuracy {
        let fraction = (value / 100.0).clamp(0.0, 1.0) as f32;
        let filled =
            egui::Rect::from_min_size(rect.min, vec2(rect.width() * fraction, rect.height()));
        ui.painter().rect_filled(filled, cr, theme.accent.c());
    }
}

fn draw_weakness_report(
    ui: &mut Ui,
    theme: &Theme,
    snapshot: &InsightsSnapshot,
    open_review: &mut Option<(i64, usize)>,
) {
    let report = &snapshot.weaknesses;
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Weakness report");
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Problem moves come from stored reviews. Select a source to open that position in Game Review.",
            )
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        if report.reviewed_problem_moves == 0 {
            ui.add_space(10.0);
            ui.label(
                RichText::new(
                    "No reviewed problem moves in this filter yet. Review a game to fill the report.",
                )
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
            );
        }
        bucket_section(
            ui,
            theme,
            "Most common mistakes",
            &report.mistake_classes,
            "moves",
            false,
            open_review,
        );
        bucket_section(
            ui,
            theme,
            "Tactical themes missed",
            &report.tactical_themes,
            "moves",
            false,
            open_review,
        );
        bucket_section(
            ui,
            theme,
            "Recurring positional weaknesses",
            &report.positional_themes,
            "moves",
            false,
            open_review,
        );
        bucket_section(
            ui,
            theme,
            "Endgame types causing lost points",
            &report.endgame_types,
            "games",
            true,
            open_review,
        );
        time_trouble_section(ui, theme, snapshot, open_review);
        ui.add_space(12.0);
        widgets::divider(ui, theme);
        ui.add_space(10.0);
        compact_stat(
            ui,
            theme,
            "Reviewed problem moves",
            &report.reviewed_problem_moves.to_string(),
        );
        compact_stat(
            ui,
            theme,
            "Reviewed games with a known colour",
            &report.reviewed_games.to_string(),
        );
        if report.games_without_review > 0 {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "{} games have no completed review yet and are outside the weakness report.",
                    report.games_without_review
                ))
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
            );
        }
        if report.games_without_colour > 0 {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "{} games have no player colour recorded and cannot be attributed to White or Black.",
                    report.games_without_colour
                ))
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
            );
        }
        if report.games_without_theme_data > 0 {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "{} reviewed games have no stored theme data, so their tactical and positional themes are not counted.",
                    report.games_without_theme_data
                ))
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
            );
        }
    });
}

fn bucket_section(
    ui: &mut Ui,
    theme: &Theme,
    title: &str,
    buckets: &[WeaknessBucket],
    unit: &str,
    points_dropped: bool,
    open_review: &mut Option<(i64, usize)>,
) {
    ui.add_space(12.0);
    widgets::section_label(ui, theme, title);
    ui.add_space(6.0);
    if buckets.is_empty() {
        ui.label(
            RichText::new("No recorded entries for this category.")
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
        return;
    }
    for bucket in buckets {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(&bucket.label)
                    .font(fonts::heading(12.0))
                    .color(theme.text.c()),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("{} {}", bucket.count, unit))
                    .font(fonts::mono(10.5))
                    .color(theme.text_dim.c()),
            );
            ui.add_space(8.0);
            let loss = if points_dropped {
                format!("{:.1} points dropped", bucket.total_win_loss)
            } else {
                format!("expected score lost {:.2}", bucket.total_win_loss)
            };
            ui.label(
                RichText::new(loss)
                    .font(fonts::mono(10.5))
                    .color(theme.text_dim.c()),
            );
        });
        ui.horizontal_wrapped(|ui| {
            for source in &bucket.sources {
                let label = format!(
                    "Open ply {}: {} vs {}",
                    source.ply + 1,
                    source.san,
                    source.opponent
                );
                if key_button(ui, theme, &label, ButtonKind::Ghost) {
                    *open_review = Some((source.game_id, source.ply));
                }
            }
            if bucket.sources.len() < bucket.count as usize {
                ui.label(
                    RichText::new(format!(
                        "Showing the top {} of {} sources",
                        bucket.sources.len(),
                        bucket.count
                    ))
                    .font(FontId::proportional(10.5))
                    .color(theme.text_dim.c()),
                );
            }
        });
        ui.add_space(4.0);
    }
}

fn time_trouble_section(
    ui: &mut Ui,
    theme: &Theme,
    snapshot: &InsightsSnapshot,
    open_review: &mut Option<(i64, usize)>,
) {
    let trouble = &snapshot.weaknesses.time_trouble;
    ui.add_space(12.0);
    widgets::section_label(ui, theme, "Time-trouble performance");
    ui.add_space(6.0);
    if !trouble.has_data() {
        ui.label(
            RichText::new("No timeouts and no time-trouble themes in this filter.")
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("{} timeout games", trouble.timeout_games))
                .font(fonts::mono(11.5))
                .color(theme.text.c()),
        );
        ui.label(
            RichText::new(format!("{} losses on timeout", trouble.timeout_losses))
                .font(fonts::mono(11.5))
                .color(theme.text.c()),
        );
        ui.label(
            RichText::new(format!(
                "Score in timeout games {}",
                trouble
                    .score_percent()
                    .map(|p| format!("{p:.1}%"))
                    .unwrap_or_else(|| "not available".into())
            ))
            .font(fonts::mono(11.5))
            .color(theme.text.c()),
        );
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("{} time-trouble moves", trouble.theme_moves))
                .font(fonts::mono(11.5))
                .color(theme.text.c()),
        );
        ui.label(
            RichText::new(format!("expected score lost {:.2}", trouble.theme_win_loss))
                .font(fonts::mono(11.5))
                .color(theme.text.c()),
        );
    });
    if !trouble.sources.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for source in &trouble.sources {
                let label = format!(
                    "Open ply {}: {} vs {}",
                    source.ply + 1,
                    source.san,
                    source.opponent
                );
                if key_button(ui, theme, &label, ButtonKind::Ghost) {
                    *open_review = Some((source.game_id, source.ply));
                }
            }
        });
    }
}

fn draw_repertoire(
    ui: &mut Ui,
    theme: &Theme,
    snapshot: &InsightsSnapshot,
    side_white: &mut bool,
    open_review: &mut Option<(i64, usize)>,
) {
    widgets::card(ui, theme, 18.0, |ui| {
        ui.horizontal_wrapped(|ui| {
            widgets::section_label(ui, theme, "Repertoire");
            ui.add_space(12.0);
            if key_button(
                ui,
                theme,
                "White repertoire",
                if *side_white {
                    ButtonKind::Secondary
                } else {
                    ButtonKind::Ghost
                },
            ) {
                *side_white = true;
            }
            if key_button(
                ui,
                theme,
                "Black repertoire",
                if *side_white {
                    ButtonKind::Ghost
                } else {
                    ButtonKind::Secondary
                },
            ) {
                *side_white = false;
            }
        });
        ui.add_space(8.0);
        let (side_label, lines) = if *side_white {
            ("White", &snapshot.repertoire_white)
        } else {
            ("Black", &snapshot.repertoire_black)
        };
        ui.label(
            RichText::new(format!(
                "{side_label} repertoire, ordered by games played. Theory exits use the local opening tree and evaluation falls use the first problem move in a stored review.",
            ))
            .font(FontId::proportional(11.5))
            .color(theme.text_dim.c()),
        );
        if lines.is_empty() {
            ui.add_space(10.0);
            ui.label(
                RichText::new(format!("No {side_label} games in this filter."))
                    .font(FontId::proportional(12.0))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        for line in lines {
            repertoire_line(ui, theme, side_label, line, open_review);
        }
    });
}

fn repertoire_line(
    ui: &mut Ui,
    theme: &Theme,
    side_label: &str,
    line: &RepertoireLine,
    open_review: &mut Option<(i64, usize)>,
) {
    ui.add_space(10.0);
    widgets::divider(ui, theme);
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(&line.opening)
                .font(fonts::heading(14.0))
                .color(theme.text.c()),
        );
        ui.add_space(10.0);
        widgets::chip(
            ui,
            theme,
            &format!("{} games", line.outcomes.games()),
            theme.accent.c(),
        );
        widgets::chip(
            ui,
            theme,
            &format!("Score {}", score_label(&line.outcomes)),
            theme.text_dim.c(),
        );
        widgets::chip(
            ui,
            theme,
            &format!("Accuracy {}", accuracy_label(line.average_accuracy)),
            theme.text_dim.c(),
        );
    });
    ui.add_space(4.0);
    compact_stat(ui, theme, "Record", &record_label(&line.outcomes));
    if line.reviewed_games > 0 {
        compact_stat(
            ui,
            theme,
            "Reviewed games",
            &line.reviewed_games.to_string(),
        );
    }
    match &line.first_theory_exit {
        Some(exit) => {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("First theory exit for {side_label}:"))
                        .font(FontId::proportional(11.5))
                        .color(theme.text_dim.c()),
                );
                let label = format!("Open ply {}: {}", exit.ply + 1, exit.san);
                if key_button(ui, theme, &label, ButtonKind::Ghost) {
                    *open_review = Some((exit.game_id, exit.ply));
                }
                ui.label(
                    RichText::new(format!(
                        "{} in {} games left the shipped opening table",
                        exit.san, line.theory_exit_games
                    ))
                    .font(fonts::mono(10.5))
                    .color(theme.text_dim.c()),
                );
            });
        }
        None => {
            compact_stat(
                ui,
                theme,
                "Theory exit",
                "no player move left the shipped opening table",
            );
        }
    }
    match &line.first_evaluation_fall {
        Some(fall) => {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("First evaluation fall for {side_label}:"))
                        .font(FontId::proportional(11.5))
                        .color(theme.text_dim.c()),
                );
                let label = format!("Open ply {}: {}", fall.ply + 1, fall.san);
                if key_button(ui, theme, &label, ButtonKind::Ghost) {
                    *open_review = Some((fall.game_id, fall.ply));
                }
                ui.label(
                    RichText::new(format!("in {}", line.opening))
                        .font(FontId::proportional(10.5))
                        .color(theme.text_dim.c()),
                );
            });
        }
        None if line.reviewed_games == 0 => {
            compact_stat(
                ui,
                theme,
                "Evaluation fall",
                "no reviewed game for this opening yet",
            );
        }
        None => {
            compact_stat(
                ui,
                theme,
                "Evaluation fall",
                "no evaluated fall in the reviewed games",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{NewGame, ReviewInput, ReviewMoveInput};
    use crate::review::Classification;
    use crate::review::commentary::Theme as NoteTheme;

    const PGN: &str =
        "[White \"Player\"]\n[Black \"Pawn Sprout\"]\n[Result \"0-1\"]\n\n1. f3 e5 2. g4 Qh4# 0-1";

    fn test_app() -> App {
        crate::app::test_support::test_app()
    }

    fn saved_game() -> (App, i64) {
        let mut app = test_app();
        let profile = app.active_profile;
        let game = NewGame {
            white: "Player",
            black: "Pawn Sprout",
            white_elo: None,
            black_elo: None,
            result: "0-1",
            time_control: Some("600"),
            eco: None,
            opening: None,
            played_at: 1_700_000_000,
            pgn: PGN,
            time_class: Some("blitz"),
            player_colour: Some("white"),
        };
        let id = app.db.save_game(profile, &game).expect("save game");
        let moves = vec![
            ReviewMoveInput {
                ply: 0,
                san: "f3",
                classification: "book",
                cp_before: Some(20),
                cp_after: Some(10),
                win_loss: Some(0.01),
                accuracy: Some(95.0),
                best_move: Some("e2e4"),
                comment: None,
                themes: None,
                alternatives: None,
            },
            ReviewMoveInput {
                ply: 1,
                san: "e5",
                classification: "best",
                cp_before: Some(10),
                cp_after: Some(-10),
                win_loss: Some(0.0),
                accuracy: Some(100.0),
                best_move: Some("e7e5"),
                comment: None,
                themes: None,
                alternatives: None,
            },
            ReviewMoveInput {
                ply: 2,
                san: "g4",
                classification: "blunder",
                cp_before: Some(-10),
                cp_after: Some(-800),
                win_loss: Some(0.55),
                accuracy: Some(20.0),
                best_move: Some("e2e4"),
                comment: Some("Weak king"),
                themes: Some("weak_king"),
                alternatives: None,
            },
            ReviewMoveInput {
                ply: 3,
                san: "Qh4#",
                classification: "best",
                cp_before: Some(-800),
                cp_after: Some(-900),
                win_loss: Some(0.0),
                accuracy: Some(100.0),
                best_move: Some("d8h4"),
                comment: None,
                themes: None,
                alternatives: None,
            },
        ];
        let input = ReviewInput {
            engine_name: "Stockfish",
            engine_version: "19",
            nnue: None,
            settings_hash: "insights-test",
            accuracy_white: Some(60.0),
            accuracy_black: Some(100.0),
            depth: Some(14),
            thresholds: None,
            accuracy_config: None,
            moves,
        };
        app.db
            .save_review(profile, id, &input)
            .expect("save review");
        (app, id)
    }

    #[test]
    fn date_presets_and_custom_bounds_are_inclusive() {
        let now = crate::data::parse_date("2026-12-16").unwrap() + 12 * 3_600;
        let all = range_for(RangePreset::All, "", "", now).unwrap();
        assert!(all.is_all());

        let month = range_for(RangePreset::Days30, "", "", now).unwrap();
        assert_eq!(
            month,
            crate::data::analytics::DateRange::new(
                Some(crate::data::parse_date("2026-12-16").unwrap() - 29 * 86_400),
                None
            )
        );
        let year = range_for(RangePreset::Year, "", "", now).unwrap();
        assert_eq!(
            year.from,
            Some(crate::data::parse_date("2026-12-16").unwrap() - 364 * 86_400)
        );

        let custom = range_for(RangePreset::Custom, "2026-01-01", "2026-01-31", now).unwrap();
        assert_eq!(
            custom,
            crate::data::analytics::DateRange::new(
                crate::data::parse_date("2026-01-01"),
                Some(crate::data::parse_date("2026-01-31").unwrap() + 86_399)
            )
        );
        assert!(range_for(RangePreset::Custom, "2026-02-01", "2026-01-01", now).is_err());
        assert!(range_for(RangePreset::Custom, "01/02/2026", "", now).is_err());
    }

    #[test]
    fn insights_loads_persisted_rows_and_filters_by_platform() {
        let (mut app, game_id) = saved_game();
        let mut state = InsightsUi::default();
        state.ensure_loaded(&mut app);
        state.poll_io();
        assert!(state.loaded, "load error: {:?}", state.error);
        let now = unix_now();
        state.refresh_snapshot(now);

        let snapshot = state.snapshot.clone().expect("snapshot");
        assert_eq!(snapshot.games_total, 1);
        assert_eq!(snapshot.outcomes.losses, 1);
        assert_eq!(snapshot.white.outcomes.games(), 1);
        assert_eq!(snapshot.black.outcomes.games(), 0);
        assert_eq!(snapshot.by_time_class.len(), 1);
        assert_eq!(snapshot.by_time_class[0].label, "Blitz");
        assert_eq!(snapshot.accuracy_trend.len(), 1);
        assert_eq!(snapshot.accuracy_trend[0].accuracy, 60.0);
        assert_eq!(snapshot.weaknesses.reviewed_problem_moves, 1);
        assert!(
            snapshot
                .weaknesses
                .mistake_classes
                .iter()
                .any(|b| b.label == Classification::Blunder.label() && b.count == 1)
        );
        let tactical = snapshot
            .weaknesses
            .positional_themes
            .iter()
            .find(|b| b.label == NoteTheme::WeakKing.label())
            .expect("weak king bucket");
        assert_eq!(tactical.sources[0].game_id, game_id);
        assert_eq!(tactical.sources[0].ply, 2);
        assert_eq!(snapshot.mistake_request.len(), 1);
        assert_eq!(snapshot.mistake_request.items[0].game_id, game_id);
        assert_eq!(snapshot.mistake_request.items[0].ply, 2);
        assert_eq!(
            snapshot.mistake_request.items[0].theme,
            Some(NoteTheme::WeakKing)
        );
        assert!(!snapshot.repertoire_white.is_empty());
        assert!(practice_enabled(&snapshot.mistake_request));

        state.filter = PlatformFilter::Lichess;
        state.refresh_snapshot(now);
        assert_eq!(state.snapshot.as_ref().unwrap().games_total, 0);

        state.filter = PlatformFilter::InApp;
        state.refresh_snapshot(now);
        assert_eq!(state.snapshot.as_ref().unwrap().games_total, 1);

        state.preset = RangePreset::Custom;
        state.custom_from = "2026-01-01".into();
        state.custom_to = "2026-01-31".into();
        state.refresh_snapshot(crate::data::parse_date("2026-02-01").unwrap());
        assert_eq!(state.snapshot.as_ref().unwrap().games_total, 0);
    }

    #[test]
    fn weakness_sources_open_the_review_at_their_ply() {
        let (mut app, game_id) = saved_game();
        let ctx = egui::Context::default();
        open_source(&mut app, &ctx, game_id, 2);
        assert_eq!(app.route, Route::GameReview);
        let mut screen = app.review.take().expect("review screen");
        assert_eq!(screen.selected, Some(game_id));
        assert_eq!(screen.jump_to_ply, Some(2));
        assert!(screen.auto_selected);
        assert!(!screen.autoplay);
        screen.poll_io(&mut app);
        assert!(screen.view.is_some());
        assert_eq!(screen.ply, 2);
        assert_eq!(screen.jump_to_ply, None);
    }

    #[test]
    fn practice_my_mistakes_hands_the_request_to_puzzles() {
        let (mut app, _) = saved_game();
        let mut state = InsightsUi::default();
        state.ensure_loaded(&mut app);
        state.poll_io();
        state.refresh_snapshot(unix_now());
        let request = state
            .snapshot
            .as_ref()
            .expect("snapshot")
            .mistake_request
            .clone();
        let ctx = egui::Context::default();
        start_mistake_practice(&mut app, &ctx, request.clone());
        assert_eq!(app.route, Route::Puzzles);
        assert_eq!(app.mistake_request.as_ref(), Some(&request));
        assert!(!practice_enabled(
            &crate::data::analytics::MistakePracticeRequest::default()
        ));
    }

    #[test]
    fn drawing_empty_and_populated_insights_does_not_panic() {
        let mut empty = test_app();
        let out = empty
            .ctx
            .clone()
            .run_ui(Default::default(), |ui| draw(&mut empty, ui));
        out.drop_without_applying_deltas();

        let (mut app, _) = saved_game();
        let ctx = app.ctx.clone();
        let out = ctx.run_ui(Default::default(), |ui| draw(&mut app, ui));
        out.drop_without_applying_deltas();
        let out = ctx.run_ui(Default::default(), |ui| draw(&mut app, ui));
        out.drop_without_applying_deltas();
        assert!(app.insights.loaded);
        assert_eq!(
            app.insights.snapshot.as_ref().map(|s| s.games_total),
            Some(1)
        );
    }
}
