//! Screen: Pathway Map (Step 11, F52/F53/F55).
//!
//! A layered directed graph drawn with a custom painter: layer 0 holds the
//! parent step (lesson, opening line) and layer 1 the step that depends on it
//! (puzzles, repertoire test). Nodes are virtualised by culling against the
//! visible canvas, so a graph of 300 or more nodes paints only what is on
//! screen. The map can be panned by dragging or with the arrow keys, zoomed
//! with the mouse wheel or plus/minus, and reset with 0. Clicking a node opens
//! the matching trainer. Pin and skip flags are written on a worker and
//! survive re-profiling because they live on the node's stable source key.

use std::collections::HashMap;

use egui::{
    Align2, CornerRadius, FontId, PointerButton, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2,
    vec2,
};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::data::pathway::{PathwayGraph, PathwayNodeRow};
use crate::jobs::Job;
use crate::learn::pathway::{NodeKind, PlayerProfileSnapshot};
use crate::theme::Theme;
use crate::ui::widgets::{self, ButtonKind};

/// World size of one node at zoom 1.
const NODE_W: f32 = 248.0;
const NODE_H: f32 = 64.0;
/// Horizontal gap between the two layer columns.
const COL_GAP: f32 = 104.0;
/// Vertical gap between nodes in one layer.
const ROW_GAP: f32 = 22.0;
/// Margin from the canvas edge to the first node.
const PAD_X: f32 = 36.0;
const PAD_Y: f32 = 28.0;
/// Zoom limits.
const MIN_ZOOM: f32 = 0.4;
const MAX_ZOOM: f32 = 2.4;

/// Keyboard actions the shared shortcut handler routes here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathwayKey {
    Pan(f32, f32),
    ZoomIn,
    ZoomOut,
    Reset,
    OpenSelected,
}

/// What one node's stored payload says the map should open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct NodePayload {
    role: String,
    theme: Option<String>,
    band: Option<usize>,
    lesson_key: Option<String>,
    label: Option<String>,
    placeholder: bool,
    reason: Option<String>,
}

/// Decode a stored payload. Called from the load worker, never in a frame.
fn decode_payload(raw: &str) -> NodePayload {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return NodePayload::default();
    };
    NodePayload {
        role: value
            .get("role")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        theme: value
            .get("theme")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        band: value
            .get("band")
            .and_then(serde_json::Value::as_u64)
            .map(|b| b as usize),
        lesson_key: value
            .get("lesson_key")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        label: value
            .get("label")
            .or_else(|| value.get("opening"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        placeholder: value
            .get("placeholder")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        reason: value
            .get("reason")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
    }
}

/// Data loaded from the database for one revision.
struct PathwayData {
    graph: PathwayGraph,
    payloads: HashMap<i64, NodePayload>,
    snapshot: Option<PlayerProfileSnapshot>,
    recompute_count: i64,
}

enum PathwayJobDone {
    Changed,
    Lesson { key: String, lesson_id: Option<i64> },
}

/// Screen state kept across frames and route changes.
pub struct PathwayUi {
    loaded: bool,
    loading: bool,
    error: Option<String>,
    data_key: Option<(u64, i64)>,
    graph: PathwayGraph,
    payloads: HashMap<i64, NodePayload>,
    snapshot: Option<PlayerProfileSnapshot>,
    recompute_count: i64,
    pan: Vec2,
    zoom: f32,
    selected: Option<i64>,
    notice: Option<String>,
    load_job: Option<Job<Result<PathwayData, String>>>,
    action_job: Option<Job<Result<PathwayJobDone, String>>>,
}

impl Default for PathwayUi {
    fn default() -> Self {
        Self {
            loaded: false,
            loading: false,
            error: None,
            data_key: None,
            graph: PathwayGraph::default(),
            payloads: HashMap::new(),
            snapshot: None,
            recompute_count: 0,
            pan: Vec2::ZERO,
            zoom: 1.0,
            selected: None,
            notice: None,
            load_job: None,
            action_job: None,
        }
    }
}

impl PathwayUi {
    /// Reset the view and drop cached graph data.
    pub fn invalidate(&mut self) {
        self.loaded = false;
        self.data_key = None;
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    }

    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        self.pan += vec2(dx, dy);
    }

    pub fn reset_view(&mut self) {
        self.pan = Vec2::ZERO;
        self.zoom = 1.0;
    }

    /// Harness-only: true once the graph read has settled with no job running.
    pub(crate) fn perf_ready(&self) -> bool {
        self.loaded && self.load_job.is_none() && self.action_job.is_none()
    }

    /// Harness-only: number of nodes in the loaded graph.
    pub(crate) fn perf_node_count(&self) -> usize {
        self.graph.nodes.len()
    }
}

