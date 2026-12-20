//! Learn hub (Step 10, F42/F47).
//!
//! Full-bleed split layout: the shared live-size board beside one side panel.
//! The panel carries the instructor line, a vertical zig-zag progress map
//! built from the existing pathway graph (falling back to the active course's
//! lessons while the pathway is empty), and the bottom action row with the
//! lesson-list button and the single green Next Lesson action. The list button
//! swaps the panel to the full course and lesson list with import/create.
//! All database and archive work runs off the UI thread.

use std::cmp::Ordering;
use std::path::Path;

use egui::{
    Align, Align2, CornerRadius, FontId, Layout, RichText, Sense, Stroke, Ui, pos2, vec2,
};

use crate::app::{App, Route};
use crate::assets::{fonts, icons};
use crate::assets::pieces::PieceArt;
use crate::data::courses::{CourseRow, ImportSummary, LessonRow};
use crate::data::pathway::{PathwayGraph, PathwayNodeRow};
use crate::jobs::Job;
use crate::learn::course::{Course, LessonKind};
use crate::learn::pathway::NodeKind;
use crate::theme::{
    PATH_AMP, PATH_EDGE_PAD, PATH_LABEL_GAP, PATH_LABEL_SIZE, PATH_LINE_W, PATH_NODE,
    PATH_NODE_ICON, PATH_NODE_RADIUS, PATH_RING_W, PATH_ROW_H, SPLIT_AVATAR, SPLIT_AVATAR_GAP,
    SPLIT_BUBBLE_PAD_X, SPLIT_BUBBLE_PAD_Y,
    SPLIT_BUBBLE_RADIUS, SPLIT_FOOTER_GAP, SPLIT_FOOTER_H, SPLIT_SECTION_GAP, SPLIT_SECTION_H,
    SPLIT_SMALL_SIZE, Theme,
};
use crate::ui::board::{self, BoardState};
use crate::ui::screens::lesson;
use crate::ui::screens::pathway::decode_payload;
use crate::ui::split;
use crate::ui::widgets::{self, ButtonKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PathState {
    Completed,
    Current,
    Upcoming,
}

#[derive(Clone, Debug)]
enum LearnOpen {
    Lesson(i64),
    LessonKey(String),
    Puzzles {
        theme: Option<String>,
        band: Option<usize>,
    },
    Mistakes {
        theme: Option<String>,
    },
    Endgame,
    Openings,
    None,
}

#[derive(Clone, Debug)]
struct LearnPathNode {
    key: String,
    title: String,
    icon: &'static str,
    state: PathState,
    locked: bool,
    skipped: bool,
    open: LearnOpen,
}

#[derive(Clone, Debug, Default)]
struct LearnPath {
    nodes: Vec<LearnPathNode>,
    current: Option<usize>,
    focus: Option<usize>,
    section: String,
    bubble: Option<String>,
}

#[derive(Clone, Default)]
struct LearnData {
    courses: Vec<CourseRow>,
    continue_item: Option<(CourseRow, LessonRow)>,
    due: Vec<(CourseRow, LessonRow)>,
    path: LearnPath,
    preview_fen: Option<String>,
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
    path: LearnPath,
    preview_fen: Option<String>,
    list_open: bool,
    scroll_to_current: bool,
    board: BoardState,
    pieces: PieceArt,
    pieces_revision: Option<u64>,
    key_job: Option<Job<Result<Option<i64>, String>>>,
    notice: Option<String>,
}

#[derive(Default)]
struct Actions {
    open_lesson: Option<i64>,
    open_key: Option<String>,
    navigate: Option<Route>,
    open_course: Option<i64>,
    delete_course: Option<i64>,
    import_clicked: bool,
    next_clicked: bool,
    tab: Option<usize>,
    start_puzzles: Option<(Option<String>, Option<usize>)>,
    mistake_theme: Option<String>,
    open_endgames: bool,
    open_openings: bool,
}

fn lesson_icon(kind: LessonKind) -> &'static str {
    match kind {
        LessonKind::Read => "route-learn",
        LessonKind::WatchLine => "lesson-watch",
        LessonKind::FindMove => "lesson-find",
        LessonKind::PlayItOut => "flag",
        LessonKind::FindPlan => "bulb",
        LessonKind::Quiz => "lesson-quiz",
    }
}

