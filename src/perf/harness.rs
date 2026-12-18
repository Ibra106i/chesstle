//! Scripted, headless performance harness.
//!
//! Enabled by `CT_PERF_OUT=/path/to/results.txt`. It boots the real `App`
//! against the profile database under the normal data directory (so point
//! `XDG_DATA_HOME` at a copy when testing) and drives `App::draw` through a
//! bare `egui::Context` at 1920x1080 with synthesized input. Each scenario runs
//! on the same code path as the native window; the only thing skipped is the
//! GPU upload/present step. `CT_PERF_SCENARIOS=home,live_idle` narrows the run
//! and `CT_PERF_FRAMES` overrides the 600-frame sample size.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use egui::{
    Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect,
    TouchPhase, pos2, vec2,
};

use crate::app::{App, Route};
use crate::assets::fonts;
use crate::data::openings::CachedEval;
use crate::engine::{EngineRole, ThinkDelay};
use crate::perf::latency::{self, Kind};
use crate::ui::screens::game_review::ReviewScreen;
use crate::ui::screens::live_game::LiveGameState;
use crate::ui::screens::training::{self, TrainingKey};

const WIDTH: f32 = 1920.0;
const HEIGHT: f32 = 1080.0;

const DEFAULT_SCENARIOS: &[&str] = &[
    "home_idle",
    "today_idle",
    "live_idle",
    "drag_piece",
    "review_hold_right",
    "review_open",
    "scroll_catalog",
    "scroll_moves",
    "training_explore",
    "puzzles_open",
    "puzzles_rush",
    "puzzles_daily",
    "vision_trainer",
    "theme_editor",
    "pathway_open_300",
    "pathway_pan_zoom",
];

/// Run the harness if `CT_PERF_OUT` is set. Returns true when the process
/// should exit without opening a window.
pub fn maybe_run() -> bool {
    let Some(out_path) = std::env::var_os("CT_PERF_OUT") else {
        return false;
    };
    if let Err(e) = run(out_path) {
        eprintln!("perf harness failed: {e:#}");
    }
    true
}

fn run(out_path: std::ffi::OsString) -> anyhow::Result<()> {
    let wanted: Vec<String> = match std::env::var("CT_PERF_SCENARIOS") {
        Ok(text) => text
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        Err(_) => DEFAULT_SCENARIOS.iter().map(|s| s.to_string()).collect(),
    };
    let frames: usize = std::env::var("CT_PERF_FRAMES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(600);

    let ctx = egui::Context::default();
    fonts::install(&ctx);
    ctx.set_pixels_per_point(1.0);
    let mut app = App::build(&ctx)?;
    let mut out = String::new();
    out.push_str("scenario frames last_ms p50_ms p95_ms p99_ms fps ui_ms db_per_frame textures_per_frame repaints_per_frame engine_info_per_s\n");

    let mut latency_results: Vec<(Kind, latency::LatencySummary)> = Vec::new();
    for name in wanted {
        if name.starts_with("latency_") {
            latency::reset();
        }
        let result = match name.as_str() {
            "home_idle" => scenario_home(&ctx, &mut app, frames),
            "today_idle" => scenario_today(&ctx, &mut app, frames),
            "live_idle" => scenario_live(&ctx, &mut app, frames),
            "drag_piece" => scenario_drag(&ctx, &mut app, frames),
            "review_hold_right" => scenario_review_hold(&ctx, &mut app),
            "review_open" => scenario_review_open(&ctx, &mut app, frames),
            "catalog_open" => scenario_catalog_open(&ctx, &mut app, frames),
            "scroll_catalog" => scenario_scroll_catalog(&ctx, &mut app, frames),
            "scroll_moves" => scenario_scroll_moves(&ctx, &mut app, frames),
            "training_explore" => scenario_training_explore(&ctx, &mut app, frames),
            "training_drill" => scenario_training_drill(&ctx, &mut app, frames),
            "learn_home" => scenario_learn_home(&ctx, &mut app, frames),
            "lesson_player" => scenario_lesson_player(&ctx, &mut app, frames),
            "endgames_tab" => scenario_endgames_tab(&ctx, &mut app, frames),
            "puzzles_open" => scenario_puzzles_open(&ctx, &mut app, frames),
            "puzzles_rush" => scenario_puzzles_rush(&ctx, &mut app, frames),
            "puzzles_daily" => scenario_puzzles_daily(&ctx, &mut app, frames),
            "vision_trainer" => scenario_vision_trainer(&ctx, &mut app, frames),
            "theme_editor" => scenario_theme_editor(&ctx, &mut app, frames),
            "pathway_open_300" => scenario_pathway_open(&ctx, &mut app, frames),
            "pathway_pan_zoom" => scenario_pathway_pan_zoom(&ctx, &mut app, frames),
            "latency_puzzles_action" => scenario_latency_puzzles_action(&ctx, &mut app),
            "latency_pathway_command" => scenario_latency_pathway_command(&ctx, &mut app),
            "latency_arrow_step" => scenario_latency_arrow(&ctx, &mut app),
            "latency_training_step" => scenario_latency_training_step(&ctx, &mut app),
            "latency_lesson_step" => scenario_latency_lesson_step(&ctx, &mut app),
            "latency_drag_start" => scenario_latency_drag_start(&ctx, &mut app),
            "latency_drop_placed" => scenario_latency_drop(&ctx, &mut app),
            "latency_bot_reply" => scenario_latency_bot_reply(&ctx, &mut app),
            "latency_sidebar_click" => scenario_latency_sidebar(&ctx, &mut app),
            "latency_window_resize" => scenario_latency_resize(&ctx, &mut app),
            other => {
                eprintln!("unknown perf scenario: {other}");
                continue;
            }
        };
        let s = result?;
        for &kind in latency_kinds_for(&name) {
            let summary = latency::all_summaries()
                .into_iter()
                .find(|(k, _)| *k == kind)
                .map(|(_, s)| s)
                .unwrap_or_default();
            latency_results.push((kind, summary));
        }
        out.push_str(&format!(
            "{name} {} {:.3} {:.3} {:.3} {:.3} {:.1} {:.3} {:.2} {:.3} {:.1} {}\n",
            s.samples,
            s.last_ms,
            s.p50_ms,
            s.p95_ms,
            s.p99_ms,
            s.fps,
            s.ui_ms,
            s.db_per_frame,
            s.textures_per_frame,
            s.repaints_per_frame,
            s.engine_info_per_s
        ));
        eprintln!(
            "{name}: p50 {:.2} p95 {:.2} p99 {:.2} ms, ui {:.2}, db/f {:.2}, tex/f {:.2}, repaint/f {:.1}",
            s.p50_ms,
            s.p95_ms,
            s.p99_ms,
            s.ui_ms,
            s.db_per_frame,
            s.textures_per_frame,
            s.repaints_per_frame
        );
        // Close any open transient screen state between scenarios without
        // touching the database records.
        app.review = None;
        app.live = None;
        app.lesson_player = None;
        app.creator = None;
        app.lesson_events.clear();
        app.creator_events.clear();
    }

    std::fs::write(&out_path, out)?;

    let mut any = false;
    let mut latency_text = String::from("kind samples p50_ms p95_ms p99_ms max_ms\n");
    for (kind, s) in &latency_results {
        if s.samples == 0 {
            continue;
        }
        any = true;
        eprintln!(
            "latency {}: n={} p50={:.3} p95={:.3} p99={:.3} max={:.3} ms",
            kind.key(),
            s.samples,
            s.p50_ms,
            s.p95_ms,
            s.p99_ms,
            s.max_ms
        );
        latency_text.push_str(&format!(
            "{} {} {:.3} {:.3} {:.3} {:.3}\n",
            kind.key(),
            s.samples,
            s.p50_ms,
            s.p95_ms,
            s.p99_ms,
            s.max_ms
        ));
    }
    if let Some(path) = std::env::var_os("CT_LATENCY_OUT") {
        std::fs::write(path, latency_text)?;
    } else if any {
        let path = std::path::PathBuf::from(format!("{}.latency", out_path.to_string_lossy()));
        std::fs::write(path, latency_text)?;
    }
    Ok(())
}

/// Which interaction kinds a latency scenario is responsible for reporting.
/// Each scenario resets the probe before it starts, and scenes such as the
/// drop or bot-reply paths also perform drags, so only the scenario's target
/// kinds are merged into the final report.
fn latency_kinds_for(scenario: &str) -> &'static [Kind] {
    match scenario {
        "latency_arrow_step" => &[Kind::ArrowStep],
        "latency_training_step" => &[Kind::ArrowStep],
        "latency_lesson_step" => &[Kind::ArrowStep],
        "latency_drag_start" => &[Kind::DragStart],
        "latency_drop_placed" => &[Kind::DropPlaced],
        "latency_bot_reply" => &[Kind::BotReply, Kind::BotReplyDraw],
        "latency_sidebar_click" => &[Kind::SidebarClick],
        "latency_window_resize" => &[Kind::WindowResize],
        "latency_puzzles_action" => &[Kind::PuzzleAction],
        "latency_pathway_command" => &[Kind::PathwayCommand],
        _ => &[],
    }
}