/// The first step the player should do next: an unlocked, unfinished and
/// unskipped node, pinned nodes first, then graph order.
fn next_recommended(graph: &PathwayGraph) -> Option<&PathwayNodeRow> {
    let mut best: Option<&PathwayNodeRow> = None;
    for node in &graph.nodes {
        if node.skipped || node.state == "locked" || node.state == "mastered" {
            continue;
        }
        let better = match best {
            None => true,
            Some(current) => {
                (node.pinned && !current.pinned)
                    || (node.pinned == current.pinned
                        && (node.layer, node.sort_order) < (current.layer, current.sort_order))
            }
        };
        if better {
            best = Some(node);
        }
    }
    best
}

/// Screen position of a node at zoom 1, before pan and zoom.
fn node_world_pos(layer: u32, slot: u32) -> Vec2 {
    vec2(
        PAD_X + layer as f32 * (NODE_W + COL_GAP),
        PAD_Y + slot as f32 * (NODE_H + ROW_GAP),
    )
}

/// Place every node in screen coordinates. Virtualisation happens when
/// drawing, which skips nodes whose rect is outside the canvas.
fn place_nodes(graph: &PathwayGraph, canvas: Rect, pan: Vec2, zoom: f32) -> Vec<(usize, Rect)> {
    let mut slots: HashMap<u32, u32> = HashMap::new();
    let mut placed = Vec::with_capacity(graph.nodes.len());
    for (index, node) in graph.nodes.iter().enumerate() {
        let slot = slots.entry(node.layer).or_insert(0);
        let world = node_world_pos(node.layer, *slot);
        *slot += 1;
        let min = canvas.min + pan + world * zoom;
        let rect = Rect::from_min_size(min, vec2(NODE_W, NODE_H) * zoom);
        placed.push((index, rect));
    }
    placed
}

fn state_colour(state: &str, theme: &Theme) -> egui::Color32 {
    match state {
        "locked" => theme.text_dim.c(),
        "available" => theme.accent.c(),
        "in_progress" => theme.warn.c(),
        "mastered" => theme.good.c(),
        "needs_work" => theme.bad.c(),
        _ => theme.text_dim.c(),
    }
}

fn state_label(state: &str) -> &'static str {
    match state {
        "locked" => "Locked",
        "available" => "Available",
        "in_progress" => "In progress",
        "mastered" => "Mastered",
        "needs_work" => "Needs work",
        _ => "Step",
    }
}

fn kind_label(kind: &str) -> &'static str {
    NodeKind::from_key(kind)
        .map(NodeKind::label)
        .unwrap_or("Step")
}