fn node_kind_icon(kind: &str) -> &'static str {
    match NodeKind::from_key(kind) {
        Some(NodeKind::Opening) => "route-pathway",
        Some(NodeKind::Tactic) => "route-puzzles",
        Some(NodeKind::Mistake) => "flag",
        Some(NodeKind::Endgame) => "route-training",
        Some(NodeKind::Middlegame) | None => "route-lesson",
    }
}

fn section_for_kind(kind: &str) -> &'static str {
    match NodeKind::from_key(kind) {
        Some(NodeKind::Opening) => "Openings",
        Some(NodeKind::Tactic) => "Tactics",
        Some(NodeKind::Mistake) => "Mistakes",
        Some(NodeKind::Endgame) => "Endgames",
        Some(NodeKind::Middlegame) => "Middlegame",
        None => "Pathway",
    }
}

/// Build the panel progress map from existing pathway data, or from the
/// active course's lessons while the pathway graph is still empty (the graph
/// is only generated after reviewed games are profiled).
#[allow(clippy::too_many_arguments)]
fn build_path(
    db: &crate::data::Db,
    profile: i64,
    courses: &[CourseRow],
    continue_item: Option<&(CourseRow, LessonRow)>,
) -> Result<(LearnPath, Option<String>), String> {
    let graph = db
        .pathway_graph(profile)
        .map_err(|e| format!("Could not read the pathway: {e}"))?;
    if !graph.nodes.is_empty() {
        return build_graph_path(db, profile, &graph);
    }
    build_course_path(db, profile, courses, continue_item)
}

fn build_graph_path(
    db: &crate::data::Db,
    profile: i64,
    graph: &PathwayGraph,
) -> Result<(LearnPath, Option<String>), String> {
    let lesson_ids = db
        .lesson_ids_by_key(profile)
        .map_err(|e| format!("Could not map lesson keys: {e}"))?;
    let mut rows: Vec<&PathwayNodeRow> = graph.nodes.iter().collect();
    rows.sort_by(|a, b| {
        (a.layer, a.sort_order, a.id)
            .partial_cmp(&(b.layer, b.sort_order, b.id))
            .unwrap_or(Ordering::Equal)
    });
    let mut nodes = Vec::with_capacity(rows.len());
    let mut current: Option<usize> = None;
    let mut section = String::from("Pathway");
    let mut bubble: Option<String> = None;
    for (idx, node) in rows.iter().enumerate() {
        let payload = node
            .payload_json
            .as_deref()
            .map(decode_payload)
            .unwrap_or_default();
        let open = match payload.role.as_str() {
            "lesson" | "middlegame" => {
                let key = payload.lesson_key.clone().unwrap_or_default();
                if key.is_empty() {
                    LearnOpen::None
                } else if let Some(&id) = lesson_ids.get(&key) {
                    LearnOpen::Lesson(id)
                } else {
                    LearnOpen::LessonKey(key)
                }
            }
            "puzzles" => LearnOpen::Puzzles {
                theme: payload.theme.clone(),
                band: payload.band,
            },
            "mistakes" => LearnOpen::Mistakes {
                theme: payload.theme.clone(),
            },
            "endgame" => LearnOpen::Endgame,
            "opening_line" | "opening_test" => LearnOpen::Openings,
            _ => LearnOpen::None,
        };
        let is_mastered = node.state == "mastered";
        let is_locked = node.state == "locked";
        let available_here = !is_mastered && !is_locked && !node.skipped && current.is_none();
        let state = if is_mastered {
            PathState::Completed
        } else if available_here {
            current = Some(idx);
            section = section_for_kind(&node.kind).to_string();
            bubble = payload
                .reason
                .clone()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    let title = node.title.trim();
                    (!title.is_empty()).then(|| format!("Next: {title}"))
                });
            PathState::Current
        } else {
            PathState::Upcoming
        };
        nodes.push(LearnPathNode {
            key: node.source_key.clone(),
            title: node.title.clone(),
            icon: node_kind_icon(&node.kind),
            state,
            locked: is_locked,
            skipped: node.skipped,
            open,
        });
    }
    let focus = current.or_else(|| {
        nodes
            .iter()
            .rposition(|n| n.state == PathState::Completed)
            .or_else(|| (!nodes.is_empty()).then_some(nodes.len() - 1))
    });
    Ok((
        LearnPath {
            nodes,
            current,
            focus,
            section,
            bubble,
        },
        None,
    ))
}

