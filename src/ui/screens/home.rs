//! Screen 1: Home dashboard.
//!
//! Three rows: the player's name and streak, a Play card beside Puzzles,
//! Learn and Review with a side column for the streak and rating cards, and a
//! Game History table of the ten newest games. Every figure comes from the
//! database through a worker; the screen shows working state rather than
//! invented data while a plan loads.

use std::sync::{Arc, Mutex};

use egui::{Align2, Layout, RichText, Stroke, vec2};

use crate::app::{App, GameSetup, Route};
use crate::assets::fonts;
use crate::assets::pieces::{PieceArt, PieceSources};
use crate::data::home::HomeGame;
use crate::import::PlayerResult;
use crate::jobs::Job;
use crate::learn::today::{TimeBox, TodayAction, TodayPlan};
use crate::theme::{
    HOME_BODY_SIZE, HOME_CARD_GAP, HOME_CARD_TITLE_SIZE, HOME_FLAME, HOME_HISTORY_ACC_W,
    HOME_HISTORY_COL_GAP, HOME_HISTORY_DATE_W, HOME_HISTORY_LIMIT, HOME_HISTORY_MIN_PLAYERS_W,
    HOME_HISTORY_MOVES_W, HOME_HISTORY_RESULT_W, HOME_MAX_W, HOME_NAME_SIZE, HOME_PLAY_MINUTES,
    HOME_PLAY_PCT, HOME_ROW_BUTTON_H, HOME_SIDE_PCT, HOME_SMALL_SIZE, HOME_SPARK_H,
    HOME_STREAK_MARK, HOME_STREAK_SIZE, HOME_THUMB, HOME_THUMB_GAP, HOME_TINY_SIZE,
    TABLE_ROW_PAD_X, Theme,
};
use crate::ui::screens::game_review::ReviewScreen;
use crate::ui::widgets::{self, ButtonKind};

/// Everything the Home layout needs beyond today's plan, loaded in one
/// worker pass.
#[derive(Clone)]
pub struct HomeDashboard {
    games: Vec<HomeGame>,
    puzzle_rating: i64,
    puzzle_solved: u32,
    puzzle_attempts: u32,
    unreviewed: u32,
    /// The next lesson to continue: its id and title.
    next_lesson: Option<(i64, String)>,
    /// Monday to Sunday of the current week, with whether each day was
    /// practised.
    week: Vec<(String, bool)>,
    /// The setup used by Start Game: the last opponent and the saved
    /// preferences.
    setup: Option<GameSetup>,
}

/// One loaded plan snapshot: today's plan, the streak it implies and the
/// dashboard read model.
struct TodayState {
    day: String,
    plan: TodayPlan,
    streak: u32,
    dash: HomeDashboard,
}

/// State kept between frames for the Today panel.
#[derive(Default)]
pub struct TodayUi {
    pub plan: Option<TodayPlan>,
    pub streak: u32,
    pub error: Option<String>,
    pub dash: Option<HomeDashboard>,
    /// Which Play card minute chip is selected.
    pub play_minutes: usize,
    loaded: Option<(i64, String)>,
    needs_sync: bool,
    load_job: Option<Job<Result<TodayState, String>>>,
    action_job: Option<Job<Result<TodayState, String>>>,
    lesson_job: Option<Job<Result<Option<i64>, String>>>,
}

impl TodayUi {
    /// Harness-only: true when no Today worker is in flight.
    pub(crate) fn perf_ready(&self) -> bool {
        self.load_job.is_none()
            && self.action_job.is_none()
            && self.lesson_job.is_none()
            && !self.needs_sync
    }

    /// Mark the panel stale when the player comes back to Home.
    pub(crate) fn invalidate(&mut self) {
        self.needs_sync = true;
    }
}

fn load_dashboard(
    db: &mut crate::data::Db,
    profile: i64,
    day: &str,
) -> Result<HomeDashboard, String> {
    let games = db
        .home_games(profile, HOME_HISTORY_LIMIT)
        .map_err(|e| format!("Could not load recent games: {e}"))?;
    let puzzle = db
        .puzzle_profile(profile)
        .map_err(|e| format!("Could not read puzzle progress: {e}"))?;
    let unreviewed = db
        .unreviewed_count(profile)
        .map_err(|e| format!("Could not count unreviewed games: {e}"))?
        .max(0) as u32;
    let next_lesson = db
        .continue_lesson(profile)
        .map_err(|e| format!("Could not find the next lesson: {e}"))?
        .map(|(_course, lesson)| (lesson.id, lesson.title));
    let week_dates = crate::data::home::week_days(day);
    let (from, to) = match (week_dates.first(), week_dates.last()) {
        (Some(from), Some(to)) => (from.clone(), to.clone()),
        _ => (day.to_string(), day.to_string()),
    };
    let practised = db
        .practiced_days(profile, &from, &to)
        .map_err(|e| format!("Could not read this week's practice: {e}"))?;
    let week = week_dates
        .into_iter()
        .map(|date| {
            let done = practised.iter().any(|d| d == &date);
            (date, done)
        })
        .collect();
    let last_bot = db
        .get_setting(profile, "game.last_bot")
        .map_err(|e| format!("Could not read the last opponent: {e}"))?
        .and_then(|raw| raw.trim().parse::<i64>().ok())
        .and_then(|id| db.bot(id, profile).ok().flatten());
    let setup = Some(GameSetup::load_for(
        db,
        profile,
        last_bot,
        crate::ui::screens::live_game::GameMode::Bot,
    ));
    Ok(HomeDashboard {
        games,
        puzzle_rating: puzzle.rating,
        puzzle_solved: puzzle.solved,
        puzzle_attempts: puzzle.attempts,
        unreviewed,
        next_lesson,
        week,
        setup,
    })
}

