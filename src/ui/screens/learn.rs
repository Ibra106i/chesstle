//! Learn hub (Step 10, F42/F47).
//!
//! One screen listing installed courses with progress, today's due reviews,
//! and the single most useful next lesson. Import and create entry points sit
//! in the header. All database and archive work runs off the UI thread.

use std::path::Path;

use egui::{FontId, RichText};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::data::courses::{CourseRow, ImportSummary, LessonRow};
use crate::jobs::Job;
use crate::learn::course::Course;
use crate::ui::screens::lesson;
use crate::ui::widgets::{self, ButtonKind};

#[derive(Clone, Default)]
struct LearnData {
    courses: Vec<CourseRow>,
    continue_item: Option<(CourseRow, LessonRow)>,
    due: Vec<(CourseRow, LessonRow)>,
}

/// Worker result for the expanded course's lesson list.
type LessonsJob = Job<Result<(i64, Vec<LessonRow>), String>>;

/// Screen state for the Learn hub.
#[derive(Default)]
pub struct LearnUi {
    loaded: bool,
    load_job: Option<Job<Result<LearnData, String>>>,
    pub courses: Vec<CourseRow>,
    pub continue_item: Option<(CourseRow, LessonRow)>,
    pub due: Vec<(CourseRow, LessonRow)>,
    pub expanded: Option<i64>,
    lessons: Vec<LessonRow>,
    lessons_job: Option<LessonsJob>,
    import_job: Option<Job<Result<Course, String>>>,
    save_job: Option<Job<Result<ImportSummary, String>>>,
    delete_job: Option<Job<Result<(), String>>>,
    deleted_id: Option<i64>,
    pub busy: Option<String>,
    pub error: Option<String>,
}

fn reload(app: &mut App) {
    app.learn_ui.loaded = false;
    let profile = app.active_profile;
    let now = crate::data::now();
    let job = app.db_job(move |db| {
        let courses = db
            .list_courses(profile)
            .map_err(|e| format!("Could not list courses: {e}"))?;
        let continue_item = db
            .continue_lesson(profile)
            .map_err(|e| format!("Could not find the next lesson: {e}"))?;
        let due = db
            .due_lessons(profile, now)
            .map_err(|e| format!("Could not list due lessons: {e}"))?;
        Ok(LearnData {
            courses,
            continue_item,
            due,
        })
    });
    app.learn_ui.load_job = Some(job);
}

fn open_course(app: &mut App, course_id: i64) {
    if app.learn_ui.expanded == Some(course_id) {
        app.learn_ui.expanded = None;
        app.learn_ui.lessons.clear();
        return;
    }
    app.learn_ui.expanded = Some(course_id);
    let profile = app.active_profile;
    let job = app.db_job(move |db| {
        let lessons = db
            .course_lessons(profile, course_id)
            .map_err(|e| format!("Could not load lessons: {e}"))?;
        Ok((course_id, lessons))
    });
    app.learn_ui.lessons_job = Some(job);
}

fn delete_course(app: &mut App, course_id: i64) {
    let profile = app.active_profile;
    app.learn_ui.error = None;
    let job = app.db_job(move |db| {
        db.delete_course(profile, course_id)
            .map(|_| ())
            .map_err(|e| format!("Could not delete the course: {e}"))
    });
    app.learn_ui.delete_job = Some(job);
    app.learn_ui.deleted_id = Some(course_id);
}

/// Keyboard actions for the Learn hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LearnKey {
    PlayNext,
    Pathway,
    Creator,
}

