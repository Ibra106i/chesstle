//! Screen 1: Home dashboard.
//!
//! The Today plan comes first: a session built each day from capped due SRS
//! items, the next pathway nodes, a puzzle set on the weakest theme and one
//! unreviewed game. Below it are the review rail and the recent-games list.
//! Every figure here comes from the database through a worker; the screen
//! shows working state rather than invented data while a plan loads.

use egui::{Align2, CornerRadius, FontId, RichText, Stroke, vec2};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::jobs::Job;
use crate::learn::today::{Module, TimeBox, TodayAction, TodayItem, TodayPlan};
use crate::ui::screens::game_review::ReviewScreen;
use crate::ui::widgets::{self, ButtonKind};

/// One loaded plan snapshot: today's plan and the streak it implies.
struct TodayState {
    day: String,
    plan: TodayPlan,
    streak: u32,
}

/// State kept between frames for the Today panel.
#[derive(Default)]
pub struct TodayUi {
    pub plan: Option<TodayPlan>,
    pub streak: u32,
    pub error: Option<String>,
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
    Ok(TodayState {
        day: day.to_string(),
        plan,
        streak,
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
    Ok(TodayState {
        day: day.to_string(),
        plan,
        streak,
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
    Ok(TodayState {
        day: day.to_string(),
        plan,
        streak,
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
            if app.review.is_none() {
                app.review = Some(ReviewScreen::default());
            }
            if let Some(mut screen) = app.review.take() {
                screen.auto_selected = true;
                screen.open_game(app, *game_id);
                app.review = Some(screen);
            }
            app.navigate(Route::GameReview, ctx);
        }
    }
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    app.ensure_puzzle_pack();
    let day = crate::data::format_date(crate::data::now());
    poll_today(app, &day, ui.ctx());

    let theme = app.theme().clone();
    let name = app
        .active_profile()
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Player".into());

    page_header(
        ui,
        &theme,
        &format!("Welcome back, {name}"),
        "Your daily plan, then play, review and train from one place.",
        |ui| {
            if widgets::button_with_icon(ui, &theme, "play", "New game", ButtonKind::Primary)
                .clicked()
            {
                app.navigate(Route::LiveGame, ui.ctx());
            }
            if widgets::button_with_icon(ui, &theme, "sync", "Sync games", ButtonKind::Secondary)
                .clicked()
            {
                app.navigate(Route::Accounts, ui.ctx());
            }
        },
    );

    today_card(app, ui, &day);
    ui.add_space(widgets::GAP);

    // Two-column body: main column 2/3, rail 1/3, matching the reference grid.
    let total = ui.available_width();
    let rail_w = (total * 0.32).clamp(280.0, 380.0);
    let main_w = total - rail_w - widgets::GAP;

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(main_w);
            recent_games(app, ui);
        });

        ui.add_space(widgets::GAP);

        ui.vertical(|ui| {
            ui.set_width(rail_w);
            daily_puzzle(app, ui);
            ui.add_space(widgets::GAP);
            review_card(app, ui);
            ui.add_space(widgets::GAP);
            training_card(app, ui);
        });
    });
}