fn load_today(
    db: &mut crate::data::Db,
    profile: i64,
    day: &str,
    now: i64,
) -> Result<TodayState, String> {
    crate::learn::starter::install_starter_courses(db, profile)?;
    let time_box = db
        .today_time_box(profile)
        .map_err(|e| format!("Could not read the Today setting: {e}"))?;
    let mut plan = match db
        .load_today_plan(profile, day)
        .map_err(|e| format!("Could not load today's plan: {e}"))?
    {
        Some(plan) => plan,
        None => db
            .build_today_plan(profile, time_box, now)
            .map_err(|e| format!("Could not build today's plan: {e}"))?,
    };
    let changed = db
        .sync_today_plan(profile, day, &mut plan, now)
        .map_err(|e| format!("Could not update today's plan: {e}"))?;
    if changed {
        for module in &plan.modules {
            for item in &module.items {
                if item.is_done() {
                    db.complete_today_action(profile, &item.action, now)
                        .map_err(|e| format!("Could not update a review schedule: {e}"))?;
                }
            }
        }
    }
    db.save_today_plan(profile, day, &plan, now)
        .map_err(|e| format!("Could not save today's plan: {e}"))?;
    let streak = db
        .today_streak(profile, day)
        .map_err(|e| format!("Could not read the streak: {e}"))?;
    let dash = load_dashboard(db, profile, day)?;
    Ok(TodayState {
        day: day.to_string(),
        plan,
        streak,
        dash,
    })
}

fn set_today_time_box(
    db: &mut crate::data::Db,
    profile: i64,
    day: &str,
    time_box: TimeBox,
    now: i64,
) -> Result<TodayState, String> {
    let old = db
        .load_today_plan(profile, day)
        .map_err(|e| format!("Could not load today's plan: {e}"))?
        .unwrap_or_default();
    let mut plan = db
        .build_today_plan(profile, time_box, now)
        .map_err(|e| format!("Could not build today's plan: {e}"))?;
    plan.carry_progress_from(&old);
    db.save_today_plan(profile, day, &plan, now)
        .map_err(|e| format!("Could not save today's plan: {e}"))?;
    let streak = db
        .today_streak(profile, day)
        .map_err(|e| format!("Could not read the streak: {e}"))?;
    let dash = load_dashboard(db, profile, day)?;
    Ok(TodayState {
        day: day.to_string(),
        plan,
        streak,
        dash,
    })
}

fn mark_today_done(
    db: &mut crate::data::Db,
    profile: i64,
    day: &str,
    mut plan: TodayPlan,
    key: &str,
    now: i64,
) -> Result<TodayState, String> {
    if let Some(item) = plan.item_mut(key) {
        item.mark_done();
        let action = item.action.clone();
        db.complete_today_action(profile, &action, now)
            .map_err(|e| format!("Could not update a review schedule: {e}"))?;
    }
    db.save_today_plan(profile, day, &plan, now)
        .map_err(|e| format!("Could not save today's plan: {e}"))?;
    let streak = db
        .today_streak(profile, day)
        .map_err(|e| format!("Could not read the streak: {e}"))?;
    let dash = load_dashboard(db, profile, day)?;
    Ok(TodayState {
        day: day.to_string(),
        plan,
        streak,
        dash,
    })
}

fn poll_today(app: &mut App, day: &str, ctx: &egui::Context) {
    let profile = app.active_profile;
    let key = (profile, day.to_string());

    if app.today_ui.loaded.as_ref() != Some(&key)
        && app.today_ui.load_job.is_none()
        && app.today_ui.action_job.is_none()
    {
        let day_owned = day.to_string();
        let job = app.db_job(move |db| load_today(db, profile, &day_owned, crate::data::now()));
        app.today_ui.load_job = Some(job);
    }
    if let Some(mut job) = app.today_ui.load_job.take() {
        match job.poll() {
            Some(result) => match result {
                Ok(state) => {
                    app.today_ui.plan = Some(state.plan);
                    app.today_ui.streak = state.streak;
                    app.today_ui.dash = Some(state.dash);
                    app.today_ui.loaded = Some((profile, state.day));
                    app.today_ui.error = None;
                }
                Err(e) => app.today_ui.error = Some(e),
            },
            None => app.today_ui.load_job = Some(job),
        }
    }

    if app.today_ui.needs_sync
        && app.today_ui.load_job.is_none()
        && app.today_ui.action_job.is_none()
        && app.today_ui.plan.is_some()
    {
        app.today_ui.needs_sync = false;
        let day_owned = day.to_string();
        let job = app.db_job(move |db| load_today(db, profile, &day_owned, crate::data::now()));
        app.today_ui.action_job = Some(job);
    }
    if let Some(mut job) = app.today_ui.action_job.take() {
        match job.poll() {
            Some(result) => match result {
                Ok(state) => {
                    app.today_ui.plan = Some(state.plan);
                    app.today_ui.streak = state.streak;
                    app.today_ui.dash = Some(state.dash);
                    app.today_ui.loaded = Some((profile, state.day));
                    app.today_ui.error = None;
                }
                Err(e) => app.today_ui.error = Some(e),
            },
            None => app.today_ui.action_job = Some(job),
        }
    }
    if let Some(mut job) = app.today_ui.lesson_job.take() {
        match job.poll() {
            Some(result) => match result {
                Ok(Some(id)) => {
                    crate::ui::screens::lesson::open_lesson(app, id, ctx);
                }
                Ok(None) => {
                    app.today_ui.error = Some(
                        "That lesson is not installed yet. Open Learn once to install it.".into(),
                    );
                }
                Err(e) => app.today_ui.error = Some(e),
            },
            None => app.today_ui.lesson_job = Some(job),
        }
    }
}