pub fn handle_shortcut(app: &mut App, key: LearnKey, ctx: &egui::Context) {
    match key {
        LearnKey::PlayNext => {
            if let Some((_, lesson)) = app.learn_ui.continue_item.clone() {
                lesson::open_lesson(app, lesson.id, ctx);
            } else if let Some((_, lesson)) = app.learn_ui.due.first().cloned() {
                lesson::open_lesson(app, lesson.id, ctx);
            } else if let Some(course) = app.learn_ui.courses.first()
                && let Ok(lessons) = app.db.course_lessons(app.active_profile, course.id)
                && let Some(lesson) = lessons.first()
            {
                lesson::open_lesson(app, lesson.id, ctx);
            }
        }
        LearnKey::Pathway => app.navigate(Route::PathwayMap, ctx),
        LearnKey::Creator => app.navigate(Route::CourseCreator, ctx),
    }
}

/// Start importing a `.course` archive from a path. Exposed for tests.
pub fn import_path(app: &mut App, path: &Path) {
    let path = path.to_path_buf();
    app.learn_ui.busy = Some("Checking course archive…".into());
    app.learn_ui.error = None;
    app.learn_ui.import_job = Some(app.io_job(move || {
        let bytes = std::fs::read(&path).map_err(|e| format!("Could not read the file: {e}"))?;
        Course::import(&bytes)
    }));
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    if !app.learn_ui.loaded && app.learn_ui.load_job.is_none() {
        let profile = app.active_profile;
        let now = crate::data::now();
        app.learn_ui.load_job = Some(app.db_job(move |db| {
            crate::learn::curriculum::ensure_curriculum(db, profile)?;
            crate::learn::tactics::ensure_tactics_curriculum(db, profile)?;
            crate::learn::middlegame::ensure_middlegame_curriculum(db, profile)?;
            let courses = db
                .list_courses(profile)
                .map_err(|e| format!("Could not list courses: {e}"))?;
            let continue_item = db
                .continue_lesson(profile)
                .map_err(|e| format!("Could not find the next lesson: {e}"))?;
            let due = db
                .due_lessons(profile, now)
                .map_err(|e| format!("Could not list due lessons: {e}"))?;
            Ok(LearnData {
                courses,
                continue_item,
                due,
            })
        }));
    }
    // Poll load job.
    if let Some(job) = app.learn_ui.load_job.as_mut()
        && let Some(result) = job.poll()
    {
        app.learn_ui.load_job = None;
        app.learn_ui.loaded = true;
        match result {
            Ok(data) => {
                app.learn_ui.courses = data.courses;
                app.learn_ui.continue_item = data.continue_item;
                app.learn_ui.due = data.due;
            }
            Err(e) => app.learn_ui.error = Some(e),
        }
    }
    // Poll an expanded course's lessons.
    if let Some(job) = app.learn_ui.lessons_job.as_mut()
        && let Some(result) = job.poll()
    {
        app.learn_ui.lessons_job = None;
        if let Ok((course_id, lessons)) = result
            && app.learn_ui.expanded == Some(course_id)
        {
            app.learn_ui.lessons = lessons;
        }
    }
    if let Some(job) = app.learn_ui.delete_job.as_mut()
        && let Some(result) = job.poll()
    {
        app.learn_ui.delete_job = None;
        let deleted_id = app.learn_ui.deleted_id.take();
        match result {
            Ok(()) => {
                if deleted_id.is_some() && app.learn_ui.expanded == deleted_id {
                    app.learn_ui.expanded = None;
                    app.learn_ui.lessons.clear();
                }
                reload(app);
            }
            Err(e) => app.learn_ui.error = Some(e),
        }
    }
    // Poll archive import and hand the validated course to the database.
    if let Some(job) = app.learn_ui.import_job.as_mut()
        && let Some(result) = job.poll()
    {
        app.learn_ui.import_job = None;
        match result {
            Ok(course) => {
                let profile = app.active_profile;
                app.learn_ui.busy = Some(format!("Installing {}…", course.title));
                app.learn_ui.save_job = Some(app.db_job(move |db| {
                    db.import_course(profile, &course)
                        .map_err(|e| format!("Could not store the course: {e}"))
                }));
            }
            Err(e) => {
                app.learn_ui.busy = None;
                app.learn_ui.error = Some(e);
            }
        }
    }
    if let Some(job) = app.learn_ui.save_job.as_mut()
        && let Some(result) = job.poll()
    {
        app.learn_ui.save_job = None;
        app.learn_ui.busy = None;
        match result {
            Ok(summary) => {
                app.toast(
                    format!(
                        "Imported {} {} ({} new, {} kept progress)",
                        summary.title, summary.version, summary.inserted, summary.kept_progress
                    ),
                    false,
                );
                let profile = app.active_profile;
                let now = crate::data::now();
                app.learn_ui.load_job = Some(app.db_job(move |db| {
                    crate::learn::curriculum::ensure_curriculum(db, profile)?;
                    crate::learn::tactics::ensure_tactics_curriculum(db, profile)?;
                    crate::learn::middlegame::ensure_middlegame_curriculum(db, profile)?;
                    let courses = db.list_courses(profile).map_err(|e| e.to_string())?;
                    let continue_item = db.continue_lesson(profile).map_err(|e| e.to_string())?;
                    let due = db.due_lessons(profile, now).map_err(|e| e.to_string())?;
                    Ok(LearnData {
                        courses,
                        continue_item,
                        due,
                    })
                }));
                app.learn_ui.loaded = false;
            }
            Err(e) => app.learn_ui.error = Some(e),
        }
    }

    let mut navigate: Option<Route> = None;
    let mut open_lesson_id: Option<i64> = None;
    let mut open_course_req: Option<i64> = None;
    let mut delete_course_id: Option<i64> = None;

    page_header(
        ui,
        &theme,
        "Learn",
        "Your installed courses, due reviews and the next lesson to play.",
        |ui| {
            if widgets::button(ui, &theme, "Create course", ButtonKind::Primary).clicked() {
                navigate = Some(Route::CourseCreator);
            }
            if widgets::button(ui, &theme, "Import .course", ButtonKind::Secondary).clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Chesstle course", &["course"])
                    .pick_file()
            {
                import_path(app, &path);
            }
            if widgets::button(ui, &theme, "Pathway", ButtonKind::Ghost).clicked() {
                navigate = Some(Route::PathwayMap);
            }
        },
    );

    if let Some(busy) = app.learn_ui.busy.clone() {
        ui.add_space(4.0);
        widgets::chip(ui, &theme, &busy, theme.accent.c());
        ui.add_space(8.0);
    }
    if let Some(err) = app.learn_ui.error.clone() {
        widgets::card(ui, &theme, 14.0, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(err).color(theme.bad.c()));
                if widgets::text_button(
                    ui,
                    &theme,
                    "Dismiss",
                    FontId::proportional(11.5),
                    theme.accent.c(),
                    false,
                )
                .clicked()
                {
                    app.learn_ui.error = None;
                }
            });
        });
        ui.add_space(widgets::GAP);
    }

    let total = ui.available_width();
    let rail_w = (total * 0.33).clamp(280.0, 380.0);
    let main_w = total - rail_w - widgets::GAP;

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(main_w);
            featured(app, ui, &theme, &mut open_lesson_id, &mut navigate);
            ui.add_space(widgets::GAP);
            course_list(
                app,
                ui,
                &theme,
                &mut open_lesson_id,
                &mut open_course_req,
                &mut delete_course_id,
                &mut navigate,
            );
        });
        ui.add_space(widgets::GAP);
        ui.vertical(|ui| {
            ui.set_width(rail_w);
            due_reviews(app, ui, &theme, &mut open_lesson_id);
            ui.add_space(widgets::GAP);
            other_learning(app, ui, &theme, &mut navigate);
        });
    });

    if let Some(id) = open_course_req {
        open_course(app, id);
    }
    if let Some(id) = delete_course_id {
        delete_course(app, id);
    }
    if let Some(id) = open_lesson_id {
        lesson::open_lesson(app, id, ui.ctx());
        return;
    }
    if let Some(route) = navigate {
        app.navigate(route, ui.ctx());
    }
}