fn build_course_path(
    db: &crate::data::Db,
    profile: i64,
    courses: &[CourseRow],
    continue_item: Option<&(CourseRow, LessonRow)>,
) -> Result<(LearnPath, Option<String>), String> {
    let course = continue_item
        .map(|(c, _)| c.clone())
        .or_else(|| courses.first().cloned());
    let Some(course) = course else {
        return Ok((
            LearnPath {
                section: String::new(),
                ..Default::default()
            },
            None,
        ));
    };
    let lessons = db
        .course_lessons(profile, course.id)
        .map_err(|e| format!("Could not load lessons: {e}"))?;
    let mut nodes = Vec::with_capacity(lessons.len());
    let mut current: Option<usize> = None;
    for lesson in &lessons {
        let state = if lesson.completed {
            PathState::Completed
        } else if current.is_none() {
            current = Some(nodes.len());
            PathState::Current
        } else {
            PathState::Upcoming
        };
        nodes.push(LearnPathNode {
            key: lesson.key.clone(),
            title: lesson.title.clone(),
            icon: lesson_icon(lesson.kind),
            state,
            locked: false,
            skipped: false,
            open: LearnOpen::Lesson(lesson.id),
        });
    }
    let focus = current.or_else(|| nodes.len().checked_sub(1));
    let current_lesson = current
        .and_then(|i| lessons.get(i))
        .or_else(|| continue_item.map(|(_, l)| l))
        .or_else(|| lessons.last());
    let preview_fen = current_lesson.and_then(|l| l.payload.fen.clone());
    let intro = current_lesson
        .map(|l| l.payload.intro.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let d = course.description.trim().to_string();
            (!d.is_empty()).then_some(d)
        });
    Ok((
        LearnPath {
            nodes,
            current,
            focus,
            section: course.title.clone(),
            bubble: intro,
        },
        preview_fen,
    ))
}

fn load_data(db: &crate::data::Db, profile: i64, now: i64) -> Result<LearnData, String> {
    crate::learn::starter::install_starter_courses(db, profile)?;
    let courses = db
        .list_courses(profile)
        .map_err(|e| format!("Could not list courses: {e}"))?;
    let continue_item = db
        .continue_lesson(profile)
        .map_err(|e| format!("Could not find the next lesson: {e}"))?;
    let due = db
        .due_lessons(profile, now)
        .map_err(|e| format!("Could not list due lessons: {e}"))?;
    let (path, preview_fen) = build_path(db, profile, &courses, continue_item.as_ref())?;
    Ok(LearnData {
        courses,
        continue_item,
        due,
        path,
        preview_fen,
    })
}

fn spawn_load(app: &mut App) {
    let profile = app.active_profile;
    let now = crate::data::now();
    app.learn_ui.loaded = false;
    app.learn_ui.load_job = Some(app.db_job(move |db| load_data(db, profile, now)));
}