fn open_review_game(app: &mut App, id: i64, ctx: &egui::Context) {
    if app.review.is_none() {
        app.review = Some(ReviewScreen::default());
    }
    if let Some(mut screen) = app.review.take() {
        screen.auto_selected = true;
        screen.open_game(app, id);
        app.review = Some(screen);
    }
    app.navigate(Route::GameReview, ctx);
}

fn start_action(app: &mut App, action: &TodayAction, ctx: &egui::Context) {
    app.today_ui.needs_sync = true;
    match action {
        TodayAction::ReviewLesson { lesson_id } => {
            crate::ui::screens::lesson::open_lesson(app, *lesson_id, ctx);
        }
        TodayAction::PathwayLesson { lesson_key } => {
            if app.today_ui.lesson_job.is_some() {
                return;
            }
            let profile = app.active_profile;
            let key = lesson_key.clone();
            let job = app.db_job(move |db| {
                crate::learn::starter::install_starter_courses(db, profile)?;
                db.lesson_id_by_key(profile, &key)
                    .map_err(|e| format!("Could not look up the lesson: {e}"))
            });
            app.today_ui.lesson_job = Some(job);
        }
        TodayAction::ReviewRepertoire { line_id } => {
            crate::ui::screens::training::open_repertoire_line(app, *line_id);
            app.navigate(Route::Training, ctx);
        }
        TodayAction::ReviewMistake { puzzle_id } => {
            app.puzzles_ui.request_mistake_puzzle(*puzzle_id);
            app.navigate(Route::Puzzles, ctx);
        }
        TodayAction::PathwayTheme { theme, band } => {
            app.puzzles_ui
                .start_from_pathway(Some(theme.clone()), *band);
            app.navigate(Route::Puzzles, ctx);
        }
        TodayAction::PathwayMistakes { theme } => {
            app.puzzles_ui.request_mistake_theme(Some(theme.clone()));
            app.puzzles_ui.start_from_pathway(None, None);
            app.navigate(Route::Puzzles, ctx);
        }
        TodayAction::PathwayEndgame => {
            crate::ui::screens::training::open_endgames(app);
            app.navigate(Route::Training, ctx);
        }
        TodayAction::PathwayOpening { opening } => {
            crate::ui::screens::training::open_opening_search(app, opening);
            app.navigate(Route::Training, ctx);
        }
        TodayAction::Puzzles { theme } => {
            app.puzzles_ui.start_from_pathway(theme.clone(), None);
            app.navigate(Route::Puzzles, ctx);
        }
        TodayAction::ReviewGame { game_id } => {
            open_review_game(app, *game_id, ctx);
        }
    }
}

type HomeArt = Arc<Mutex<PieceArt>>;

/// Cache one thumbnail [`PieceArt`] per piece selection. Mirrors the
/// appearance preview cache so Home uses the same artwork resolution as the
/// live board without rebuilding sources every frame.
fn home_piece_art(ctx: &egui::Context, piece_id: &str, revision: u64, use_imported: bool, make_sources: impl FnOnce() -> Option<PieceSources>) -> HomeArt {
    let id = egui::Id::unique(("home-thumb-art-v1", piece_id, revision, use_imported));
    if let Some(art) = ctx.data(|d| d.get_temp::<HomeArt>(id)) {
        return art;
    }
    let mut pieces = PieceArt::new();
    pieces.set_sources(make_sources());
    let art = Arc::new(Mutex::new(pieces));
    ctx.data_mut(|d| d.insert_temp(id, art.clone()));
    art
}

struct ThumbCtx {
    board_theme: Theme,
    art: HomeArt,
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    app.ensure_puzzle_pack();
    let day = crate::data::format_date(crate::data::now());
    poll_today(app, &day, ui.ctx());

    let theme = app.theme().clone();
    let name = app
        .active_profile()
        .map(|p| p.player_name().to_string())
        .unwrap_or_else(|| "Player".into());
    let streak = app.today_ui.streak;
    let dash = app.today_ui.dash.clone();
    let thumb = ThumbCtx {
        board_theme: app.board_theme(),
        art: home_piece_art(
            ui.ctx(),
            &app.piece_id,
            app.pieces_revision,
            app.pieces_use_imported,
            || app.piece_sources(),
        ),
    };

    let full_w = ui.available_width();
    let content_w = full_w.min(HOME_MAX_W);
    let margin = ((full_w - content_w) * 0.5).max(0.0);