fn truncate_title(title: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (count, ch) in title.chars().enumerate() {
        if count >= max_chars {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}

fn load(state: &mut PathwayUi, app: &mut App) {
    if state.load_job.is_some() {
        return;
    }
    let key = (app.pathway_revision, app.active_profile);
    if state.data_key.as_ref() == Some(&key) {
        return;
    }
    state.data_key = Some(key);
    let profile = app.active_profile;
    let job = app.db_job(move |db| {
        let graph = db
            .pathway_graph(profile)
            .map_err(|e| format!("Could not read the pathway: {e}"))?;
        let snapshot = db
            .player_profile_snapshot(profile)
            .map_err(|e| format!("Could not read the player profile: {e}"))?;
        let recompute_count = db.player_profile_recompute_count(profile).unwrap_or(0);
        let mut payloads = HashMap::new();
        for node in &graph.nodes {
            if let Some(raw) = node.payload_json.as_deref() {
                payloads.insert(node.id, decode_payload(raw));
            }
        }
        Ok(PathwayData {
            graph,
            payloads,
            snapshot,
            recompute_count,
        })
    });
    state.load_job = Some(job);
    state.loading = true;
}

fn pump(state: &mut PathwayUi, app: &mut App) {
    if let Some(job) = state.load_job.as_mut()
        && let Some(result) = job.poll()
    {
        state.load_job = None;
        state.loading = false;
        match result {
            Ok(data) => {
                if state.selected.and_then(|id| data.graph.node(id)).is_none() {
                    state.selected = None;
                }
                state.graph = data.graph;
                state.payloads = data.payloads;
                state.snapshot = data.snapshot;
                state.recompute_count = data.recompute_count;
                state.loaded = true;
                state.error = None;
            }
            Err(e) => {
                state.error = Some(e);
                state.loaded = false;
            }
        }
    }
    if let Some(job) = state.action_job.as_mut()
        && let Some(result) = job.poll()
    {
        state.action_job = None;
        match result {
            Ok(PathwayJobDone::Changed) => {
                app.pathway_revision = app.pathway_revision.wrapping_add(1);
                state.data_key = None;
                state.loaded = false;
            }
            Ok(PathwayJobDone::Lesson { key, lesson_id }) => match lesson_id {
                Some(id) => {
                    let ctx = app.ctx.clone();
                    crate::ui::screens::lesson::open_lesson(app, id, &ctx);
                }
                None => {
                    state.notice = Some(format!(
                        "The tactics lesson for {key} is not installed yet. Open Learn once to install the tactics course."
                    ));
                }
            },
            Err(e) => state.notice = Some(e),
        }
    }
}

fn open_node(state: &mut PathwayUi, app: &mut App, node: &PathwayNodeRow, ctx: &egui::Context) {
    if node.skipped {
        state.notice = Some("This step is skipped. Unskip it to open its trainer.".into());
        return;
    }
    if node.state == "locked" {
        state.notice = Some("This step stays locked until the step before it is mastered.".into());
        return;
    }
    if node.kind == "middlegame" {
        let reason = state
            .payloads
            .get(&node.id)
            .and_then(|p| p.reason.clone())
            .unwrap_or_else(|| "Pawn-structure lessons ship in a later step.".into());
        state.notice = Some(reason);
        return;
    }
    let Some(payload) = state.payloads.get(&node.id).cloned() else {
        state.notice = Some("This step has no trainer attached yet.".into());
        return;
    };
    match payload.role.as_str() {
        "lesson" => {
            if state.action_job.is_some() {
                return;
            }
            let key = payload.lesson_key.clone().unwrap_or_default();
            if key.is_empty() {
                state.notice = Some("This lesson has no key yet.".into());
                return;
            }
            let profile = app.active_profile;
            let key_for_job = key.clone();
            let job = app.db_job(move |db| {
                crate::learn::tactics::ensure_tactics_curriculum(db, profile)?;
                let courses = db
                    .list_courses(profile)
                    .map_err(|e| format!("Could not list courses: {e}"))?;
                for course in courses {
                    let lessons = db
                        .course_lessons(profile, course.id)
                        .map_err(|e| format!("Could not read lessons: {e}"))?;
                    if let Some(lesson) = lessons.into_iter().find(|l| l.key == key_for_job) {
                        return Ok(PathwayJobDone::Lesson {
                            key: key_for_job,
                            lesson_id: Some(lesson.id),
                        });
                    }
                }
                Ok(PathwayJobDone::Lesson {
                    key: key_for_job,
                    lesson_id: None,
                })
            });
            state.action_job = Some(job);
        }
        "puzzles" => {
            app.puzzles_ui
                .start_from_pathway(payload.theme.clone(), payload.band);
            app.navigate(Route::Puzzles, ctx);
        }
        "mistakes" => {
            app.puzzles_ui.request_mistake_theme(payload.theme.clone());
            app.puzzles_ui.start_from_pathway(None, None);
            app.navigate(Route::Puzzles, ctx);
        }
        "endgame" => {
            crate::ui::screens::training::open_endgames(app);
            app.navigate(Route::Training, ctx);
        }
        "opening_line" | "opening_test" => {
            crate::ui::screens::training::open_openings(app);
            app.navigate(Route::Training, ctx);
        }
        "middlegame" => {
            state.notice = Some(
                payload
                    .reason
                    .unwrap_or_else(|| "Pawn-structure lessons ship in a later step.".into()),
            );
        }
        _ => {
            state.notice = Some("This step has no trainer attached yet.".into());
        }
    }
}

fn toggle_pin(state: &mut PathwayUi, app: &mut App, node: &PathwayNodeRow) {
    if state.action_job.is_some() {
        return;
    }
    let profile = app.active_profile;
    let key = node.source_key.clone();
    let pinned = !node.pinned;
    let job = app.db_job(move |db| {
        db.set_pathway_pin(profile, &key, pinned)
            .map_err(|e| format!("Could not update the pin: {e}"))?;
        Ok(PathwayJobDone::Changed)
    });
    state.action_job = Some(job);
}

fn toggle_skip(state: &mut PathwayUi, app: &mut App, node: &PathwayNodeRow) {
    if state.action_job.is_some() {
        return;
    }
    let profile = app.active_profile;
    let key = node.source_key.clone();
    let skipped = !node.skipped;
    let job = app.db_job(move |db| {
        db.set_pathway_skip(profile, &key, skipped)
            .map_err(|e| format!("Could not update the skip: {e}"))?;
        Ok(PathwayJobDone::Changed)
    });
    state.action_job = Some(job);
}

/// Run a keyboard shortcut from the shared handler.
pub fn handle_shortcut(app: &mut App, key: PathwayKey) {
    match key {
        PathwayKey::Pan(dx, dy) => app.pathway_ui.pan_by(dx, dy),
        PathwayKey::ZoomIn => {
            let next = app.pathway_ui.zoom * 1.15;
            app.pathway_ui.set_zoom(next);
        }
        PathwayKey::ZoomOut => {
            let next = app.pathway_ui.zoom / 1.15;
            app.pathway_ui.set_zoom(next);
        }
        PathwayKey::Reset => app.pathway_ui.reset_view(),
        PathwayKey::OpenSelected => {
            let mut state = std::mem::take(&mut app.pathway_ui);
            pump(&mut state, app);
            if let Some(id) = state.selected
                && let Some(node) = state.graph.node(id).cloned()
            {
                let ctx = app.ctx.clone();
                open_node(&mut state, app, &node, &ctx);
            }
            pump(&mut state, app);
            app.pathway_ui = state;
        }
    }
}

/// Draw the Pathway Map screen.
pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();

    let mut state = std::mem::take(&mut app.pathway_ui);
    pump(&mut state, app);
    load(&mut state, app);
    pump(&mut state, app);

    let profile_name = app
        .profiles
        .iter()
        .find(|p| p.id == app.active_profile)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Profile".into());

    let mut reprofile = false;
    let mut open_insights = false;
    let mut open_node_id: Option<i64> = None;
    let mut pin_id: Option<i64> = None;
    let mut skip_id: Option<i64> = None;

    page_header(
        ui,
        &theme,
        "Pathway Map",
        "Your weakest topics first, one step unlocked at a time.",
        |ui| {
            widgets::chip(
                ui,
                &theme,
                &format!("Profile: {profile_name}"),
                theme.text_dim.c(),
            );
            if widgets::button(ui, &theme, "Re-profile now", ButtonKind::Secondary).clicked() {
                reprofile = true;
            }
            if widgets::button(ui, &theme, "Insights", ButtonKind::Ghost).clicked() {
                open_insights = true;
            }
        },
    );

    if let Some(error) = state.error.clone() {
        widgets::card(ui, &theme, 14.0, |ui| {
            ui.label(
                RichText::new(error)
                    .font(fonts::prose(12.5))
                    .color(theme.bad.c()),
            );
        });
        ui.add_space(widgets::GAP);
    }

    if let Some(notice) = state.notice.clone() {
        widgets::card(ui, &theme, 12.0, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(notice)
                        .font(fonts::prose(12.0))
                        .color(theme.warn.c()),
                );
                if widgets::button(ui, &theme, "Dismiss", ButtonKind::Ghost).clicked() {
                    state.notice = None;
                }
            });
        });
        ui.add_space(widgets::GAP);
    }

    if state.loading && !state.loaded {
        widgets::card(ui, &theme, 18.0, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Building your pathway from reviewed games.")
                        .font(fonts::prose(12.5))
                        .color(theme.text.c()),
                );
            });
        });
        ui.add_space(widgets::GAP);
    } else if state.loaded && state.graph.nodes.is_empty() {
        widgets::card(ui, &theme, 18.0, |ui| {
            widgets::section_label(ui, &theme, "No pathway yet");
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Review a game in Game Review, then re-profile to rank your weakest topics and build a path.",
                )
                .font(fonts::prose(12.5))
                .color(theme.text_dim.c()),
            );
            ui.add_space(10.0);
            if widgets::button(ui, &theme, "Re-profile now", ButtonKind::Primary).clicked() {
                reprofile = true;
            }
        });
        ui.add_space(widgets::GAP);
    } else if state.loaded {
        draw_next_step(&state, &theme, ui, &mut open_node_id);

        ui.add_space(widgets::GAP);
        draw_canvas(
            &mut state,
            &theme,
            ui,
            &mut open_node_id,
            &mut pin_id,
            &mut skip_id,
        );
        ui.add_space(widgets::GAP);
        draw_details(
            &state,
            &theme,
            ui,
            &mut open_node_id,
            &mut pin_id,
            &mut skip_id,
        );
    }

    app.pathway_ui = state;
    pump_app(app);

    if reprofile {
        app.schedule_profile_recompute(true);
    }
    if open_insights {
        app.navigate(Route::Insights, ui.ctx());
    }
    if let Some(id) = pin_id {
        let mut state = std::mem::take(&mut app.pathway_ui);
        if let Some(node) = state.graph.node(id).cloned() {
            toggle_pin(&mut state, app, &node);
        }
        app.pathway_ui = state;
    }
    if let Some(id) = skip_id {
        let mut state = std::mem::take(&mut app.pathway_ui);
        if let Some(node) = state.graph.node(id).cloned() {
            toggle_skip(&mut state, app, &node);
        }
        app.pathway_ui = state;
    }
    if let Some(id) = open_node_id {
        let mut state = std::mem::take(&mut app.pathway_ui);
        if let Some(node) = state.graph.node(id).cloned() {
            open_node(&mut state, app, &node, ui.ctx());
        }
        app.pathway_ui = state;
    }
    pump_app(app);
}