fn reload(app: &mut App) {
    app.learn_ui.loaded = false;
    app.learn_ui.load_job = None;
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

/// Shared top-level tab strip for the combined Learn tab: the Learn hub and
/// the Openings / Endgames / Vision training screens live under one rail tab.
/// `selected` is 0 for Learn, 1 Openings, 2 Endgames, 3 Vision. Returns the
/// newly clicked index when the selection changes.
pub fn draw_learn_tabs(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    selected: usize,
) -> Option<usize> {
    let mut index = selected.min(3);
    let changed = widgets::segmented(
        ui,
        theme,
        egui::Id::unique("learn-tabs"),
        &["Learn", "Openings", "Endgames", "Vision"],
        &mut index,
    );
    changed.then_some(index)
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    if !app.learn_ui.loaded && app.learn_ui.load_job.is_none() {
        spawn_load(app);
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
                app.learn_ui.path = data.path;
                app.learn_ui.preview_fen = data.preview_fen;
                app.learn_ui.scroll_to_current = true;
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
                reload(app);
            }
            Err(e) => app.learn_ui.error = Some(e),
        }
    }
    if let Some(job) = app.learn_ui.key_job.as_mut()
        && let Some(result) = job.poll()
    {
        app.learn_ui.key_job = None;
        match result {
            Ok(Some(id)) => lesson::open_lesson(app, id, ui.ctx()),
            Ok(None) => {
                app.learn_ui.notice = Some(
                    "The lesson for this step is not installed yet. Open the lesson list to install the bundled courses."
                        .into(),
                );
            }
            Err(e) => app.learn_ui.notice = Some(e),
        }
    }
    let board_theme = app.board_theme();
    let mut state = std::mem::take(&mut app.learn_ui);
    board::sync_pieces(&mut state.pieces, &mut state.pieces_revision, app);

    let window = ui.ctx().content_rect();
    let area = ui.available_rect_before_wrap();
    let geo = split::geometry(window, area);

    let game = state
        .preview_fen
        .as_deref()
        .and_then(|fen| crate::chess_core::Game::from_fen(fen).ok())
        .unwrap_or_else(crate::chess_core::Game::new);
    let mut board_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("learn-board")
            .max_rect(geo.board_rect)
            .layout(Layout::top_down(egui::Align::Min)),
    );
    board_ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let overlay = board::BoardOverlay::default();
    let _ = board::show(
        &mut board_ui,
        &board_theme,
        &mut state.pieces,
        &game,
        false,
        geo.board_side,
        &mut state.board,
        &overlay,
        board::Mode::Locked,
    );

    let mut actions = Actions::default();
    if !geo.collapsed {
        split::panel(ui, &theme, geo.panel_rect, "learn-panel", |pui, inner| {
            if state.list_open {
                draw_list(pui, inner, &theme, &mut state, &mut actions);
            } else {
                draw_panel(pui, inner, &theme, &mut state, &mut actions);
            }
        });
    }

    app.learn_ui = state;

    if actions.next_clicked {
        if let Some((_, lesson)) = app.learn_ui.continue_item.clone() {
            lesson::open_lesson(app, lesson.id, ui.ctx());
            return;
        }
        app.learn_ui.list_open = true;
    }
    if let Some(index) = actions.tab
        && index > 0
    {
        crate::ui::screens::training::select_tab(app, index - 1);
        app.navigate(Route::Training, ui.ctx());
        return;
    }
    if actions.import_clicked
        && let Some(path) = rfd::FileDialog::new()
            .add_filter("Chesstle course", &["course"])
            .pick_file()
    {
        import_path(app, &path);
    }
    if let Some(id) = actions.open_course {
        open_course(app, id);
    }
    if let Some(id) = actions.delete_course {
        delete_course(app, id);
    }
    if let Some((theme_slug, band)) = actions.start_puzzles {
        app.puzzles_ui.start_from_pathway(theme_slug, band);
        app.navigate(Route::Puzzles, ui.ctx());
        return;
    }
    if let Some(theme_slug) = actions.mistake_theme {
        app.puzzles_ui.request_mistake_theme(Some(theme_slug));
        app.puzzles_ui.start_from_pathway(None, None);
        app.navigate(Route::Puzzles, ui.ctx());
        return;
    }
    if actions.open_endgames {
        crate::ui::screens::training::open_endgames(app);
        app.navigate(Route::Training, ui.ctx());
        return;
    }
    if actions.open_openings {
        crate::ui::screens::training::open_openings(app);
        app.navigate(Route::Training, ui.ctx());
        return;
    }
    if let Some(key) = actions.open_key {
        let profile = app.active_profile;
        app.learn_ui.key_job = Some(app.db_job(move |db| {
            crate::learn::starter::install_starter_courses(db, profile)?;
            let ids = db
                .lesson_ids_by_key(profile)
                .map_err(|e| format!("Could not map lesson keys: {e}"))?;
            Ok(ids.get(&key).copied())
        }));
        return;
    }
    if let Some(id) = actions.open_lesson {
        lesson::open_lesson(app, id, ui.ctx());
        return;
    }
    if let Some(route) = actions.navigate {
        app.navigate(route, ui.ctx());
    }
}