    ui.horizontal_top(|ui| {
        if margin > 0.0 {
            ui.add_space(margin);
        }
        ui.vertical(|ui| {
            ui.set_width(content_w);
            home_content(app, ui, &theme, &name, streak, &day, dash.as_ref(), &thumb);
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn home_content(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &Theme,
    name: &str,
    streak: u32,
    day: &str,
    dash: Option<&HomeDashboard>,
    thumb: &ThumbCtx,
) {
    // Row A: the player's name on the left, the streak on the right.
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(name)
                .font(fonts::heading(HOME_NAME_SIZE))
                .color(theme.text.c()),
        );
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{streak} Days"))
                    .font(fonts::heading(HOME_STREAK_SIZE))
                    .color(theme.text.c()),
            );
            let (rect, _) = ui.allocate_exact_size(vec2(HOME_FLAME, HOME_FLAME), egui::Sense::hover());
            crate::assets::icons::paint(ui, "flame", rect, theme.accent.c());
        });
    });
    ui.add_space(HOME_CARD_GAP);

    // Row B: Play card, the three training cards, and the side column.
    let gap = HOME_CARD_GAP;
    let usable = (ui.available_width() - 2.0 * gap).max(0.0);
    let play_w = (usable * HOME_PLAY_PCT / 100.0).floor();
    let side_w = (usable * HOME_SIDE_PCT / 100.0).floor();
    let mid_w = (ui.available_width() - play_w - side_w - 2.0 * gap).max(0.0);

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(play_w);
            play_card(app, ui, theme);
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(mid_w);
            puzzles_card(app, ui, theme, dash, thumb);
            ui.add_space(gap);
            learn_card(app, ui, theme, dash, thumb);
            ui.add_space(gap);
            review_card(app, ui, theme, dash, thumb);
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(side_w);
            streak_card(app, ui, theme, day, dash);
            ui.add_space(gap);
            rating_card(ui, theme, dash);
        });
    });

    // Row C: the ten newest games.
    ui.add_space(gap);
    history_card(app, ui, theme, dash);
}

fn play_card(app: &mut App, ui: &mut egui::Ui, theme: &Theme) {
    let mut start_clicked = false;
    let mut pending_route: Option<Route> = None;
    let mut open_coach = false;
    let ready = app
        .today_ui
        .dash
        .as_ref()
        .and_then(|d| d.setup.as_ref())
        .is_some();

    widgets::card(ui, theme, 0.0, |ui| {
        ui.label(
            RichText::new("Play")
                .font(fonts::heading(HOME_CARD_TITLE_SIZE))
                .color(theme.text.c()),
        );
        ui.add_space(8.0);

        let labels: Vec<String> = HOME_PLAY_MINUTES
            .iter()
            .map(|m| format!("{m} min"))
            .collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let mut idx = app.today_ui.play_minutes.min(labels.len().saturating_sub(1));
        if widgets::segmented_width(
            ui,
            theme,
            egui::Id::unique("home-play-minutes"),
            &refs,
            &mut idx,
            Some(ui.available_width()),
        ) {
            app.today_ui.play_minutes = idx;
        }
        ui.add_space(12.0);

        if ready {
            if widgets::wide_button(
                ui,
                theme,
                None,
                "Start Game",
                ButtonKind::Primary,
                ui.available_width(),
                HOME_ROW_BUTTON_H,
            )
            .clicked()
            {
                start_clicked = true;
            }
        } else {
            widgets::disabled_button(ui, theme, "Start Game");
        }
        ui.add_space(8.0);

        for (icon, label, action) in [
            ("route-bot-ladder", "Bot Ladder", 0),
            ("route-bot-builder", "Custom Bot", 1),
            ("route-live-game", "Live Coach", 2),
        ] {
            if widgets::wide_button(
                ui,
                theme,
                Some(icon),
                label,
                ButtonKind::Secondary,
                ui.available_width(),
                HOME_ROW_BUTTON_H,
            )
            .clicked()
            {
                match action {
                    0 => pending_route = Some(Route::BotLadder),
                    1 => pending_route = Some(Route::BotBuilder),
                    _ => open_coach = true,
                }
            }
            if action < 2 {
                ui.add_space(8.0);
            }
        }
    });

    if start_clicked {
        start_home_game(app, ui.ctx());
    }
    if open_coach {
        app.open_coach_game_setup(ui.ctx());
    }
    if let Some(route) = pending_route {
        app.navigate(route, ui.ctx());
    }
}

/// Start Game uses the selected minute chip and the last opponent. With no
/// last opponent the chosen control is remembered and the bot picker opens.
fn start_home_game(app: &mut App, ctx: &egui::Context) {
    let minutes = HOME_PLAY_MINUTES
        .get(app.today_ui.play_minutes)
        .copied()
        .unwrap_or(HOME_PLAY_MINUTES[0]);
    let control = crate::session::TimeControl {
        base_ms: minutes as u64 * 60_000,
        increment_ms: 0,
    };
    let setup = app
        .today_ui
        .dash
        .as_ref()
        .and_then(|d| d.setup.clone());
    let Some(mut setup) = setup else {
        return;
    };
    if setup.bot.is_some() {
        setup.custom_control = Some(control);
        app.setup = Some(setup);
        app.start_setup_game(ctx);
    } else {
        let profile = app.active_profile;
        app.persist_setting(profile, "game.control", control.key());
        app.navigate(Route::BotLadder, ctx);
    }
}

/// A middle card: the shared-board thumbnail on the left, the title and
/// content on the right.
fn thumb_card(
    ui: &mut egui::Ui,
    theme: &Theme,
    thumb: &ThumbCtx,
    title: &str,
    add: impl FnOnce(&mut egui::Ui),
) {
    widgets::card(ui, theme, 0.0, |ui| {
        ui.horizontal_top(|ui| {
            let (rect, _) =
                ui.allocate_exact_size(vec2(HOME_THUMB, HOME_THUMB), egui::Sense::hover());
            if let Ok(mut pieces) = thumb.art.lock() {
                crate::ui::board::thumbnail(
                    ui.painter(),
                    &thumb.board_theme,
                    &mut pieces,
                    ui.ctx(),
                    &shakmaty::Board::new(),
                    rect,
                    false,
                );
            }
            ui.add_space(HOME_THUMB_GAP);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(title)
                        .font(fonts::heading(HOME_CARD_TITLE_SIZE))
                        .color(theme.text.c()),
                );
                ui.add_space(4.0);
                add(ui);
            });
        });
    });
}

