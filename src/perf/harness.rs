//! Scripted, headless performance harness.
//!
//! Enabled by `CT_PERF_OUT=/path/to/results.txt`. It boots the real `App`
//! against the profile database under the normal data directory (so point
//! `XDG_DATA_HOME` at a copy when testing) and drives `App::draw` through a
//! bare `egui::Context` at 1920x1080 with synthesized input. Each scenario runs
//! on the same code path as the native window; the only thing skipped is the
//! GPU upload/present step. `CT_PERF_SCENARIOS=home,live_idle` narrows the run
//! and `CT_PERF_FRAMES` overrides the 600-frame sample size.

use std::time::{Duration, Instant};

use egui::{
    pos2, vec2, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2,
    RawInput, Rect, TouchPhase,
};

use crate::app::{App, Route};
use crate::assets::fonts;
use crate::ui::screens::game_review::ReviewScreen;
use crate::ui::screens::live_game::LiveGameState;

const WIDTH: f32 = 1920.0;
const HEIGHT: f32 = 1080.0;

const DEFAULT_SCENARIOS: &[&str] = &[
    "home_idle",
    "live_idle",
    "drag_piece",
    "review_hold_right",
    "review_open",
    "scroll_catalog",
    "scroll_moves",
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

    for name in wanted {
        let result = match name.as_str() {
            "home_idle" => scenario_home(&ctx, &mut app, frames),
            "live_idle" => scenario_live(&ctx, &mut app, frames),
            "drag_piece" => scenario_drag(&ctx, &mut app, frames),
            "review_hold_right" => scenario_review_hold(&ctx, &mut app),
            "review_open" => scenario_review_open(&ctx, &mut app, frames),
            "scroll_catalog" => scenario_scroll_catalog(&ctx, &mut app, frames),
            "scroll_moves" => scenario_scroll_moves(&ctx, &mut app, frames),
            other => {
                eprintln!("unknown perf scenario: {other}");
                continue;
            }
        };
        let s = result?;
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
    }

    std::fs::write(&out_path, out)?;
    Ok(())
}

fn frame(ctx: &egui::Context, app: &mut App, time: f64, events: Vec<Event>) {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDTH, HEIGHT))),
        time: Some(time),
        predicted_dt: 1.0 / 60.0,
        focused: true,
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(raw, |ui| app.draw(ui));
    // Include tessellation in the frame cost, like eframe does. Texture deltas
    // are generated once per cached texture and dropped (no GPU in headless).
    let _ = ctx.tessellate(std::mem::take(&mut output.shapes), 1.0);
    output.drop_without_applying_deltas();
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

fn advance_clock(start: Instant) -> f64 {
    start.elapsed().as_secs_f64()
}

fn scenario_home(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::Home;
    let start = Instant::now();
    for _ in 0..30 {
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
    let start = Instant::now();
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
    let start = Instant::now();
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
    frame(ctx, app, advance_clock(start), vec![pointer_moved(e2), pointer_button(e2, true)]);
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
        if let Ok(Some(stored)) = app.db.latest_review(g.id) {
            if stored.accuracy_white.is_some() {
                let plies = app.db.review_moves(stored.id).map(|m| m.len()).unwrap_or(0);
                if best.is_none_or(|(_, n)| plies > n) {
                    best = Some((g.id, plies));
                }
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
        anyhow::bail!("review game {id} did not open a stored view: {:?}", screen.error);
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
    let start = Instant::now();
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
    let start = Instant::now();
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

fn scenario_scroll_catalog(
    ctx: &egui::Context,
    app: &mut App,
    frames: usize,
) -> anyhow::Result<crate::perf::FrameSummary> {
    app.route = Route::GameCatalog;
    app.catalog_ui.loaded = false;
    let start = Instant::now();
    let pos = pos2(900.0, 620.0);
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
    let start = Instant::now();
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