fn draw_panel(
    ui: &mut Ui,
    _inner: egui::Rect,
    theme: &Theme,
    state: &mut LearnUi,
    actions: &mut Actions,
) {
    split::panel_header(ui, theme, "route-learn", "Learn");
    ui.add_space(SPLIT_SECTION_GAP);

    if let Some(notice) = state.notice.clone() {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(notice)
                    .font(FontId::proportional(SPLIT_SMALL_SIZE))
                    .color(theme.warn.c()),
            );
        });
        ui.add_space(SPLIT_SECTION_GAP);
    }

    let bubble_text = state.path.bubble.clone().filter(|s| !s.trim().is_empty());
    if let Some(text) = bubble_text {
        instructor_bubble(ui, theme, &text);
        ui.add_space(SPLIT_SECTION_GAP);
    }

    let fluid = SPLIT_SECTION_H + 4.0 + SPLIT_FOOTER_GAP + SPLIT_FOOTER_H;
    let map_h = (ui.available_height() - fluid).max(PATH_ROW_H);
    let map_w = ui.available_width();
    let mut clicked_node: Option<usize> = None;
    ui.allocate_ui_with_layout(vec2(map_w, map_h), Layout::top_down(Align::Min), |ui| {
        egui::ScrollArea::vertical()
            .id_salt("learn-path")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                clicked_node = draw_path(ui, theme, &state.path, &mut state.scroll_to_current);
            });
    });
    if let Some(idx) = clicked_node
        && let Some(node) = state.path.nodes.get(idx).cloned()
    {
        apply_node_open(state, &node, actions);
    }
    ui.add_space(4.0);
    if !state.path.section.is_empty() {
        widgets::section_label(ui, theme, &state.path.section);
    } else {
        ui.add_space(SPLIT_SECTION_H - 4.0);
    }
    ui.add_space(SPLIT_FOOTER_GAP);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = SPLIT_FOOTER_GAP;
        let list_resp = widgets::icon_button(ui, theme, "list", "All lessons and courses", ButtonKind::Secondary);
        if list_resp.clicked() {
            state.list_open = true;
            state.notice = None;
        }
        let width = (ui.available_width()).max(120.0);
        if widgets::wide_button(
            ui,
            theme,
            None,
            "Next Lesson",
            ButtonKind::Primary,
            width,
            SPLIT_FOOTER_H,
        )
        .clicked()
        {
            actions.next_clicked = true;
        }
    });
}