fn puzzles_card(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &Theme,
    dash: Option<&HomeDashboard>,
    thumb: &ThumbCtx,
) {
    let mut go = false;
    thumb_card(ui, theme, thumb, "Puzzles", |ui| {
        match dash {
            Some(d) => {
                let fraction = if d.puzzle_attempts == 0 {
                    0.0
                } else {
                    d.puzzle_solved as f32 / d.puzzle_attempts as f32
                };
                ui.label(
                    RichText::new(format!("Rating {}", d.puzzle_rating))
                        .font(fonts::prose(HOME_BODY_SIZE))
                        .color(theme.text.c()),
                );
                ui.add_space(4.0);
                widgets::progress(ui, theme, fraction, 8.0);
                ui.add_space(8.0);
            }
            None => {
                ui.label(
                    RichText::new("Loading progress...")
                        .font(fonts::prose(HOME_BODY_SIZE))
                        .color(theme.text_dim.c()),
                );
                ui.add_space(8.0);
            }
        }
        if widgets::button(ui, theme, "Solve Puzzles", ButtonKind::Secondary).clicked() {
            go = true;
        }
    });
    if go {
        app.navigate(Route::Puzzles, ui.ctx());
    }
}

fn learn_card(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &Theme,
    dash: Option<&HomeDashboard>,
    thumb: &ThumbCtx,
) {
    let mut pending_lesson: Option<i64> = None;
    let mut open_learn = false;
    thumb_card(ui, theme, thumb, "Learn", |ui| {
        let next = dash.and_then(|d| d.next_lesson.as_ref());
        match next {
            Some((id, title)) => {
                ui.label(
                    RichText::new(title)
                        .font(fonts::prose(HOME_BODY_SIZE))
                        .color(theme.text.c()),
                );
                ui.add_space(8.0);
                if widgets::button(ui, theme, "Next Lesson", ButtonKind::Secondary).clicked() {
                    pending_lesson = Some(*id);
                }
            }
            None => {
                ui.label(
                    RichText::new(if dash.is_some() {
                        "No lessons yet"
                    } else {
                        "Loading lessons..."
                    })
                    .font(fonts::prose(HOME_BODY_SIZE))
                    .color(theme.text_dim.c()),
                );
                ui.add_space(8.0);
                if dash.is_some()
                    && widgets::button(ui, theme, "Open Learn", ButtonKind::Secondary).clicked()
                {
                    open_learn = true;
                }
            }
        }
    });
    if let Some(id) = pending_lesson {
        crate::ui::screens::lesson::open_lesson(app, id, ui.ctx());
    }
    if open_learn {
        app.navigate(Route::LearnHome, ui.ctx());
    }
}

fn review_card(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &Theme,
    dash: Option<&HomeDashboard>,
    thumb: &ThumbCtx,
) {
    let mut pending_review: Option<i64> = None;
    let mut play_route = false;
    thumb_card(ui, theme, thumb, "Review", |ui| {
        let Some(d) = dash else {
            ui.label(
                RichText::new("Loading games...")
                    .font(fonts::prose(HOME_BODY_SIZE))
                    .color(theme.text_dim.c()),
            );
            return;
        };
        let queue = if d.unreviewed == 1 {
            "1 game awaiting review".to_string()
        } else {
            format!("{} games awaiting review", d.unreviewed)
        };
        ui.label(
            RichText::new(queue)
                .font(fonts::prose(HOME_SMALL_SIZE))
                .color(theme.text_dim.c()),
        );
        ui.add_space(4.0);
        match d.games.first() {
            Some(game) => {
                ui.label(
                    RichText::new(format!("vs {}", game.opponent()))
                        .font(fonts::prose(HOME_BODY_SIZE))
                        .color(theme.text.c()),
                );
                ui.add_space(8.0);
                if widgets::button(ui, theme, "Review Game", ButtonKind::Secondary).clicked() {
                    pending_review = Some(game.id);
                }
            }
            None => {
                ui.label(
                    RichText::new("No games yet")
                        .font(fonts::prose(HOME_BODY_SIZE))
                        .color(theme.text.c()),
                );
                ui.add_space(8.0);
                if widgets::button(ui, theme, "Play a game", ButtonKind::Secondary).clicked() {
                    play_route = true;
                }
            }
        }
    });
    if let Some(id) = pending_review {
        open_review_game(app, id, ui.ctx());
    }
    if play_route {
        app.navigate(Route::BotLadder, ui.ctx());
    }
}

fn week_marks(ui: &mut egui::Ui, theme: &Theme, week: &[(String, bool)], today: &str) {
    const LETTERS: [&str; 7] = ["M", "T", "W", "T", "F", "S", "S"];
    let width = ui.available_width();
    let cell_w = width / 7.0;
    let (rect, _) = ui.allocate_exact_size(
        vec2(width, HOME_STREAK_MARK + 16.0),
        egui::Sense::hover(),
    );
    let r = HOME_STREAK_MARK / 2.0;
    for (i, (date, done)) in week.iter().enumerate() {
        let cx = rect.left() + cell_w * (i as f32 + 0.5);
        let mark_c = egui::pos2(cx, rect.top() + r);
        if *done {
            ui.painter().circle_filled(mark_c, r, theme.accent.c());
            let icon_rect = egui::Rect::from_center_size(
                mark_c,
                vec2(HOME_STREAK_MARK * 0.6, HOME_STREAK_MARK * 0.6),
            );
            crate::assets::icons::paint(ui, "check", icon_rect, theme.on_accent());
        } else {
            ui.painter().circle_stroke(
                mark_c,
                (r - 0.5).max(0.0),
                Stroke::new(1.0, theme.border.c()),
            );
        }
        let is_today = date == today;
        ui.painter().text(
            egui::pos2(cx, rect.top() + HOME_STREAK_MARK + 8.0),
            Align2::CENTER_CENTER,
            LETTERS[i],
            fonts::prose(HOME_TINY_SIZE),
            if is_today {
                theme.text.c()
            } else {
                theme.text_dim.c()
            },
        );
    }
}