fn today_card(app: &mut App, ui: &mut egui::Ui, day: &str) {
    let theme = app.theme().clone();
    let mut pending_start: Option<TodayAction> = None;
    let mut pending_done: Option<String> = None;
    let mut pending_box: Option<TimeBox> = None;
    let mut pending_route: Option<Route> = None;
    let streak = app.today_ui.streak;
    let error = app.today_ui.error.clone();

    widgets::card(ui, &theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, &theme, "Today");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::chip(
                    ui,
                    &theme,
                    &if streak == 1 {
                        "1 day streak".to_string()
                    } else {
                        format!("{streak} day streak")
                    },
                    if streak > 0 {
                        theme.accent.c()
                    } else {
                        theme.text_dim.c()
                    },
                );
                // The time box is a selector, not a call to action: one
                // segmented control keeps the single primary for New game.
                let mut box_idx = app
                    .today_ui
                    .plan
                    .as_ref()
                    .and_then(|plan| TimeBox::ALL.iter().position(|b| *b == plan.time_box))
                    .unwrap_or(TimeBox::ALL.len() - 1);
                let labels: Vec<String> = TimeBox::ALL.iter().map(|b| b.label()).collect();
                let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                if widgets::segmented_width(
                    ui,
                    &theme,
                    egui::Id::unique("today-time-box"),
                    &label_refs,
                    &mut box_idx,
                    Some(230.0),
                ) {
                    pending_box = Some(TimeBox::ALL[box_idx]);
                }
            });
        });

        if let Some(message) = error {
            ui.add_space(8.0);
            ui.label(
                RichText::new(message)
                    .font(FontId::proportional(12.0))
                    .color(theme.bad.c()),
            );
            return;
        }

        let Some(plan) = app.today_ui.plan.clone() else {
            ui.add_space(10.0);
            ui.label(
                RichText::new("Building today's plan...")
                    .font(fonts::heading(14.0))
                    .color(theme.text_dim.c()),
            );
            return;
        };

        ui.add_space(8.0);
        let total = plan.total_steps();
        if total == 0 {
            ui.label(
                RichText::new("Nothing is due in today's plan yet.")
                    .font(fonts::heading(15.0))
                    .color(theme.text.c()),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Finish a lesson, review a game or practise a puzzle, and the next plan will pick it up.",
                )
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, &theme, "Open Learn", ButtonKind::Secondary).clicked() {
                    pending_route = Some(Route::LearnHome);
                }
                if widgets::button(ui, &theme, "Play a game", ButtonKind::Secondary).clicked() {
                    pending_route = Some(Route::LiveGame);
                }
            });
            return;
        }

        let done = plan.done_steps();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{done} of {total} steps done"))
                    .font(fonts::prose(12.0))
                    .color(theme.text_dim.c()),
            );
            if plan.is_complete() {
                widgets::chip(ui, &theme, "Plan complete", theme.good.c());
            }
        });
        ui.add_space(4.0);
        widgets::progress(ui, &theme, done as f32 / total as f32, 6.0);
        ui.add_space(10.0);

        for kind in Module::ALL {
            let Some(module) = plan.module(kind) else {
                continue;
            };
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(module.module.label())
                        .font(fonts::heading(13.0))
                        .color(theme.text.c()),
                );
                widgets::chip(
                    ui,
                    &theme,
                    &format!("{}/{}", module.done_steps(), module.total_steps()),
                    if module.is_done() {
                        theme.good.c()
                    } else {
                        theme.text_dim.c()
                    },
                );
            });
            ui.add_space(2.0);
            for item in &module.items {
                item_row(ui, &theme, item, &mut pending_start, &mut pending_done);
            }
            ui.add_space(8.0);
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
    if let Some(route) = pending_route {
        app.navigate(route, ui.ctx());
    }
}

fn item_row(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    item: &TodayItem,
    pending_start: &mut Option<TodayAction>,
    pending_done: &mut Option<String>,
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new(&item.title)
                    .font(FontId::proportional(12.5))
                    .color(if item.is_done() {
                        theme.text_dim.c()
                    } else {
                        theme.text.c()
                    }),
            );
            if !item.detail.is_empty() {
                ui.label(
                    RichText::new(&item.detail)
                        .font(FontId::proportional(10.5))
                        .color(theme.text_dim.c()),
                );
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if item.is_done() {
                widgets::chip(ui, theme, "Done", theme.good.c());
            } else {
                if widgets::button(ui, theme, "Mark done", ButtonKind::Ghost).clicked() {
                    *pending_done = Some(item.key.clone());
                }
                let label = if item.steps > 1 { "Start set" } else { "Start" };
                if widgets::button(ui, theme, label, ButtonKind::Secondary).clicked() {
                    *pending_start = Some(item.action.clone());
                }
            }
        });
    });
    widgets::divider(ui, theme);
}

fn rating_card(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let games = app
        .db
        .recent_games(app.active_profile, 12)
        .unwrap_or_default();

    widgets::card(ui, &theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, &theme, "Rating trend");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} games", games.len()))
                        .font(fonts::mono(10.5))
                        .color(theme.text_dim.c()),
                );
            });
        });
        ui.add_space(8.0);

        let points: Vec<f32> = games
            .iter()
            .rev()
            .filter_map(|g| g.player_rating())
            .map(|r| r as f32)
            .collect();

        let h = 54.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
        if points.len() < 2 {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Import games to build a rating trend",
                FontId::proportional(11.5),
                theme.text_dim.c(),
            );
        } else {
            sparkline(ui, &theme, rect, &points);
        }
    });
}

fn sparkline(ui: &egui::Ui, theme: &crate::theme::Theme, rect: egui::Rect, pts: &[f32]) {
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

fn daily_puzzle(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let count = app.db.puzzle_count().unwrap_or(0);
    widgets::card(ui, &theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, &theme, "Daily puzzle");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::chip(
                    ui,
                    &theme,
                    if count == 0 { "no bank" } else { "ready" },
                    theme.text_dim.c(),
                );
            });
        });
        ui.add_space(10.0);
        if count == 0 {
            ui.label(
                RichText::new("Puzzle bank not installed")
                    .font(fonts::heading(15.0))
                    .color(theme.text.c()),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Import the Lichess puzzle set to enable daily puzzles and theme training.",
                )
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
            );
        } else {
            ui.label(
                RichText::new(format!("{count} puzzles installed"))
                    .font(fonts::heading(15.0))
                    .color(theme.text.c()),
            );
        }
        ui.add_space(12.0);
        if widgets::button_with_icon(
            ui,
            &theme,
            "arrow-right",
            "Solve puzzle",
            ButtonKind::Secondary,
        )
        .clicked()
        {
            app.navigate(Route::Puzzles, ui.ctx());
        }
    });
}