fn instructor_bubble(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = SPLIT_AVATAR_GAP;
        let (avatar_rect, _) =
            ui.allocate_exact_size(vec2(SPLIT_AVATAR, SPLIT_AVATAR), Sense::hover());
        let painter = ui.painter_at(avatar_rect);
        painter.circle_filled(avatar_rect.center(), SPLIT_AVATAR * 0.5, theme.surface_2.c());
        painter.circle_stroke(
            avatar_rect.center(),
            SPLIT_AVATAR * 0.5,
            Stroke::new(1.0, theme.border.c()),
        );
        let icon_rect = egui::Rect::from_center_size(avatar_rect.center(), vec2(18.0, 18.0));
        icons::paint(ui, "route-learn", icon_rect, theme.accent.c());

        let avail = (ui.available_width()).max(80.0);
        let frame = egui::Frame::NONE
            .fill(theme.surface_2.c())
            .stroke(Stroke::new(1.0, theme.border.c()))
            .corner_radius(CornerRadius::same(SPLIT_BUBBLE_RADIUS as u8))
            .inner_margin(egui::Margin::symmetric(
                SPLIT_BUBBLE_PAD_X as i8,
                SPLIT_BUBBLE_PAD_Y as i8,
            ));
        frame.show(ui, |ui| {
            let text_w = (avail - SPLIT_BUBBLE_PAD_X * 2.0 - 4.0).max(40.0);
            ui.set_max_width(text_w);
            ui.add(
                egui::Label::new(
                    RichText::new(shorten(text, 150))
                        .font(fonts::prose(12.0))
                        .color(theme.text.c()),
                )
                .wrap(),
            );
        });
    });
}

fn shorten(text: &str, max_chars: usize) -> String {
    let clean: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max_chars {
        return clean;
    }
    let mut out: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(3)).collect();
    out.push_str("...");
    out
}

fn draw_path(
    ui: &mut Ui,
    theme: &Theme,
    path: &LearnPath,
    scroll_to_current: &mut bool,
) -> Option<usize> {
    if path.nodes.is_empty() {
        ui.add_space(12.0);
        ui.label(
            RichText::new("No lessons installed yet. Open the lesson list to import or create a course.")
                .font(fonts::prose(12.0))
                .color(theme.text_dim.c()),
        );
        return None;
    }
    let width = ui.available_width();
    let total_h = PATH_EDGE_PAD * 2.0 + path.nodes.len() as f32 * PATH_ROW_H;
    let (block, _) = ui.allocate_exact_size(vec2(width, total_h), Sense::hover());
    let center_x = block.center().x;
    let painter = ui.painter_at(block);
    let mut clicked: Option<usize> = None;

    let mut centers = Vec::with_capacity(path.nodes.len());
    for idx in 0..path.nodes.len() {
        let cy = block.top() + PATH_EDGE_PAD + idx as f32 * PATH_ROW_H + PATH_NODE * 0.5;
        let offset = if idx % 2 == 0 { -PATH_AMP } else { PATH_AMP };
        centers.push(pos2(center_x + offset, cy));
    }

    // Thin connecting line runs behind the nodes.
    for idx in 1..path.nodes.len() {
        let colour = if path.nodes[idx].state == PathState::Completed {
            theme.accent.c()
        } else {
            theme.border.c()
        };
        painter.line_segment(
            [centers[idx - 1], centers[idx]],
            Stroke::new(PATH_LINE_W, colour),
        );
    }

    for (idx, node) in path.nodes.iter().enumerate() {
        let center = centers[idx];
        let rect = egui::Rect::from_center_size(center, vec2(PATH_NODE, PATH_NODE));
        let response = ui.interact(rect, ui.scope_id().with(("learn-node", idx)), Sense::click());
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let radius = CornerRadius::same(PATH_NODE_RADIUS as u8);
        let (fill, icon_colour, border) = match node.state {
            PathState::Completed => (theme.accent.c(), theme.on_accent(), None),
            PathState::Current => (
                theme.accent.c(),
                theme.on_accent(),
                Some(Stroke::new(PATH_RING_W, theme.accent_highlight.c())),
            ),
            PathState::Upcoming => (
                if response.hovered() {
                    theme.surface_3.c()
                } else {
                    theme.surface_2.c()
                },
                theme.text_dim.c(),
                Some(Stroke::new(1.0, theme.border.c())),
            ),
        };
        painter.rect_filled(rect, radius, fill);
        if let Some(stroke) = border {
            if node.state == PathState::Current {
                painter.rect_stroke(rect.expand(2.0), radius, stroke, egui::StrokeKind::Outside);
            } else {
                painter.rect_stroke(rect, radius, stroke, egui::StrokeKind::Inside);
            }
        }
        let icon_name = if node.state == PathState::Completed {
            "check"
        } else {
            node.icon
        };
        let icon_rect = egui::Rect::from_center_size(center, vec2(PATH_NODE_ICON, PATH_NODE_ICON));
        icons::paint(ui, icon_name, icon_rect, icon_colour);

        // Title label sits on the open side of the zig-zag.
        let label_colour = match node.state {
            PathState::Current => theme.text.c(),
            _ => theme.text_dim.c(),
        };
        let label = truncate_chars(&node.title, 22);
        if idx % 2 == 0 {
            let lx = rect.right() + PATH_LABEL_GAP;
            painter.text(
                pos2(lx, center.y),
                Align2::LEFT_CENTER,
                label,
                fonts::prose(PATH_LABEL_SIZE),
                label_colour,
            );
        } else {
            let lx = rect.left() - PATH_LABEL_GAP;
            painter.text(
                pos2(lx, center.y),
                Align2::RIGHT_CENTER,
                label,
                fonts::prose(PATH_LABEL_SIZE),
                label_colour,
            );
        }

        if node.state == PathState::Current {
            response.clone().on_hover_ui(|ui| {
                ui.label(RichText::new("Next").font(fonts::heading(12.0)).color(theme.text.c()));
                ui.label(
                    RichText::new(&node.title)
                        .font(FontId::proportional(11.0))
                        .color(theme.text_dim.c()),
                );
            });
        } else {
            response.clone().on_hover_text(&node.title);
        }
        if response.clicked() {
            clicked = Some(idx);
        }
    }

    if *scroll_to_current
        && let Some(idx) = path.focus
        && let Some(center) = centers.get(idx)
    {
        let target = egui::Rect::from_center_size(*center, vec2(width, PATH_ROW_H));
        ui.scroll_to_rect(target, Some(Align::Center));
        *scroll_to_current = false;
    }
    clicked
}