fn first_incomplete(plan: &TodayPlan) -> Option<&crate::learn::today::TodayItem> {
    plan.modules
        .iter()
        .flat_map(|m| m.items.iter())
        .find(|item| !item.is_done())
}

fn streak_card(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &Theme,
    day: &str,
    dash: Option<&HomeDashboard>,
) {
    let streak = app.today_ui.streak;
    let error = app.today_ui.error.clone();
    let plan = app.today_ui.plan.clone();
    let mut pending_box: Option<TimeBox> = None;
    let mut pending_start: Option<TodayAction> = None;
    let mut pending_done: Option<String> = None;

    widgets::card(ui, theme, 0.0, |ui| {
        ui.label(
            RichText::new(format!("{streak} Day Streak"))
                .font(fonts::heading(HOME_CARD_TITLE_SIZE))
                .color(theme.text.c()),
        );
        ui.add_space(12.0);

        match dash {
            Some(d) => week_marks(ui, theme, &d.week, day),
            None => {
                let width = ui.available_width();
                let (rect, _) = ui.allocate_exact_size(
                    vec2(width, HOME_STREAK_MARK + 16.0),
                    egui::Sense::hover(),
                );
                let _ = rect;
            }
        }
        ui.add_space(12.0);

        let labels: Vec<String> = TimeBox::ALL.iter().map(|b| b.label()).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let mut idx = plan
            .as_ref()
            .and_then(|p| TimeBox::ALL.iter().position(|b| *b == p.time_box))
            .unwrap_or(TimeBox::ALL.len() - 1);
        if widgets::segmented_width(
            ui,
            theme,
            egui::Id::unique("today-time-box"),
            &refs,
            &mut idx,
            Some(ui.available_width()),
        ) {
            pending_box = Some(TimeBox::ALL[idx]);
        }
        ui.add_space(12.0);

        if let Some(message) = error {
            ui.label(
                RichText::new(message)
                    .font(fonts::prose(HOME_SMALL_SIZE))
                    .color(theme.bad.c()),
            );
            return;
        }
        let Some(plan) = plan.as_ref() else {
            ui.label(
                RichText::new("Building today's plan...")
                    .font(fonts::prose(HOME_BODY_SIZE))
                    .color(theme.text_dim.c()),
            );
            return;
        };
        if plan.total_steps() == 0 {
            ui.label(
                RichText::new("Nothing due today")
                    .font(fonts::prose(HOME_BODY_SIZE))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        if plan.is_complete() {
            widgets::chip(ui, theme, "Plan complete", theme.good.c());
            return;
        }
        if let Some(item) = first_incomplete(plan) {
            let start = widgets::button(ui, theme, "Start", ButtonKind::Secondary);
            let start = start.on_hover_text(&item.title);
            if start.clicked() {
                pending_start = Some(item.action.clone());
            }
            let done = widgets::button(ui, theme, "Mark done", ButtonKind::Ghost);
            if done.clicked() {
                pending_done = Some(item.key.clone());
            }
        }
    });

    if let Some(time_box) = pending_box {
        app.today_ui.needs_sync = false;
        let profile = app.active_profile;
        let day_owned = day.to_string();
        let job = app.db_job(move |db| {
            set_today_time_box(db, profile, &day_owned, time_box, crate::data::now())
        });
        app.today_ui.action_job = Some(job);
    }
    if let Some(key) = pending_done
        && let Some(plan) = app.today_ui.plan.clone()
    {
        let profile = app.active_profile;
        let day_owned = day.to_string();
        let job = app.db_job(move |db| {
            mark_today_done(db, profile, &day_owned, plan, &key, crate::data::now())
        });
        app.today_ui.action_job = Some(job);
    }
    if let Some(action) = pending_start {
        start_action(app, &action, ui.ctx());
    }
}

fn rating_card(ui: &mut egui::Ui, theme: &Theme, dash: Option<&HomeDashboard>) {
    let points: Vec<f32> = dash
        .map(|d| {
            d.games
                .iter()
                .rev()
                .filter_map(|g| g.player_rating())
                .map(|r| r as f32)
                .collect()
        })
        .unwrap_or_default();

    widgets::card(ui, theme, 0.0, |ui| {
        ui.label(
            RichText::new("Rating")
                .font(fonts::heading(HOME_CARD_TITLE_SIZE))
                .color(theme.text.c()),
        );
        ui.add_space(8.0);
        let (rect, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), HOME_SPARK_H),
            egui::Sense::hover(),
        );
        if points.len() < 2 {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "No rating trend yet",
                fonts::prose(HOME_SMALL_SIZE),
                theme.text_dim.c(),
            );
        } else {
            sparkline(ui, theme, rect, &points);
        }
    });
}