fn pump_app(app: &mut App) {
    let mut state = std::mem::take(&mut app.pathway_ui);
    pump(&mut state, app);
    app.pathway_ui = state;
}

fn draw_next_step(state: &PathwayUi, theme: &Theme, ui: &mut Ui, open_node_id: &mut Option<i64>) {
    let next = next_recommended(&state.graph);
    widgets::card(ui, theme, 18.0, |ui| {
        widgets::section_label(ui, theme, "Next recommended step");
        ui.add_space(6.0);
        match next {
            Some(node) => {
                ui.label(
                    RichText::new(&node.title)
                        .font(fonts::heading(18.0))
                        .color(theme.text.c()),
                );
                ui.add_space(4.0);
                let mut line = format!(
                    "{} · {} · weakness {:.2}",
                    kind_label(&node.kind),
                    state_label(&node.state),
                    node.weakness
                );
                if node.pinned {
                    line.push_str(" · pinned");
                }
                ui.label(
                    RichText::new(line)
                        .font(fonts::mono(11.0))
                        .color(theme.text_dim.c()),
                );
                ui.add_space(8.0);
                if widgets::button(ui, theme, "Open step", ButtonKind::Primary).clicked() {
                    *open_node_id = Some(node.id);
                }
            }
            None => {
                let message = if state.graph.nodes.is_empty() {
                    "Re-profile to build a path."
                } else {
                    "Every open step is mastered or skipped. Review another game to refresh the path."
                };
                ui.label(
                    RichText::new(message)
                        .font(fonts::prose(12.5))
                        .color(theme.text_dim.c()),
                );
            }
        }
        if let Some(snapshot) = state.snapshot.as_ref() {
            ui.add_space(8.0);
            let mut parts = vec![
                format!("Band: {}", snapshot.rating_band),
                format!("Reviewed games: {}", snapshot.reviewed_games),
            ];
            if state.recompute_count > 0 {
                parts.push(format!("Profiles built: {}", state.recompute_count));
            }
            ui.label(
                RichText::new(parts.join(" · "))
                    .font(fonts::prose(11.5))
                    .color(theme.text_dim.c()),
            );
        }
    });
}