fn frame(ctx: &egui::Context, app: &mut App, time: f64, events: Vec<Event>) {
    frame_sized(ctx, app, time, events, WIDTH, HEIGHT);
}

fn frame_sized(
    ctx: &egui::Context,
    app: &mut App,
    time: f64,
    events: Vec<Event>,
    width: f32,
    height: f32,
) {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, height))),
        time: Some(time),
        predicted_dt: 1.0 / 60.0,
        focused: true,
        events,
        ..Default::default()
    };
    // Timestamp input at the same boundary as eframe's `raw_input_hook`.
    latency::capture_input(&raw);
    let mut output = ctx.run_ui(raw, |ui| app.draw(ui));
    // Include tessellation in the frame cost, like eframe does. Texture deltas
    // are generated once per cached texture and dropped (no GPU in headless).
    let _ = ctx.tessellate(std::mem::take(&mut output.shapes), 1.0);
    output.drop_without_applying_deltas();
    latency::present_at(Instant::now());
}

fn latency_samples(kind: Kind) -> usize {
    latency::all_summaries()
        .into_iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, s)| s.samples)
        .unwrap_or(0)
}

fn latency_iterations() -> usize {
    std::env::var("CT_PERF_LATENCY_SAMPLES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(120)
}

fn board_corners(app: &mut App) -> anyhow::Result<(Pos2, Pos2, Pos2)> {
    let state = app
        .live
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("live game is not open"))?;
    let rect = state
        .board
        .last_rect
        .ok_or_else(|| anyhow::anyhow!("live board has no rect"))?;
    let sq = rect.width() / 8.0;
    // White to move, white at the bottom: e2 is file e (index 4), rank 2
    // (row 6 from the top); e4 is two rows higher, e3 one row higher.
    let e2 = rect.min + vec2((4.0 + 0.5) * sq, (6.0 + 0.5) * sq);
    let e3 = rect.min + vec2((4.0 + 0.5) * sq, (5.0 + 0.5) * sq);
    let e4 = rect.min + vec2((4.0 + 0.5) * sq, (4.0 + 0.5) * sq);
    Ok((e2, e3, e4))
}

fn key_event(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn wheel_event(dy: f32) -> Event {
    Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    }
}

fn pointer_moved(pos: Pos2) -> Event {
    Event::PointerMoved(pos)
}