fn sparkline(ui: &egui::Ui, theme: &Theme, rect: egui::Rect, pts: &[f32]) {
    let (min, max) = pts
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    let span = (max - min).max(1.0);
    let step = rect.width() / (pts.len().max(2) - 1) as f32;
    let xy = |i: usize, v: f32| {
        egui::pos2(
            rect.left() + step * i as f32,
            rect.bottom() - ((v - min) / span) * (rect.height() - 6.0) - 3.0,
        )
    };

    let line: Vec<egui::Pos2> = pts.iter().enumerate().map(|(i, v)| xy(i, *v)).collect();
    if let Some(last) = line.last() {
        let mut fill = line.clone();
        fill.push(egui::pos2(last.x, rect.bottom()));
        fill.push(egui::pos2(rect.left(), rect.bottom()));
        ui.painter().add(egui::Shape::convex_polygon(
            fill,
            theme.text.with_alpha(12),
            Stroke::NONE,
        ));
    }
    for pair in line.windows(2) {
        ui.painter()
            .line_segment([pair[0], pair[1]], Stroke::new(1.6, theme.text_dim.c()));
    }
    if let Some(last) = line.last() {
        ui.painter().circle_filled(*last, 3.0, theme.text.c());
    }
}

fn history_widths(row_inner_w: f32) -> [f32; 5] {
    let gap = HOME_HISTORY_COL_GAP;
    let fixed = HOME_HISTORY_RESULT_W
        + HOME_HISTORY_ACC_W
        + HOME_HISTORY_MOVES_W
        + HOME_HISTORY_DATE_W
        + 4.0 * gap;
    let players_w = (row_inner_w - fixed).max(HOME_HISTORY_MIN_PLAYERS_W);
    [
        players_w,
        HOME_HISTORY_RESULT_W,
        HOME_HISTORY_ACC_W,
        HOME_HISTORY_MOVES_W,
        HOME_HISTORY_DATE_W,
    ]
}

/// Vertical centre of a history row cell.
fn row_centre(rect: egui::Rect) -> f32 {
    rect.center().y
}

fn history_header(ui: &mut egui::Ui, theme: &Theme) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), egui::Sense::hover());
    let widths = history_widths(width - 2.0 * TABLE_ROW_PAD_X);
    let mut x = rect.left() + TABLE_ROW_PAD_X;
    let y = row_centre(rect);
    let labels = ["Players", "Result", "Accuracy", "Moves", "Date"];
    for (label, col_w) in labels.into_iter().zip(widths) {
        ui.painter().text(
            egui::pos2(x, y),
            Align2::LEFT_CENTER,
            label,
            fonts::heading(HOME_TINY_SIZE),
            theme.text_dim.c(),
        );
        x += col_w + HOME_HISTORY_COL_GAP;
    }
}

fn players_line(game: &HomeGame) -> String {
    let side = |name: &str, elo: Option<i64>| match elo {
        Some(r) => format!("{name} {r}"),
        None => name.to_string(),
    };
    format!(
        "{} vs {}",
        side(&game.white, game.white_elo),
        side(&game.black, game.black_elo)
    )
}

fn history_row(
    ui: &mut egui::Ui,
    theme: &Theme,
    game: &HomeGame,
    pending_review: &mut Option<i64>,
) {
    widgets::table_row(ui, theme, |ui| {
        let rect = ui.max_rect();
        let widths = history_widths(rect.width());
        let cy = row_centre(rect);
        let painter = ui.painter();
        let mut x = rect.left();

        // Players: the time-control label above both names and ratings.
        painter.text(
            egui::pos2(x, cy - 10.0),
            Align2::LEFT_CENTER,
            game.clock_label(),
            fonts::prose(HOME_TINY_SIZE),
            theme.text_dim.c(),
        );
        painter.text(
            egui::pos2(x, cy + 8.0),
            Align2::LEFT_CENTER,
            players_line(game),
            fonts::prose(HOME_BODY_SIZE),
            theme.text.c(),
        );
        x += widths[0] + HOME_HISTORY_COL_GAP;

        // Result from the player's point of view.
        let (icon, colour, label) = match game.result_for_player() {
            PlayerResult::Win => ("result-win", theme.good.c(), "Win"),
            PlayerResult::Loss => ("result-loss", theme.bad.c(), "Loss"),
            PlayerResult::Draw => ("result-draw", theme.warn.c(), "Draw"),
            PlayerResult::Unknown => ("result-draw", theme.warn.c(), "-"),
        };
        let icon_rect = egui::Rect::from_center_size(egui::pos2(x + 8.0, cy), vec2(16.0, 16.0));
        crate::assets::icons::paint(ui, icon, icon_rect, colour);
        ui.painter().text(
            egui::pos2(x + 24.0, cy),
            Align2::LEFT_CENTER,
            label,
            fonts::prose(HOME_BODY_SIZE),
            theme.text.c(),
        );
        x += widths[1] + HOME_HISTORY_COL_GAP;

        // Accuracy: both numbers when reviewed, otherwise a Review link.
        match game.accuracy_pair() {
            Some((white, black)) => {
                ui.painter().text(
                    egui::pos2(x, cy),
                    Align2::LEFT_CENTER,
                    format!("{white:.1} / {black:.1}"),
                    fonts::mono(HOME_SMALL_SIZE),
                    theme.text.c(),
                );
            }
            None => {
                let btn_rect = egui::Rect::from_min_size(
                    egui::pos2(x, cy - 16.0),
                    vec2(widths[2], 32.0),
                );
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(btn_rect)
                        .layout(Layout::left_to_right(egui::Align::Center)),
                );
                if widgets::button(&mut child, theme, "Review", ButtonKind::Secondary).clicked() {
                    *pending_review = Some(game.id);
                }
            }
        }
        x += widths[2] + HOME_HISTORY_COL_GAP;

        ui.painter().text(
            egui::pos2(x, cy),
            Align2::LEFT_CENTER,
            game.moves_label(),
            fonts::prose(HOME_BODY_SIZE),
            theme.text_dim.c(),
        );
        x += widths[3] + HOME_HISTORY_COL_GAP;

        ui.painter().text(
            egui::pos2(x, cy),
            Align2::LEFT_CENTER,
            game.date_label(),
            fonts::prose(HOME_SMALL_SIZE),
            theme.text_dim.c(),
        );
    });
}