fn featured(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    open_lesson_id: &mut Option<i64>,
    navigate: &mut Option<Route>,
) {
    widgets::card(ui, theme, 20.0, |ui| {
        widgets::section_label(ui, theme, "Continue");
        ui.add_space(8.0);
        if let Some((course, lesson)) = app.learn_ui.continue_item.clone() {
            let total = course.lesson_count.max(1) as f32;
            let done = course.completed_count as f32;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(&lesson.title)
                            .font(fonts::heading(21.0))
                            .color(theme.text.c()),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "{} · {} · {} of {} lessons complete",
                            course.title,
                            course.author,
                            course.completed_count,
                            course.lesson_count
                        ))
                        .font(FontId::proportional(12.5))
                        .color(theme.text_dim.c()),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, theme, "Play lesson", ButtonKind::Primary).clicked() {
                        *open_lesson_id = Some(lesson.id);
                    }
                });
            });
            ui.add_space(12.0);
            widgets::progress(ui, theme, done / total, 6.0);
        } else if app.learn_ui.courses.is_empty() {
            ui.label(
                RichText::new("No courses installed yet.")
                    .font(fonts::heading(18.0))
                    .color(theme.text.c()),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Import a .course file or build your own three-lesson course in the creator.",
                )
                .font(FontId::proportional(12.5))
                .color(theme.text_dim.c()),
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, theme, "Open Course Creator", ButtonKind::Primary).clicked()
                {
                    *navigate = Some(Route::CourseCreator);
                }
            });
        } else {
            ui.label(
                RichText::new("All lessons complete")
                    .font(fonts::heading(18.0))
                    .color(theme.text.c()),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Pick a lesson below to review it.")
                    .font(FontId::proportional(12.5))
                    .color(theme.text_dim.c()),
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn course_list(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    open_lesson_id: &mut Option<i64>,
    open_course: &mut Option<i64>,
    delete_course: &mut Option<i64>,
    navigate: &mut Option<Route>,
) {
    widgets::card(ui, theme, 18.0, |ui| {
        ui.horizontal(|ui| {
            widgets::section_label(ui, theme, "Installed courses");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::chip(
                    ui,
                    theme,
                    &format!("{} installed", app.learn_ui.courses.len()),
                    theme.text_dim.c(),
                );
            });
        });
        ui.add_space(10.0);
        if app.learn_ui.courses.is_empty() {
            ui.label(
                RichText::new(
                    "Courses you import or create appear here with progress and due counts.",
                )
                .font(FontId::proportional(12.0))
                .color(theme.text_dim.c()),
            );
            ui.add_space(10.0);
            if widgets::button(ui, theme, "Create a course", ButtonKind::Secondary).clicked() {
                *navigate = Some(Route::CourseCreator);
            }
            return;
        }
        let courses = app.learn_ui.courses.clone();
        for course in courses {
            let expanded = app.learn_ui.expanded == Some(course.id);
            let row = ui.horizontal(|ui| {
                let arrow = if expanded { "v" } else { ">" };
                if widgets::text_button(
                    ui,
                    theme,
                    &format!("{arrow} {}", course.title),
                    fonts::heading(13.0),
                    theme.text.c(),
                    expanded,
                )
                .clicked()
                {
                    *open_course = Some(course.id);
                }
                ui.label(
                    RichText::new(format!("{} · v{}", course.author, course.version))
                        .font(FontId::proportional(11.0))
                        .color(theme.text_dim.c()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, theme, "Delete", ButtonKind::Ghost).clicked() {
                        *delete_course = Some(course.id);
                    }
                    if course.due_count > 0 {
                        widgets::chip(
                            ui,
                            theme,
                            &format!("{} due", course.due_count),
                            theme.warn.c(),
                        );
                    }
                    widgets::chip(
                        ui,
                        theme,
                        &format!("{} / {}", course.completed_count, course.lesson_count),
                        theme.accent.c(),
                    );
                });
            });
            let _ = row;
            ui.add_space(6.0);
            let fraction = if course.lesson_count > 0 {
                course.completed_count as f32 / course.lesson_count as f32
            } else {
                0.0
            };
            widgets::progress(ui, theme, fraction, 5.0);
            if expanded {
                ui.add_space(8.0);
                if app.learn_ui.lessons.is_empty() {
                    ui.label(
                        RichText::new("Loading lessons…")
                            .font(FontId::proportional(11.5))
                            .color(theme.text_dim.c()),
                    );
                }
                let lessons = app.learn_ui.lessons.clone();
                for lesson in lessons {
                    ui.push_id(lesson.key.as_str(), |ui| {
                        ui.horizontal(|ui| {
                            let marker = if lesson.completed { "done" } else { "todo" };
                            let score = lesson
                                .completed
                                .then_some(lesson.score)
                                .flatten()
                                .map(|s| format!("  {s:.0}%"))
                                .unwrap_or_default();
                            ui.label(
                                RichText::new(format!(
                                    "{}  {}. {}  [{}]{}",
                                    marker,
                                    lesson.ordinal,
                                    lesson.title,
                                    lesson.kind.label(),
                                    score
                                ))
                                .font(FontId::proportional(12.0))
                                .color(if lesson.completed {
                                    theme.text_dim.c()
                                } else {
                                    theme.text.c()
                                }),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if widgets::button(ui, theme, "Play", ButtonKind::Secondary)
                                        .clicked()
                                    {
                                        *open_lesson_id = Some(lesson.id);
                                    }
                                },
                            );
                        });
                    });
                    ui.add_space(2.0);
                }
            }
            ui.add_space(10.0);
            widgets::divider(ui, theme);
            ui.add_space(8.0);
        }
    });
}