fn apply_node_open(state: &mut LearnUi, node: &LearnPathNode, actions: &mut Actions) {
    if node.skipped {
        state.notice = Some("This step is skipped. Unskip it in the Pathway Map to open it.".into());
        return;
    }
    if node.locked {
        state.notice = Some(
            "This step stays locked until the step before it is mastered.".into(),
        );
        return;
    }
    state.notice = None;
    match node.open.clone() {
        LearnOpen::Lesson(id) => actions.open_lesson = Some(id),
        LearnOpen::LessonKey(key) => actions.open_key = Some(key),
        LearnOpen::Puzzles { theme, band } => actions.start_puzzles = Some((theme, band)),
        LearnOpen::Mistakes { theme } => actions.mistake_theme = Some(theme.unwrap_or_default()),
        LearnOpen::Endgame => actions.open_endgames = true,
        LearnOpen::Openings => actions.open_openings = true,
        LearnOpen::None => {
            state.notice = Some("This step has no trainer attached yet.".into());
        }
    }
}

fn draw_list(
    ui: &mut Ui,
    _inner: egui::Rect,
    theme: &Theme,
    state: &mut LearnUi,
    actions: &mut Actions,
) {
    ui.horizontal(|ui| {
        split::panel_header(ui, theme, "list", "Lessons");
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if widgets::text_button(
            ui,
            theme,
            "Back",
            fonts::heading(12.0),
            theme.text_dim.c(),
            false,
        )
        .clicked()
        {
            state.list_open = false;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::button(ui, theme, "Import .course", ButtonKind::Secondary).clicked() {
                actions.import_clicked = true;
            }
            if widgets::button(ui, theme, "Create course", ButtonKind::Secondary).clicked() {
                actions.navigate = Some(Route::CourseCreator);
            }
        });
    });
    ui.add_space(6.0);
    if let Some(index) = draw_learn_tabs(ui, theme, 0)
        && index > 0
    {
        actions.tab = Some(index);
        return;
    }
    ui.add_space(6.0);

    if let Some(busy) = state.busy.clone() {
        widgets::chip(ui, theme, &busy, theme.accent.c());
        ui.add_space(4.0);
    }
    if let Some(err) = state.error.clone() {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(err)
                    .font(FontId::proportional(SPLIT_SMALL_SIZE))
                    .color(theme.bad.c()),
            );
            if widgets::text_button(
                ui,
                theme,
                "Dismiss",
                FontId::proportional(11.0),
                theme.accent.c(),
                false,
            )
            .clicked()
            {
                state.error = None;
            }
        });
        ui.add_space(4.0);
    }

    egui::ScrollArea::vertical()
        .id_salt("learn-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !state.due.is_empty() {
                widgets::section_label(ui, theme, "Due reviews");
                ui.add_space(4.0);
                let due = state.due.clone();
                for (course, lesson) in due.iter().take(8) {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(&lesson.title)
                                    .font(FontId::proportional(12.0))
                                    .color(theme.text.c()),
                            );
                            ui.label(
                                RichText::new(&course.title)
                                    .font(FontId::proportional(10.5))
                                    .color(theme.text_dim.c()),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(ui, theme, "Review", ButtonKind::Secondary)
                                .clicked()
                            {
                                actions.open_lesson = Some(lesson.id);
                            }
                        });
                    });
                    ui.add_space(4.0);
                }
                ui.add_space(6.0);
                widgets::divider(ui, theme);
                ui.add_space(8.0);
            }

            widgets::section_label(ui, theme, "Installed courses");
            ui.add_space(6.0);
            if state.courses.is_empty() {
                ui.label(
                    RichText::new("Courses you import or create appear here with progress.")
                        .font(FontId::proportional(12.0))
                        .color(theme.text_dim.c()),
                );
                ui.add_space(8.0);
                if widgets::button(ui, theme, "Create a course", ButtonKind::Secondary).clicked()
                {
                    actions.navigate = Some(Route::CourseCreator);
                }
                return;
            }
            let courses = state.courses.clone();
            for course in courses {
                let expanded = state.expanded == Some(course.id);
                let arrow = if expanded { "v" } else { ">" };
                ui.horizontal(|ui| {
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
                        actions.open_course = Some(course.id);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, theme, "Delete", ButtonKind::Ghost).clicked() {
                            actions.delete_course = Some(course.id);
                        }
                        widgets::chip(
                            ui,
                            theme,
                            &format!("{} / {}", course.completed_count, course.lesson_count),
                            theme.accent.c(),
                        );
                        if course.due_count > 0 {
                            widgets::chip(
                                ui,
                                theme,
                                &format!("{} due", course.due_count),
                                theme.warn.c(),
                            );
                        }
                    });
                });
                ui.label(
                    RichText::new(format!("{} · v{}", course.author, course.version))
                        .font(FontId::proportional(10.5))
                        .color(theme.text_dim.c()),
                );
                ui.add_space(4.0);
                let fraction = if course.lesson_count > 0 {
                    course.completed_count as f32 / course.lesson_count as f32
                } else {
                    0.0
                };
                widgets::progress(ui, theme, fraction, 5.0);
                if expanded {
                    ui.add_space(6.0);
                    if state.lessons.is_empty() {
                        ui.label(
                            RichText::new("Loading lessons…")
                                .font(FontId::proportional(11.5))
                                .color(theme.text_dim.c()),
                        );
                    }
                    let lessons = state.lessons.clone();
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
                                    .font(FontId::proportional(11.5))
                                    .color(if lesson.completed {
                                        theme.text_dim.c()
                                    } else {
                                        theme.text.c()
                                    }),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::button(ui, theme, "Play", ButtonKind::Secondary)
                                        .clicked()
                                    {
                                        actions.open_lesson = Some(lesson.id);
                                    }
                                });
                            });
                        });
                        ui.add_space(2.0);
                    }
                }
                ui.add_space(8.0);
                widgets::divider(ui, theme);
                ui.add_space(8.0);
            }
        });
}