fn history_card(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &Theme,
    dash: Option<&HomeDashboard>,
) {
    let mut pending_review: Option<i64> = None;
    let mut go_accounts = false;
    widgets::card(ui, theme, 0.0, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Game History")
                    .font(fonts::heading(HOME_CARD_TITLE_SIZE))
                    .color(theme.text.c()),
            );
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, theme, "View all", ButtonKind::Ghost).clicked() {
                    go_accounts = true;
                }
            });
        });
        ui.add_space(8.0);
        let games = dash.map(|d| d.games.as_slice()).unwrap_or(&[]);
        if games.is_empty() {
            ui.label(
                RichText::new(if dash.is_some() {
                    "No games yet"
                } else {
                    "Loading games..."
                })
                .font(fonts::prose(HOME_BODY_SIZE))
                .color(theme.text_dim.c()),
            );
            return;
        }
        history_header(ui, theme);
        for game in games {
            history_row(ui, theme, game, &mut pending_review);
        }
    });
    if go_accounts {
        app.navigate(Route::Accounts, ui.ctx());
    }
    if let Some(id) = pending_review {
        open_review_game(app, id, ui.ctx());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::test_app;

    fn draw_once(app: &mut App) {
        let ctx = app.ctx.clone();
        let out = ctx.run_ui(Default::default(), |ui| draw(app, ui));
        out.drop_without_applying_deltas();
    }

    #[test]
    fn home_loads_and_draws_the_today_plan() {
        let mut app = test_app();
        app.route = Route::Home;
        draw_once(&mut app);
        assert!(app.today_ui.plan.is_some());
        assert!(app.today_ui.dash.is_some());
        assert!(app.today_ui.error.is_none(), "{:?}", app.today_ui.error);
        assert!(app.today_ui.perf_ready());
        // A second frame reuses the loaded plan instead of rebuilding it.
        let loaded = app.today_ui.loaded.clone();
        draw_once(&mut app);
        assert_eq!(app.today_ui.loaded, loaded);
    }

    #[test]
    fn an_empty_plan_draws_with_the_next_step_buttons() {
        let mut app = test_app();
        app.route = Route::Home;
        let day = crate::data::format_date(crate::data::now());
        app.today_ui.plan = Some(TodayPlan::default());
        app.today_ui.loaded = Some((app.active_profile, day));
        draw_once(&mut app);
        assert!(app.today_ui.perf_ready());
        assert!(app.review.is_none());
    }

    #[test]
    fn returning_home_marks_the_plan_stale() {
        let mut app = test_app();
        app.route = Route::Home;
        draw_once(&mut app);
        assert!(!app.today_ui.needs_sync);
        let ctx = app.ctx.clone();
        app.navigate(Route::Puzzles, &ctx);
        app.navigate(Route::Home, &ctx);
        assert!(app.today_ui.needs_sync);
    }

    #[test]
    fn today_actions_route_to_their_screens() {
        let mut app = test_app();
        let ctx = app.ctx.clone();
        app.route = Route::Home;
        start_action(
            &mut app,
            &TodayAction::ReviewRepertoire { line_id: 7 },
            &ctx,
        );
        assert_eq!(app.route, Route::Training);
        assert!(app.training.is_some());

        app.route = Route::Home;
        start_action(
            &mut app,
            &TodayAction::ReviewMistake { puzzle_id: 12 },
            &ctx,
        );
        assert_eq!(app.route, Route::Puzzles);

        app.route = Route::Home;
        start_action(
            &mut app,
            &TodayAction::PathwayTheme {
                theme: "fork".into(),
                band: Some(1),
            },
            &ctx,
        );
        assert_eq!(app.route, Route::Puzzles);

        app.route = Route::Home;
        start_action(&mut app, &TodayAction::PathwayEndgame, &ctx);
        assert_eq!(app.route, Route::Training);

        app.route = Route::Home;
        start_action(
            &mut app,
            &TodayAction::PathwayOpening {
                opening: "Sicilian".into(),
            },
            &ctx,
        );
        assert_eq!(app.route, Route::Training);
        assert!(app.training.is_some());

        app.route = Route::Home;
        start_action(&mut app, &TodayAction::ReviewGame { game_id: 42 }, &ctx);
        assert_eq!(app.route, Route::GameReview);
        let screen = app.review.as_ref().expect("review screen");
        assert_eq!(screen.selected, Some(42));
    }

    #[test]
    fn changing_the_time_box_rebuilds_and_saves_the_plan() {
        let mut app = test_app();
        let day = crate::data::format_date(crate::data::now());
        let profile = app.active_profile;
        let now = crate::data::now();
        let state = set_today_time_box(&mut app.db, profile, &day, TimeBox::Forty, now).unwrap();
        assert_eq!(state.plan.time_box, TimeBox::Forty);
        assert_eq!(state.day, day);
        let saved = app.db.load_today_plan(profile, &day).unwrap().unwrap();
        assert_eq!(saved.time_box, TimeBox::Forty);
        assert_eq!(app.db.today_time_box(profile).unwrap(), TimeBox::Forty);
        let streak = app.db.today_streak(profile, &day).unwrap();
        assert_eq!(state.streak, streak);
    }
}