fn draw_canvas(
    state: &mut PathwayUi,
    theme: &Theme,
    ui: &mut Ui,
    open_node_id: &mut Option<i64>,
    pin_id: &mut Option<i64>,
    skip_id: &mut Option<i64>,
) {
    widgets::card(ui, theme, 10.0, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} steps · zoom {:.0}%",
                    state.graph.nodes.len(),
                    state.zoom * 100.0
                ))
                .font(fonts::mono(10.5))
                .color(theme.text_dim.c()),
            );
            if widgets::button(ui, theme, "Zoom -", ButtonKind::Ghost).clicked() {
                state.set_zoom(state.zoom / 1.15);
            }
            if widgets::button(ui, theme, "Zoom +", ButtonKind::Ghost).clicked() {
                state.set_zoom(state.zoom * 1.15);
            }
            if widgets::button(ui, theme, "Reset view", ButtonKind::Ghost).clicked() {
                state.reset_view();
            }
        });
        ui.add_space(8.0);

        let height = 440.0;
        let size = vec2(ui.available_width(), height);
        let (canvas, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(canvas);
        painter.rect_filled(canvas, CornerRadius::same(6), theme.bg.c());

        // Mouse wheel zoom, anchored at the pointer so the node under the
        // cursor stays put.
        if let Some(pointer) = response.hover_pos()
            && canvas.contains(pointer)
        {
            let scroll = ui.input_mut(|i| {
                let delta = i.smooth_scroll_delta.y;
                if delta != 0.0 {
                    i.smooth_scroll_delta = Vec2::ZERO;
                }
                delta
            });
            if scroll != 0.0 {
                let old = state.zoom;
                let factor = (scroll * 0.0015).exp();
                let new_zoom = (old * factor).clamp(MIN_ZOOM, MAX_ZOOM);
                if (new_zoom - old).abs() > f32::EPSILON {
                    let world = (pointer - canvas.min - state.pan) / old;
                    state.pan = pointer - canvas.min - world * new_zoom;
                    state.zoom = new_zoom;
                }
            }
        }

        // Drag to pan.
        if response.dragged_by(PointerButton::Primary) {
            state.pan += response.drag_delta();
        }

        let placed = place_nodes(&state.graph, canvas, state.pan, state.zoom);
        let mut rect_by_id: HashMap<i64, Rect> = HashMap::with_capacity(placed.len());
        for (index, rect) in &placed {
            if let Some(node) = state.graph.nodes.get(*index) {
                rect_by_id.insert(node.id, *rect);
            }
        }

        // Edges first, behind the nodes.
        let edge_colour = theme.text_dim.with_alpha(90);
        for (parent, child) in &state.graph.edges {
            let (Some(a), Some(b)) = (rect_by_id.get(parent), rect_by_id.get(child)) else {
                continue;
            };
            let bounds = a.union(*b).expand(40.0);
            if !canvas.intersects(bounds) {
                continue;
            }
            let from = pos2(a.right(), a.center().y);
            let to = pos2(b.left(), b.center().y);
            painter.line_segment([from, to], Stroke::new(1.2, edge_colour));
        }

        // Nodes, culled to the visible canvas (virtualised for big graphs).
        let mut hovered: Option<i64> = None;
        let pointer = response.hover_pos();
        let font_size = (11.5 * state.zoom).clamp(9.0, 18.0);
        let small_size = (9.5 * state.zoom).clamp(8.0, 14.0);
        for (index, rect) in &placed {
            let Some(node) = state.graph.nodes.get(*index) else {
                continue;
            };
            if !canvas.intersects(*rect) {
                continue;
            }
            let is_selected = state.selected == Some(node.id);
            let is_hovered = pointer.is_some_and(|p| rect.contains(p));
            if is_hovered {
                hovered = Some(node.id);
            }
            let border = if is_selected || is_hovered {
                theme.accent_highlight.c()
            } else {
                state_colour(&node.state, theme)
            };
            let fill = if node.skipped {
                theme.surface.with_alpha(90)
            } else {
                theme.surface.c()
            };
            painter.rect_filled(*rect, CornerRadius::same(6), fill);
            painter.rect_stroke(
                *rect,
                CornerRadius::same(6),
                Stroke::new(if is_selected { 2.0 } else { 1.0 }, border),
                egui::StrokeKind::Inside,
            );

            let pad = 10.0 * state.zoom;
            let title_colour = if node.skipped {
                theme.text_dim.c()
            } else {
                theme.text.c()
            };
            let title = truncate_title(&node.title, 34);
            painter.text(
                pos2(rect.left() + pad, rect.top() + rect.height() * 0.36),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(font_size),
                title_colour,
            );
            let mut marker = format!("{} · {}", kind_label(&node.kind), state_label(&node.state));
            if node.pinned {
                marker.push_str(" · pinned");
            }
            if node.skipped {
                marker.push_str(" · skipped");
            }
            let marker_colour = if node.pinned {
                theme.warn.c()
            } else {
                state_colour(&node.state, theme)
            };
            painter.text(
                pos2(rect.left() + pad, rect.top() + rect.height() * 0.72),
                Align2::LEFT_CENTER,
                marker,
                FontId::monospace(small_size),
                marker_colour,
            );
        }
        if let (Some(pos), Some(id)) = (response.interact_pointer_pos(), hovered) {
            let _ = pos;
            if response.clicked() {
                state.selected = Some(id);
                *open_node_id = Some(id);
            }
        }
        let _ = (pin_id, skip_id);
    });
}