fn pointer_button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn measure(app: &mut App) -> crate::perf::FrameSummary {
    app.perf_tracker.snapshot()
}

fn reset_tracker(app: &mut App) {
    app.perf_tracker = crate::perf::Tracker::new();
}

/// One monotonic origin for every scenario so egui's animation history never
/// sees time jump backwards between scenarios.
fn clock_origin() -> Instant {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    *ORIGIN.get_or_init(Instant::now)
}

fn advance_clock(start: Instant) -> f64 {
    start.elapsed().as_secs_f64()
}

fn scenario_home(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::Home;
    let start = clock_origin();
    for _ in 0..30 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

fn scenario_today(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::Home;
    app.today_ui = crate::ui::screens::home::TodayUi::default();
    let start = clock_origin();
    let from = Instant::now();
    loop {
        frame(ctx, app, advance_clock(start), Vec::new());
        if app.today_ui.perf_ready() && app.today_ui.plan.is_some() {
            break;
        }
        if from.elapsed() > Duration::from_secs(30) {
            anyhow::bail!("today plan did not finish loading within 30 s");
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

fn scenario_live(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::LiveGame;
    app.live = Some(LiveGameState::new());
    let start = clock_origin();
    for _ in 0..60 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

fn scenario_drag(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::LiveGame;
    app.live = Some(LiveGameState::new());
    let start = clock_origin();
    for _ in 0..3 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    let rect = app
        .live
        .as_ref()
        .and_then(|s| s.board.last_rect)
        .ok_or_else(|| anyhow::anyhow!("live board has no rect"))?;
    // White to move, white at the bottom: e2 is file e (index 4), rank 2
    // (row 6 from the top); e4 is two rows higher.
    let sq = rect.width() / 8.0;
    let e2 = rect.min + vec2((4.0 + 0.5) * sq, (6.0 + 0.5) * sq);
    let e3 = rect.min + vec2((4.0 + 0.5) * sq, (5.0 + 0.5) * sq);
    // Start the drag and let the board own the piece.
    frame(
        ctx,
        app,
        advance_clock(start),
        vec![pointer_moved(e2), pointer_button(e2, true)],
    );
    rename_live_state(app);
    reset_tracker(app);
    for i in 0..=frames {
        let t = i as f32 / frames.max(1) as f32;
        let pos = e2.lerp(e3, 0.5 + 0.45 * (t * std::f32::consts::TAU).sin());
        frame(ctx, app, advance_clock(start), vec![pointer_moved(pos)]);
    }
    // Release the piece so later scenarios do not start mid-drag.
    let last = e2.lerp(e3, 0.5);
    frame(
        ctx,
        app,
        advance_clock(start),
        vec![pointer_moved(last), pointer_button(last, false)],
    );
    Ok(measure(app))
}

fn rename_live_state(app: &mut App) {
    // Force a name so the state must exist; nothing else to prepare.
    let _ = app.live.as_mut().map(|s| s.board.last_rect);
}

fn load_review(app: &mut App) -> anyhow::Result<i64> {
    let games = app.db.recent_game_ids(app.active_profile, 600)?;
    let mut best: Option<(i64, usize)> = None;
    for g in games {
        if let Ok(Some(stored)) = app.db.latest_review(app.active_profile, g.id)
            && stored.accuracy_white.is_some()
        {
            let plies = app
                .db
                .review_moves(app.active_profile, stored.id)
                .map(|m| m.len())
                .unwrap_or(0);
            if best.is_none_or(|(_, n)| plies > n) {
                best = Some((g.id, plies));
            }
        }
    }
    best.map(|(id, _)| id)
        .ok_or_else(|| anyhow::anyhow!("no stored review found for this profile"))
}

fn open_review_screen(app: &mut App, id: i64) -> anyhow::Result<()> {
    app.route = Route::GameReview;
    let mut screen = ReviewScreen::default();
    screen.refresh_games(app);
    screen.open_game(app, id);
    for _ in 0..400 {
        screen.poll_io(app);
        if screen.open_job.is_none() && !screen.opening {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    if screen.view.is_none() {
        anyhow::bail!(
            "review game {id} did not open a stored view: {:?}",
            screen.error
        );
    }
    app.review = Some(screen);
    Ok(())
}

fn scenario_review_open(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    let id = load_review(app)?;
    open_review_screen(app, id)?;
    let start = clock_origin();
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

fn scenario_review_hold(
    ctx: &egui::Context,
    app: &mut App,
) -> anyhow::Result<crate::perf::FrameSummary> {
    let id = load_review(app)?;
    open_review_screen(app, id)?;
    if let Some(screen) = app.review.as_mut() {
        screen.ply = 0;
    }
    let start = clock_origin();
    for _ in 0..10 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    let held_from = Instant::now();
    // Keep the key pressed for three real seconds; the app's own repeat state
    // decides when steps happen (about 30 per second).
    while held_from.elapsed() < Duration::from_secs(3) {
        frame(
            ctx,
            app,
            advance_clock(start),
            vec![key_event(Key::ArrowRight, true)],
        );
    }
    // Release the key so later scenarios do not inherit a held ArrowRight.
    frame(
        ctx,
        app,
        advance_clock(start),
        vec![key_event(Key::ArrowRight, false)],
    );
    Ok(measure(app))
}

fn scenario_catalog_open(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::GameCatalog;
    app.catalog_ui.loaded = false;
    let start = clock_origin();
    let pos = pos2(900.0, 620.0);
    let opened = Instant::now();
    let mut open_frames = 0usize;
    loop {
        frame(ctx, app, advance_clock(start), vec![pointer_moved(pos)]);
        open_frames += 1;
        let ready = app.catalog_ui.error.is_some() || !app.catalog_ui.rows.is_empty();
        if ready || opened.elapsed() > Duration::from_secs(30) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    eprintln!(
        "catalog open: ms={:.1} frames={} rows={} error={}",
        opened.elapsed().as_secs_f64() * 1000.0,
        open_frames,
        app.catalog_ui.rows.len(),
        app.catalog_ui.error.is_some()
    );
    reset_tracker(app);
    for i in 0..=frames {
        let dy = if i % 120 < 100 { -90.0 } else { 90.0 };
        frame(
            ctx,
            app,
            advance_clock(start),
            vec![pointer_moved(pos), wheel_event(dy)],
        );
    }
    Ok(measure(app))
}

fn scenario_scroll_catalog(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::GameCatalog;
    app.catalog_ui.loaded = false;
    let start = clock_origin();
    let pos = pos2(900.0, 620.0);
    // Wait for the lazy worker load so scroll timings measure the table, not
    // the loading card.
    let opened = Instant::now();
    loop {
        frame(ctx, app, advance_clock(start), vec![pointer_moved(pos)]);
        let ready = app.catalog_ui.error.is_some() || !app.catalog_ui.rows.is_empty();
        if ready || opened.elapsed() > Duration::from_secs(30) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), vec![pointer_moved(pos)]);
    }
    reset_tracker(app);
    for i in 0..=frames {
        // Scroll down mostly, with periodic upward nudges so the visible
        // window keeps moving through the table.
        let dy = if i % 120 < 100 { -90.0 } else { 90.0 };
        frame(
            ctx,
            app,
            advance_clock(start),
            vec![pointer_moved(pos), wheel_event(dy)],
        );
    }
    Ok(measure(app))
}

fn scenario_scroll_moves(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    let id = load_review(app)?;
    open_review_screen(app, id)?;
    let start = clock_origin();
    // The right-hand rail holds the move list inside its own ScrollArea.
    let pos = pos2(1650.0, 640.0);
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), vec![pointer_moved(pos)]);
    }
    if let Some(screen) = app.review.as_mut() {
        screen.ply = 0;
    }
    reset_tracker(app);
    for i in 0..=frames {
        let dy = if i % 120 < 100 { -90.0 } else { 90.0 };
        frame(
            ctx,
            app,
            advance_clock(start),
            vec![pointer_moved(pos), wheel_event(dy)],
        );
    }
    Ok(measure(app))
}

/// Put a stable cached evaluation on the explorer's starting position so the
/// Training scenarios measure the screen rather than a Stockfish search.
fn prime_opening_eval(app: &mut App) -> anyhow::Result<()> {
    let game = crate::chess_core::Game::new();
    let hash = game.hash();
    let eval = CachedEval {
        hash,
        fen: game.fen(),
        depth: 14,
        cp: 18,
        mate: None,
        best_uci: Some("e2e4".into()),
        pv: vec!["e2e4".into(), "e7e5".into()],
        engine: "perf-fixture".into(),
        updated_at: 1_700_000_000,
    };
    let _guard = crate::ui_thread::suspend_ui_thread();
    app.db.save_opening_eval(&eval)?;
    Ok(())
}

/// Drive Training frames until seeding, pack import, library parsing and the
/// explorer reads have settled. Poll sleeps only between frames.
fn wait_training_ready(ctx: &egui::Context, app: &mut App, start: Instant) -> anyhow::Result<()> {
    let wait_from = Instant::now();
    loop {
        frame(ctx, app, advance_clock(start), Vec::new());
        let ready = app
            .training
            .as_ref()
            .is_some_and(|state| state.perf_ready());
        if ready {
            return Ok(());
        }
        if wait_from.elapsed() > Duration::from_secs(30) {
            anyhow::bail!("training screen did not finish seeding within 30 s");
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Stop a session left running by an earlier scenario, so the next scenario's
/// Toggle starts its own session rather than ending the previous one.
fn stop_training_session(app: &mut App) {
    for _ in 0..2 {
        let active = app
            .training
            .as_ref()
            .is_some_and(|state| state.perf_has_active_session());
        if !active {
            return;
        }
        training::handle_shortcut(app, TrainingKey::Toggle, crate::data::now());
    }
}

fn scenario_training_explore(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    prime_opening_eval(app)?;
    app.route = Route::Training;
    let start = clock_origin();
    wait_training_ready(ctx, app, start)?;
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

fn scenario_training_drill(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    prime_opening_eval(app)?;
    app.route = Route::Training;
    let start = clock_origin();
    wait_training_ready(ctx, app, start)?;
    if let Some(state) = app.training.as_mut() {
        state.perf_prepare_drill();
    }
    stop_training_session(app);
    training::handle_shortcut(app, TrainingKey::Toggle, crate::data::now());
    for _ in 0..4 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    if !app
        .training
        .as_ref()
        .is_some_and(|state| state.perf_has_active_session())
    {
        anyhow::bail!(
            "training_drill needs a profile with at least one repertoire line; \
             point XDG_DATA_HOME at a seeded fixture"
        );
    }
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

/// Import a small read lesson (with an arrow and a highlight) once so the
/// Learn and Lesson Player scenarios measure installed content and stepping.
fn ensure_perf_course(app: &mut App) -> anyhow::Result<i64> {
    use crate::learn::course::{Arrow, Course, Highlight, Lesson, LessonKind, LessonMove};
    let profile = app.active_profile;
    let _guard = crate::ui_thread::suspend_ui_thread();
    let courses = app.db.list_courses(profile)?;
    if let Some(course) = courses.iter().find(|c| c.slug == "perf-step10") {
        let lessons = app.db.course_lessons(profile, course.id)?;
        if let Some(lesson) = lessons.into_iter().find(|l| l.key == "perf-line") {
            return Ok(lesson.id);
        }
    }
    let plies = [
        ("e4", "White takes the centre."),
        ("e5", "Black answers in the centre."),
        ("Nf3", "White develops a knight."),
        ("Nc6", "Black develops a knight."),
        ("Bc4", "The bishop aims at f7."),
        ("Bc5", "Black mirrors the bishop."),
        ("c3", "White prepares d4."),
        ("Nf6", "Black attacks e4."),
        ("d4", "White opens the centre."),
        ("exd4", "Black captures the pawn."),
        ("cxd4", "White recaptures."),
        ("Bb4+", "Black gives check."),
    ];
    let moves = plies
        .iter()
        .enumerate()
        .map(|(i, (san, comment))| {
            let mut mv = LessonMove {
                san: (*san).into(),
                comment: (*comment).into(),
                ..Default::default()
            };
            if i == 0 {
                mv.arrows = Arrow::parse_list("Ge2e4");
                mv.highlights = Highlight::parse_list("Ge4");
            }
            mv
        })
        .collect();
    let course = Course {
        id: "perf-step10".into(),
        title: "Performance sample".into(),
        author: "Chesstle".into(),
        version: "1.0".into(),
        language: "en".into(),
        licence: "CC-BY-4.0".into(),
        created: "2026-12-17".into(),
        description: "Small course used by the performance harness.".into(),
        lessons: vec![Lesson {
            key: "perf-line".into(),
            order: 0,
            kind: LessonKind::Read,
            title: "Italian Game line".into(),
            intro: "Step through the opening moves.".into(),
            moves,
            ..Lesson::default()
        }],
        assets: Default::default(),
    };
    app.db.import_course(profile, &course)?;
    let courses = app.db.list_courses(profile)?;
    let course = courses
        .iter()
        .find(|c| c.slug == "perf-step10")
        .ok_or_else(|| anyhow::anyhow!("perf course did not import"))?;
    let lessons = app.db.course_lessons(profile, course.id)?;
    lessons
        .into_iter()
        .find(|l| l.key == "perf-line")
        .map(|l| l.id)
        .ok_or_else(|| anyhow::anyhow!("perf lesson missing"))
}

/// Drive Learn frames until the course list (including the bundled endgame
/// curriculum seed) has loaded.
fn wait_learn_ready(ctx: &egui::Context, app: &mut App, start: Instant) -> anyhow::Result<()> {
    let from = Instant::now();
    loop {
        frame(ctx, app, advance_clock(start), Vec::new());
        let ready = app.learn_ui.error.is_some() || !app.learn_ui.courses.is_empty();
        if ready {
            return Ok(());
        }
        if from.elapsed() > Duration::from_secs(30) {
            anyhow::bail!("learn hub did not finish loading within 30 s");
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn scenario_learn_home(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    ensure_perf_course(app)?;
    app.learn_ui = crate::ui::screens::learn::LearnUi::default();
    app.route = Route::LearnHome;
    let start = clock_origin();
    wait_learn_ready(ctx, app, start)?;
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

fn open_perf_lesson(ctx: &egui::Context, app: &mut App, lesson_id: i64) -> anyhow::Result<()> {
    crate::ui::screens::lesson::open_lesson(app, lesson_id, ctx);
    let start = clock_origin();
    let from = Instant::now();
    loop {
        frame(ctx, app, advance_clock(start), Vec::new());
        let ready = app
            .lesson_player
            .as_ref()
            .is_some_and(|s| s.session.is_some() || s.error.is_some());
        if ready {
            break;
        }
        if from.elapsed() > Duration::from_secs(30) {
            anyhow::bail!("lesson player did not finish loading within 30 s");
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    if let Some(error) = app.lesson_player.as_ref().and_then(|s| s.error.clone()) {
        anyhow::bail!("lesson player failed: {error}");
    }
    Ok(())
}

fn scenario_lesson_player(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    let lesson_id = ensure_perf_course(app)?;
    open_perf_lesson(ctx, app, lesson_id)?;
    let start = clock_origin();
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

fn scenario_latency_lesson_step(
    ctx: &egui::Context,
    app: &mut App,
) -> anyhow::Result<crate::perf::FrameSummary> {
    let lesson_id = ensure_perf_course(app)?;
    open_perf_lesson(ctx, app, lesson_id)?;
    let start = clock_origin();
    for _ in 0..5 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    let iterations = latency_iterations().max(4);
    for i in 0..iterations {
        let key = if i % 2 == 0 {
            Key::ArrowRight
        } else {
            Key::ArrowLeft
        };
        frame(ctx, app, advance_clock(start), vec![key_event(key, true)]);
        frame(ctx, app, advance_clock(start), vec![key_event(key, false)]);
    }
    let got = latency_samples(Kind::ArrowStep);
    if got != iterations {
        anyhow::bail!("lesson step recorded {got}/{iterations} samples");
    }
    Ok(measure(app))
}

fn scenario_endgames_tab(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    prime_opening_eval(app)?;
    app.route = Route::Training;
    let start = clock_origin();
    frame(ctx, app, advance_clock(start), Vec::new());
    if let Some(state) = app.training.as_mut() {
        state.perf_prepare_endgames();
    }
    wait_training_ready(ctx, app, start)?;
    let from = Instant::now();
    loop {
        frame(ctx, app, advance_clock(start), Vec::new());
        if app.endgames.perf_ready() {
            break;
        }
        if from.elapsed() > Duration::from_secs(30) {
            anyhow::bail!("endgames tab did not finish probing within 30 s");
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

/// Seed a deterministic 300-node, 25-layer pathway graph directly through the
/// real persistence path so the Pathway Map scenarios measure drawing a large
/// graph rather than a small profile-derived plan. Every node carries a
/// middlegame lesson payload pointing at a shipped lesson.
fn ensure_perf_pathway(app: &mut App) -> anyhow::Result<usize> {
    use crate::learn::pathway::{NodeKind, PathwayPlan, PlannedEdge, PlannedNode};
    let profile = app.active_profile;
    let _guard = crate::ui_thread::suspend_ui_thread();
    let existing = app.db.pathway_graph(profile)?.nodes.len();
    if existing >= 300 {
        return Ok(existing);
    }
    const PER_LAYER: usize = 12;
    let mut plan = PathwayPlan::default();
    for i in 0..300usize {
        let kind = match i % 5 {
            0 => NodeKind::Tactic,
            1 => NodeKind::Mistake,
            2 => NodeKind::Opening,
            3 => NodeKind::Endgame,
            _ => NodeKind::Middlegame,
        };
        let state = match i % 4 {
            0 => "available",
            1 => "locked",
            2 => "mastered",
            _ => "in_progress",
        };
        plan.nodes.push(PlannedNode {
            source_key: format!("perf:node:{i}"),
            kind,
            title: format!("Performance step {}", i + 1),
            payload_json:
                r#"{"role":"middlegame","structure":"carlsbad","lesson_key":"middlegame-carlsbad","label":"Carlsbad"}"#
                    .into(),
            state: state.into(),
            weakness: 1.0 - i as f64 / 400.0,
            layer: (i / PER_LAYER) as u32,
            sort_order: (i % PER_LAYER) as u32,
        });
    }
    for i in 0..300usize {
        if (i + 1) % PER_LAYER != 0 && i + 1 < 300 {
            plan.edges.push(PlannedEdge {
                parent_key: format!("perf:node:{i}"),
                child_key: format!("perf:node:{}", i + 1),
            });
        }
    }
    let now = crate::data::now();
    app.db
        .save_pathway_plan(profile, &plan, now)
        .map_err(|e| anyhow::anyhow!("could not seed the perf pathway: {e}"))
}

/// Drive Puzzles frames until the bundled pack import (first run on a fresh
/// fixture), the bank totals and the first puzzle have settled. The pack
/// import only runs once per fixture, so later runs return quickly.
fn wait_puzzles_ready(ctx: &egui::Context, app: &mut App, start: Instant) -> anyhow::Result<()> {
    let from = Instant::now();
    loop {
        frame(ctx, app, advance_clock(start), Vec::new());
        // The bundled pack import is an app-level job: wait for it to finish
        // (poll_puzzle_import then invalidates the screen, which reloads the
        // bank totals) before accepting the screen as ready.
        if app.puzzle_import_job.is_none() && app.puzzles_ui.perf_ready() {
            return Ok(());
        }
        if from.elapsed() > Duration::from_secs(240) {
            anyhow::bail!(
                "puzzles screen did not finish loading within 240 s (bank={})",
                app.puzzles_ui.perf_bank_count()
            );
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn scenario_puzzles_open(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::Puzzles;
    app.puzzles_ui = crate::ui::screens::puzzles::PuzzlesUi::default();
    let start = clock_origin();
    wait_puzzles_ready(ctx, app, start)?;
    if app.puzzles_ui.perf_bank_count() <= 0 {
        anyhow::bail!("puzzles_open needs a puzzle bank; the bundled pack did not import");
    }
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

fn scenario_puzzles_rush(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::Puzzles;
    app.puzzles_ui = crate::ui::screens::puzzles::PuzzlesUi::default();
    let start = clock_origin();
    wait_puzzles_ready(ctx, app, start)?;
    let mut state = std::mem::take(&mut app.puzzles_ui);
    state.perf_begin_rush(app);
    app.puzzles_ui = state;
    wait_puzzles_ready(ctx, app, start)?;
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

fn scenario_puzzles_daily(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::Puzzles;
    app.puzzles_ui = crate::ui::screens::puzzles::PuzzlesUi::default();
    let start = clock_origin();
    wait_puzzles_ready(ctx, app, start)?;
    let mut state = std::mem::take(&mut app.puzzles_ui);
    state.perf_begin_daily(app);
    app.puzzles_ui = state;
    wait_puzzles_ready(ctx, app, start)?;
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

fn scenario_vision_trainer(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    prime_opening_eval(app)?;
    app.route = Route::Training;
    app.vision_ui = crate::ui::screens::vision::VisionUi::default();
    training::select_tab(app, 2);
    let start = clock_origin();
    let from = Instant::now();
    loop {
        frame(ctx, app, advance_clock(start), Vec::new());
        let ready = app.vision_ui.perf_ready()
            && app
                .training
                .as_ref()
                .is_some_and(|state| state.perf_ready());
        if ready {
            break;
        }
        if from.elapsed() > Duration::from_secs(30) {
            anyhow::bail!("vision trainer did not settle within 30 s");
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    app.vision_ui.perf_start();
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

fn scenario_theme_editor(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::ThemeEditor;
    app.store_editor_state(Default::default());
    let start = clock_origin();
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

fn scenario_latency_puzzles_action(
    ctx: &egui::Context,
    app: &mut App,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::Puzzles;
    app.puzzles_ui = crate::ui::screens::puzzles::PuzzlesUi::default();
    let start = clock_origin();
    wait_puzzles_ready(ctx, app, start)?;
    for _ in 0..5 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    let iterations = latency_iterations().max(4);
    for i in 0..iterations {
        let key = match i % 4 {
            0 => Key::H,
            1 => Key::S,
            2 => Key::R,
            _ => Key::Enter,
        };
        frame(ctx, app, advance_clock(start), vec![key_event(key, true)]);
        frame(ctx, app, advance_clock(start), vec![key_event(key, false)]);
    }
    let got = latency_samples(Kind::PuzzleAction);
    if got != iterations {
        anyhow::bail!("puzzle action recorded {got}/{iterations} samples");
    }
    Ok(measure(app))
}

/// Drive Pathway Map frames until the seeded graph has loaded.
fn wait_pathway_ready(ctx: &egui::Context, app: &mut App, start: Instant) -> anyhow::Result<()> {
    let from = Instant::now();
    loop {
        frame(ctx, app, advance_clock(start), Vec::new());
        if app.pathway_ui.perf_ready() {
            return Ok(());
        }
        if from.elapsed() > Duration::from_secs(30) {
            anyhow::bail!("pathway screen did not finish loading within 30 s");
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn scenario_pathway_open(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    ensure_perf_pathway(app)?;
    app.route = Route::PathwayMap;
    app.pathway_ui = crate::ui::screens::pathway::PathwayUi::default();
    let start = clock_origin();
    wait_pathway_ready(ctx, app, start)?;
    let nodes = app.pathway_ui.perf_node_count();
    if nodes < 300 {
        anyhow::bail!("pathway_open_300 expected at least 300 nodes, got {nodes}");
    }
    for _ in 0..20 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for _ in 0..=frames {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    Ok(measure(app))
}

fn scenario_pathway_pan_zoom(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    ensure_perf_pathway(app)?;
    app.route = Route::PathwayMap;
    app.pathway_ui = crate::ui::screens::pathway::PathwayUi::default();
    let start = clock_origin();
    wait_pathway_ready(ctx, app, start)?;
    for _ in 0..10 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    for i in 0..=frames {
        let key = match (i / 2) % 6 {
            0 => Key::ArrowRight,
            1 => Key::ArrowDown,
            2 => Key::Plus,
            3 => Key::Minus,
            4 => Key::Num0,
            _ => Key::ArrowLeft,
        };
        frame(
            ctx,
            app,
            advance_clock(start),
            vec![key_event(key, i % 2 == 0)],
        );
    }
    Ok(measure(app))
}

fn scenario_latency_pathway_command(
    ctx: &egui::Context,
    app: &mut App,
) -> anyhow::Result<crate::perf::FrameSummary> {
    ensure_perf_pathway(app)?;
    app.route = Route::PathwayMap;
    app.pathway_ui = crate::ui::screens::pathway::PathwayUi::default();
    let start = clock_origin();
    wait_pathway_ready(ctx, app, start)?;
    for _ in 0..5 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    let iterations = latency_iterations().max(4);
    for i in 0..iterations {
        let key = match i % 6 {
            0 => Key::ArrowRight,
            1 => Key::ArrowDown,
            2 => Key::Plus,
            3 => Key::Minus,
            4 => Key::Num0,
            _ => Key::ArrowLeft,
        };
        frame(ctx, app, advance_clock(start), vec![key_event(key, true)]);
        frame(ctx, app, advance_clock(start), vec![key_event(key, false)]);
    }
    let got = latency_samples(Kind::PathwayCommand);
    if got != iterations {
        anyhow::bail!("pathway command recorded {got}/{iterations} samples");
    }
    Ok(measure(app))
}

fn scenario_latency_training_step(
    ctx: &egui::Context,
    app: &mut App,
) -> anyhow::Result<crate::perf::FrameSummary> {
    prime_opening_eval(app)?;
    app.route = Route::Training;
    let start = clock_origin();
    wait_training_ready(ctx, app, start)?;
    if let Some(state) = app.training.as_mut() {
        state.perf_prepare_learn();
    }
    stop_training_session(app);
    training::handle_shortcut(app, TrainingKey::Toggle, crate::data::now());
    for _ in 0..4 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    if !app
        .training
        .as_ref()
        .is_some_and(|state| state.perf_has_active_session())
    {
        anyhow::bail!("latency_training_step needs a profile with at least one repertoire line");
    }
    for _ in 0..5 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    let iterations = latency_iterations().max(4);
    for i in 0..iterations {
        let key = if i % 2 == 0 {
            Key::ArrowRight
        } else {
            Key::ArrowLeft
        };
        frame(ctx, app, advance_clock(start), vec![key_event(key, true)]);
        frame(ctx, app, advance_clock(start), vec![key_event(key, false)]);
    }
    let got = latency_samples(Kind::ArrowStep);
    if got != iterations {
        anyhow::bail!("training step recorded {got}/{iterations} samples");
    }
    Ok(measure(app))
}

fn scenario_latency_arrow(
    ctx: &egui::Context,
    app: &mut App,
) -> anyhow::Result<crate::perf::FrameSummary> {
    let id = load_review(app)?;
    open_review_screen(app, id)?;
    if let Some(screen) = app.review.as_mut() {
        screen.goto(0);
    }
    let start = clock_origin();
    for _ in 0..5 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    let iterations = latency_iterations().max(4);
    for i in 0..iterations {
        let key = if i % 2 == 0 {
            Key::ArrowRight
        } else {
            Key::ArrowLeft
        };
        frame(ctx, app, advance_clock(start), vec![key_event(key, true)]);
        frame(ctx, app, advance_clock(start), vec![key_event(key, false)]);
    }
    let got = latency_samples(Kind::ArrowStep);
    if got != iterations {
        anyhow::bail!("arrow step recorded {got}/{iterations} samples");
    }
    Ok(measure(app))
}

fn scenario_latency_drag_start(
    ctx: &egui::Context,
    app: &mut App,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::LiveGame;
    app.live = Some(LiveGameState::new());
    let start = clock_origin();
    for _ in 0..4 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    let (e2, e3, _) = board_corners(app)?;
    let drag_to = e2 + (e3 - e2) * 0.45;
    reset_tracker(app);
    let iterations = latency_iterations().max(4);
    for _ in 0..iterations {
        frame(
            ctx,
            app,
            advance_clock(start),
            vec![pointer_moved(e2), pointer_button(e2, true)],
        );
        frame(ctx, app, advance_clock(start), vec![pointer_moved(drag_to)]);
        // Release over the origin so no move is played and the drag resets.
        frame(
            ctx,
            app,
            advance_clock(start),
            vec![pointer_moved(e2), pointer_button(e2, false)],
        );
    }
    let got = latency_samples(Kind::DragStart);
    if got != iterations {
        anyhow::bail!("drag start recorded {got}/{iterations} samples");
    }
    Ok(measure(app))
}

fn scenario_latency_drop(
    ctx: &egui::Context,
    app: &mut App,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::LiveGame;
    app.bot_think_delay = ThinkDelay::Off;
    let start = clock_origin();
    let iterations = latency_iterations().max(4);
    app.live = Some(LiveGameState::new());
    for _ in 0..4 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    let (e2, e3, e4) = board_corners(app)?;
    reset_tracker(app);
    for _ in 0..iterations {
        // Fresh game so each drop is the same legal white move e2-e4.
        app.live = Some(LiveGameState::new());
        frame(ctx, app, advance_clock(start), Vec::new());
        frame(ctx, app, advance_clock(start), Vec::new());
        frame(
            ctx,
            app,
            advance_clock(start),
            vec![pointer_moved(e2), pointer_button(e2, true)],
        );
        frame(ctx, app, advance_clock(start), vec![pointer_moved(e3)]);
        frame(
            ctx,
            app,
            advance_clock(start),
            vec![pointer_moved(e4), pointer_button(e4, false)],
        );
        // Cancel the opponent search this test move started.
        app.engine.stop(EngineRole::Opponent);
    }
    let got = latency_samples(Kind::DropPlaced);
    if got != iterations {
        anyhow::bail!("drop placed recorded {got}/{iterations} samples");
    }
    Ok(measure(app))
}

fn wait_engine_ready(ctx: &egui::Context, app: &mut App, start: Instant) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        frame(ctx, app, advance_clock(start), Vec::new());
        if app.engine.is_ready(EngineRole::Opponent) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            anyhow::bail!("opponent engine did not become ready");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn scenario_latency_bot_reply(
    ctx: &egui::Context,
    app: &mut App,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.bot_think_delay = ThinkDelay::Off;
    app.route = Route::LiveGame;
    app.live = Some(LiveGameState::new());
    let start = clock_origin();
    wait_engine_ready(ctx, app, start)?;
    for _ in 0..4 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    let iterations: usize = std::env::var("CT_PERF_BOT_SAMPLES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8);
    reset_tracker(app);
    for _ in 0..iterations {
        app.live = Some(LiveGameState::new());
        for _ in 0..3 {
            frame(ctx, app, advance_clock(start), Vec::new());
        }
        // e2-e4 with the drag path the board expects.
        let (e2, e3, e4) = board_corners(app)?;
        frame(
            ctx,
            app,
            advance_clock(start),
            vec![pointer_moved(e2), pointer_button(e2, true)],
        );
        frame(ctx, app, advance_clock(start), vec![pointer_moved(e3)]);
        frame(
            ctx,
            app,
            advance_clock(start),
            vec![pointer_moved(e4), pointer_button(e4, false)],
        );
        // Wait for the opponent's reply to be applied and drawn.
        let before = latency_samples(Kind::BotReply);
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            frame(ctx, app, advance_clock(start), Vec::new());
            if latency_samples(Kind::BotReply) > before {
                break;
            }
            if Instant::now() >= deadline {
                anyhow::bail!(
                    "bot did not reply; engine ready={} error={:?}",
                    app.engine.is_ready(EngineRole::Opponent),
                    app.live.as_ref().and_then(|s| s.error.clone())
                );
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        app.live = Some(LiveGameState::new());
    }
    for kind in [Kind::BotReply, Kind::BotReplyDraw] {
        let got = latency_samples(kind);
        if got != iterations {
            anyhow::bail!("{} recorded {got}/{iterations} samples", kind.key());
        }
    }
    Ok(measure(app))
}

fn scenario_latency_sidebar(
    ctx: &egui::Context,
    app: &mut App,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::Home;
    let start = clock_origin();
    for _ in 0..4 {
        frame(ctx, app, advance_clock(start), Vec::new());
    }
    reset_tracker(app);
    let iterations = latency_iterations().max(4);
    for i in 0..iterations {
        let target = if i % 2 == 0 {
            Route::BotLadder
        } else {
            Route::Home
        };
        let rect: Rect = ctx
            .data(|d| d.get_temp(egui::Id::unique(("nav-item-rect", target))))
            .ok_or_else(|| anyhow::anyhow!("sidebar item {target:?} has no rect"))?;
        let c = rect.center();
        frame(ctx, app, advance_clock(start), vec![pointer_moved(c)]);
        frame(
            ctx,
            app,
            advance_clock(start),
            vec![pointer_moved(c), pointer_button(c, true)],
        );
        frame(
            ctx,
            app,
            advance_clock(start),
            vec![pointer_moved(c), pointer_button(c, false)],
        );
        if app.route != target {
            anyhow::bail!("sidebar click did not navigate to {target:?}");
        }
    }
    let got = latency_samples(Kind::SidebarClick);
    if got != iterations {
        anyhow::bail!("sidebar click recorded {got}/{iterations} samples");
    }
    Ok(measure(app))
}

fn scenario_latency_resize(
    ctx: &egui::Context,
    app: &mut App,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::Home;
    let start = clock_origin();
    frame(ctx, app, advance_clock(start), Vec::new());
    reset_tracker(app);
    let iterations = latency_iterations().max(4);
    for i in 0..iterations {
        let (w, h) = if i % 2 == 0 {
            (WIDTH - 120.0, HEIGHT - 60.0)
        } else {
            (WIDTH - 240.0, HEIGHT - 100.0)
        };
        frame_sized(ctx, app, advance_clock(start), Vec::new(), w, h);
    }
    let got = latency_samples(Kind::WindowResize);
    if got != iterations {
        anyhow::bail!("window resize recorded {got}/{iterations} samples");
    }
    Ok(measure(app))
}