fn review_card(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let pending = app.db.unreviewed_count(app.active_profile).unwrap_or(0);

    widgets::card(ui, &theme, 18.0, |ui| {
        widgets::section_label(ui, &theme, "Review queue");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(pending.to_string())
                    .font(fonts::mono(26.0))
                    .color(if pending > 0 {
                        theme.accent.c()
                    } else {
                        theme.text.c()
                    }),
            );
            ui.vertical(|ui| {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(if pending == 1 {
                        "game awaiting review"
                    } else {
                        "games awaiting review"
                    })
                    .font(FontId::proportional(12.0))
                    .color(theme.text_dim.c()),
                );
                ui.label(
                    RichText::new("Local engine only")
                        .font(FontId::proportional(10.5))
                        .color(theme.text_dim.c()),
                );
            });
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, &theme, "Open queue", ButtonKind::Secondary).clicked() {
                app.navigate(Route::ReviewQueue, ui.ctx());
            }
            if widgets::button(ui, &theme, "Insights", ButtonKind::Ghost).clicked() {
                app.navigate(Route::Insights, ui.ctx());
            }
        });
    });
}

fn training_card(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let courses = app.db.course_count(app.active_profile).unwrap_or(0);

    widgets::card(ui, &theme, 18.0, |ui| {
        widgets::section_label(ui, &theme, "Resume training");
        ui.add_space(8.0);
        ui.label(
            RichText::new(if courses == 0 {
                "No course yet"
            } else {
                "Course in progress"
            })
            .font(fonts::heading(15.0))
            .color(theme.text.c()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Openings, tactics, endgames and your personal pathway all live in Learn.",
            )
            .font(FontId::proportional(12.0))
            .color(theme.text_dim.c()),
        );
        ui.add_space(12.0);
        if widgets::button_with_icon(
            ui,
            &theme,
            "arrow-right",
            "Go to Learn",
            ButtonKind::Secondary,
        )
        .clicked()
        {
            app.navigate(Route::LearnHome, ui.ctx());
        }
    });
}

fn recent_games(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let games = app
        .db
        .recent_games(app.active_profile, 5)
        .unwrap_or_default();

    widgets::card(ui, &theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, &theme, "Recent games");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, &theme, "View archive", ButtonKind::Ghost).clicked() {
                    app.navigate(Route::Accounts, ui.ctx());
                }
            });
        });
        ui.add_space(6.0);

        if games.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new("No games stored yet")
                    .font(fonts::heading(14.0))
                    .color(theme.text.c()),
            );
            ui.add_space(3.0);
            ui.label(
                RichText::new(
                    "Play a bot, or link a Chess.com or Lichess account to import your history.",
                )
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
            );
            ui.add_space(10.0);
            if widgets::button(ui, &theme, "Link an account", ButtonKind::Secondary).clicked() {
                app.navigate(Route::Accounts, ui.ctx());
            }
            return;
        }

        for g in &games {
            ui.add_space(4.0);
            let (rect, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), 46.0), egui::Sense::click());
            if resp.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(8), theme.text.with_alpha(8));
            }
            ui.painter().text(
                rect.min + vec2(4.0, 15.0),
                Align2::LEFT_CENTER,
                format!("{} vs {}", g.white, g.black),
                FontId::proportional(13.0),
                theme.text.c(),
            );
            ui.painter().text(
                rect.min + vec2(4.0, 32.0),
                Align2::LEFT_CENTER,
                format!(
                    "{} · {} · {} moves",
                    g.opening.as_deref().unwrap_or("Unknown opening"),
                    g.time_control.as_deref().unwrap_or(&g.platform),
                    g.ply_count()
                ),
                FontId::proportional(10.5),
                theme.text_dim.c(),
            );
            ui.painter().text(
                egui::pos2(rect.right() - 4.0, rect.center().y),
                Align2::RIGHT_CENTER,
                g.result.as_deref().unwrap_or("*"),
                fonts::mono(12.0),
                theme.accent.c(),
            );
            if resp.clicked() {
                app.navigate(Route::GameReview, ui.ctx());
            }
            widgets::divider(ui, &theme);
        }
        ui.add_space(4.0);
        rating_card(app, ui);
    });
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