fn draw_details(
    state: &PathwayUi,
    theme: &Theme,
    ui: &mut Ui,
    open_node_id: &mut Option<i64>,
    pin_id: &mut Option<i64>,
    skip_id: &mut Option<i64>,
) {
    let Some(node) = state.selected.and_then(|id| state.graph.node(id)) else {
        return;
    };
    widgets::card(ui, theme, 16.0, |ui| {
        ui.horizontal_wrapped(|ui| {
            widgets::section_label(ui, theme, "Selected step");
            widgets::chip(ui, theme, kind_label(&node.kind), theme.accent.c());
            widgets::chip(
                ui,
                theme,
                state_label(&node.state),
                state_colour(&node.state, theme),
            );
            if node.pinned {
                widgets::chip(ui, theme, "Pinned", theme.warn.c());
            }
            if node.skipped {
                widgets::chip(ui, theme, "Skipped", theme.text_dim.c());
            }
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new(&node.title)
                .font(fonts::heading(16.0))
                .color(theme.text.c()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "Weakness score {:.2}. Key: {}",
                node.weakness, node.source_key
            ))
            .font(fonts::mono(10.5))
            .color(theme.text_dim.c()),
        );
        if let Some(payload) = state.payloads.get(&node.id)
            && payload.placeholder
        {
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    payload
                        .reason
                        .clone()
                        .unwrap_or_else(|| "This lesson is a placeholder.".into()),
                )
                .font(fonts::prose(11.5))
                .color(theme.warn.c()),
            );
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, theme, "Open step", ButtonKind::Primary).clicked() {
                *open_node_id = Some(node.id);
            }
            let pin_label = if node.pinned { "Unpin" } else { "Pin" };
            if widgets::button(ui, theme, pin_label, ButtonKind::Secondary).clicked() {
                *pin_id = Some(node.id);
            }
            let skip_label = if node.skipped { "Unskip" } else { "Skip" };
            if widgets::button(ui, theme, skip_label, ButtonKind::Ghost).clicked() {
                *skip_id = Some(node.id);
            }
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Drag or use the arrow keys to pan, the wheel or plus and minus to zoom, and 0 to reset. Enter opens the selected step.",
            )
            .font(fonts::prose(11.0))
            .color(theme.text_dim.c()),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::pathway::PathwayNodeRow;

    fn node(id: i64, key: &str, layer: u32, order: u32, state: &str) -> PathwayNodeRow {
        PathwayNodeRow {
            id,
            source_key: key.into(),
            kind: "tactic".into(),
            title: format!("Step {id}"),
            payload_json: None,
            state: state.into(),
            pinned: false,
            skipped: false,
            weakness: 0.5,
            layer,
            sort_order: order,
            updated_at: 0,
        }
    }

    #[test]
    fn payloads_decode_roles_and_placeholder_flags() {
        let lesson = decode_payload(
            r#"{"role":"lesson","theme":"fork","slug":"fork","band":2,"lesson_key":"tactic-fork-band-2"}"#,
        );
        assert_eq!(lesson.role, "lesson");
        assert_eq!(lesson.theme.as_deref(), Some("fork"));
        assert_eq!(lesson.band, Some(2));
        assert_eq!(lesson.lesson_key.as_deref(), Some("tactic-fork-band-2"));
        assert!(!lesson.placeholder);

        let mid = decode_payload(
            r#"{"role":"middlegame","placeholder":true,"reason":"Step 12 not shipped"}"#,
        );
        assert_eq!(mid.role, "middlegame");
        assert!(mid.placeholder);
        assert_eq!(mid.reason.as_deref(), Some("Step 12 not shipped"));

        let broken = decode_payload("not json");
        assert!(broken.role.is_empty());
    }

    #[test]
    fn next_step_prefers_pinned_then_unlocked_order() {
        let mut graph = PathwayGraph {
            nodes: vec![
                node(1, "a", 0, 0, "locked"),
                node(2, "b", 0, 1, "available"),
                node(3, "c", 1, 0, "available"),
                node(4, "d", 0, 2, "mastered"),
            ],
            edges: Vec::new(),
        };
        assert_eq!(next_recommended(&graph).map(|n| n.id), Some(2));
        graph.nodes[2].pinned = true;
        assert_eq!(next_recommended(&graph).map(|n| n.id), Some(3));
        graph.nodes[2].skipped = true;
        assert_eq!(next_recommended(&graph).map(|n| n.id), Some(2));
        for n in graph.nodes.iter_mut() {
            n.skipped = true;
        }
        assert!(next_recommended(&graph).is_none());
    }

    #[test]
    fn placement_is_layered_and_culled_to_the_viewport() {
        let nodes = (0..300)
            .map(|i| {
                node(
                    i,
                    &format!("k{i}"),
                    (i % 2) as u32,
                    (i / 2) as u32,
                    "available",
                )
            })
            .collect();
        let graph = PathwayGraph {
            nodes,
            edges: Vec::new(),
        };
        let canvas = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 440.0));
        let placed = place_nodes(&graph, canvas, Vec2::ZERO, 1.0);
        assert_eq!(placed.len(), 300);
        let visible = placed
            .iter()
            .filter(|(_, rect)| canvas.intersects(*rect))
            .count();
        assert!(visible > 0 && visible < 40, "visible nodes: {visible}");
        assert!((placed[1].1.left() - (PAD_X + NODE_W + COL_GAP)).abs() < 0.5);
    }

    #[test]
    fn zoom_and_pan_are_clamped_and_resettable() {
        let mut state = PathwayUi::default();
        state.set_zoom(99.0);
        assert_eq!(state.zoom, MAX_ZOOM);
        state.set_zoom(0.01);
        assert_eq!(state.zoom, MIN_ZOOM);
        state.pan_by(40.0, -10.0);
        assert_eq!(state.pan, vec2(40.0, -10.0));
        state.reset_view();
        assert_eq!(state.pan, Vec2::ZERO);
        assert_eq!(state.zoom, 1.0);
    }
}