fn due_reviews(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    open_lesson_id: &mut Option<i64>,
) {
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Due reviews");
        ui.add_space(8.0);
        if app.learn_ui.due.is_empty() {
            ui.label(
                RichText::new("Nothing due right now.")
                    .font(FontId::proportional(12.0))
                    .color(theme.text_dim.c()),
            );
            return;
        }
        let due = app.learn_ui.due.clone();
        for (course, lesson) in due.iter().take(8) {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(&lesson.title)
                            .font(FontId::proportional(12.5))
                            .color(theme.text.c()),
                    );
                    ui.label(
                        RichText::new(&course.title)
                            .font(FontId::proportional(10.5))
                            .color(theme.text_dim.c()),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, theme, "Review", ButtonKind::Secondary).clicked() {
                        *open_lesson_id = Some(lesson.id);
                    }
                });
            });
            ui.add_space(6.0);
        }
        if due.len() > 8 {
            ui.label(
                RichText::new(format!("+ {} more due", due.len() - 8))
                    .font(FontId::proportional(11.0))
                    .color(theme.text_dim.c()),
            );
        }
    });
}

fn other_learning(
    app: &mut App,
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    navigate: &mut Option<Route>,
) {
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Also in Academy");
        ui.add_space(8.0);
        let entries = [
            (
                "Courses and lessons",
                "Courses, creator and lesson player",
                Route::LearnHome,
            ),
            (
                "Openings",
                "Library, explorer and line trainer",
                Route::Training,
            ),
            (
                "Endgame drills",
                "Syzygy-backed convert and defend",
                Route::Training,
            ),
            (
                "Pathway",
                "Built from your reviewed games",
                Route::PathwayMap,
            ),
        ];
        for (title, desc, route) in entries {
            let resp = widgets::selectable_row(ui, theme, false, title);
            if resp.clicked() {
                *navigate = Some(route);
            }
            ui.label(
                RichText::new(desc)
                    .font(FontId::proportional(10.5))
                    .color(theme.text_dim.c()),
            );
            ui.add_space(6.0);
        }
    });
    let _ = app;
}
