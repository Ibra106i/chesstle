//! Input-to-presented latency probe.
//!
//! Each measured interaction has a start instant captured when the input event
//! reaches the app (inside `raw_input_hook` natively, or `capture_input` in the
//! headless harness) and a completion instant when the frame that reflects it
//! finishes presenting. Native present completion comes from eframe's own
//! `profiling::scope!("swap_buffers")` span; the harness marks it right after
//! tessellation. Recording the frame's reflected kinds until present means a
//! sample measures the whole path input to frame to present, not just the time
//! spent inside the draw callback.
//!
//! OS input queues are not timestamped by winit, so the start is the moment
//! the event batch reaches eframe. That part of the path is outside the app;
//! the docs state this boundary alongside the numbers.

use std::cell::RefCell;
use std::time::Instant;

use egui::{Event, Key, PointerButton, RawInput};

use super::WINDOW;

/// One measured interaction path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Arrow/Home/End key to the board showing the new ply.
    ArrowStep,
    /// Primary press to the dragged piece being drawn under the pointer.
    DragStart,
    /// Pointer release/drop to the moved piece being placed on the board.
    DropPlaced,
    /// Move input to the opponent's reply being drawn on the board.
    BotReply,
    /// Bestmove reaching the interface loop to the reply being drawn (the
    /// part of [`Kind::BotReply`] after Stockfish has finished searching).
    BotReplyDraw,
    /// Sidebar navigation click to the destination screen being drawn.
    SidebarClick,
    /// Window resize event to the resized layout being drawn.
    WindowResize,
    /// Puzzle key (H, S, R, Enter or Space) to the updated board or feedback
    /// being drawn.
    PuzzleAction,
    /// Pathway Map key (arrows, plus, minus, 0 or Enter) to the panned,
    /// zoomed or reset view being drawn.
    PathwayCommand,
}

impl Kind {
    pub const COUNT: usize = 9;
    pub const ALL: [Kind; Self::COUNT] = [
        Kind::ArrowStep,
        Kind::DragStart,
        Kind::DropPlaced,
        Kind::BotReply,
        Kind::BotReplyDraw,
        Kind::SidebarClick,
        Kind::WindowResize,
        Kind::PuzzleAction,
        Kind::PathwayCommand,
    ];

    pub fn index(self) -> usize {
        match self {
            Kind::ArrowStep => 0,
            Kind::DragStart => 1,
            Kind::DropPlaced => 2,
            Kind::BotReply => 3,
            Kind::BotReplyDraw => 4,
            Kind::SidebarClick => 5,
            Kind::WindowResize => 6,
            Kind::PuzzleAction => 7,
            Kind::PathwayCommand => 8,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Kind::ArrowStep => "arrow_step",
            Kind::DragStart => "drag_start",
            Kind::DropPlaced => "drop_placed",
            Kind::BotReply => "click_bot_reply",
            Kind::BotReplyDraw => "bot_reply_draw",
            Kind::SidebarClick => "sidebar_click",
            Kind::WindowResize => "window_resize",
            Kind::PuzzleAction => "puzzle_action",
            Kind::PathwayCommand => "pathway_command",
        }
    }
}

const NAV_KEYS: [Key; 6] = [
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::ArrowUp,
    Key::ArrowDown,
    Key::Home,
    Key::End,
];

#[derive(Clone, Copy, Debug, Default)]
pub struct LatencySummary {
    pub samples: usize,
    pub p50_ms: f32,
    pub p95_ms: f32,
    pub p99_ms: f32,
    pub max_ms: f32,
}

struct Probe {
    pending: [Option<Instant>; Kind::COUNT],
    reflected: Vec<Kind>,
    samples: [Vec<f32>; Kind::COUNT],
    frame_input_at: Option<Instant>,
    /// Kinds whose input event arrived in the current frame (bit by index).
    frame_kinds: u16,
    last_screen: Option<egui::Vec2>,
    swap_started: Option<Instant>,
    swap_samples: Vec<f32>,
}

impl Probe {
    fn new() -> Self {
        Self {
            pending: [None; Kind::COUNT],
            reflected: Vec::new(),
            samples: std::array::from_fn(|_| Vec::new()),
            frame_input_at: None,
            frame_kinds: 0,
            last_screen: None,
            swap_started: None,
            swap_samples: Vec::new(),
        }
    }

    fn push_sample(ring: &mut Vec<f32>, ms: f32) {
        if ring.len() == WINDOW {
            ring.remove(0);
        }
        ring.push(ms);
    }

    fn start(&mut self, kind: Kind, at: Instant) {
        self.pending[kind.index()] = Some(at);
    }

    fn reflect(&mut self, kind: Kind) {
        if self.pending[kind.index()].is_some() && !self.reflected.contains(&kind) {
            self.reflected.push(kind);
        }
    }

    fn present(&mut self, at: Instant) {
        let reflected = std::mem::take(&mut self.reflected);
        for kind in reflected {
            if let Some(start) = self.pending[kind.index()].take() {
                let ms = at.duration_since(start).as_secs_f32() * 1000.0;
                Self::push_sample(&mut self.samples[kind.index()], ms);
            }
        }
        self.frame_input_at = None;
        self.frame_kinds = 0;
    }
}

thread_local! {
    static PROBE: RefCell<Probe> = RefCell::new(Probe::new());
}

/// Snapshot the input batch reaching the app and classify the interactions it
/// starts. Called from `App::raw_input_hook` natively and by the perf harness
/// before driving a frame, so both paths timestamp input at the same point.
pub fn capture_input(raw: &RawInput) {
    let now = Instant::now();
    let mut saw_any = false;
    let mut arrow = false;
    let mut press = false;
    let mut release = false;
    let mut puzzle_key = false;
    let mut pathway_key = false;

    for event in &raw.events {
        match event {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !modifiers.ctrl && !modifiers.command && !modifiers.alt => {
                if NAV_KEYS.contains(key) {
                    saw_any = true;
                    arrow = true;
                    pathway_key = true;
                } else {
                    if matches!(key, Key::H | Key::S | Key::R | Key::Enter | Key::Space) {
                        saw_any = true;
                        puzzle_key = true;
                    }
                    if matches!(
                        key,
                        Key::Plus | Key::Equals | Key::Minus | Key::Num0 | Key::Enter
                    ) {
                        saw_any = true;
                        pathway_key = true;
                    }
                }
            }
            Event::PointerButton {
                button: PointerButton::Primary,
                pressed: true,
                ..
            } => {
                saw_any = true;
                press = true;
            }
            Event::PointerButton {
                button: PointerButton::Primary,
                pressed: false,
                ..
            } => {
                saw_any = true;
                release = true;
            }
            _ => {}
        }
    }

    let size = raw.screen_rect.map(|rect| rect.size());
    PROBE.with(|cell| {
        let mut probe = cell.borrow_mut();
        // If the previous frame's reflected interactions never reached a
        // present hook (for example a hidden window), record them now rather
        // than leaking their pending timestamps into the next interaction.
        if !probe.reflected.is_empty() {
            probe.present(now);
        }
        probe.frame_kinds = 0;
        probe.frame_input_at = if saw_any { Some(now) } else { None };
        if arrow {
            probe.frame_kinds |= 1 << Kind::ArrowStep.index();
            // Overwrite any press that did not lead to a navigation (for
            // example arrow keys pressed on a screen that ignores them).
            probe.pending[Kind::ArrowStep.index()] = Some(now);
        }
        if puzzle_key {
            probe.frame_kinds |= 1 << Kind::PuzzleAction.index();
            probe.pending[Kind::PuzzleAction.index()] = Some(now);
        }
        if pathway_key {
            probe.frame_kinds |= 1 << Kind::PathwayCommand.index();
            probe.pending[Kind::PathwayCommand.index()] = Some(now);
        }
        if press {
            probe.frame_kinds |= 1 << Kind::DragStart.index();
            // A plain click that never becomes a drag must not make the next
            // real drag report the time since that click.
            probe.pending[Kind::DragStart.index()] = Some(now);
        }
        if release {
            probe.pending[Kind::DropPlaced.index()] = Some(now);
        }
        if let Some(size) = size {
            let changed = probe.last_screen.is_some_and(|old| old != size);
            probe.last_screen = Some(size);
            if changed {
                probe.start(Kind::WindowResize, now);
                probe.reflect(Kind::WindowResize);
            }
        }
    });
}

/// Begin an interaction whose start is this frame's input event. Used when a
/// drag begins after the press was captured in an earlier frame.
pub fn start_frame(kind: Kind) {
    let now = Instant::now();
    PROBE.with(|cell| cell.borrow_mut().start(kind, now));
}

/// Start at this frame's captured input instant, or now for internal actions.
pub fn start_from_frame_input(kind: Kind) {
    let fallback = Instant::now();
    PROBE.with(|cell| {
        let mut probe = cell.borrow_mut();
        let at = probe.frame_input_at.unwrap_or(fallback);
        probe.start(kind, at);
    });
}

/// True when the current frame's raw input contained the event that starts
/// `kind` (used by key hold-repeat to tell a fresh press from a repeat tick).
pub fn frame_has_input(kind: Kind) -> bool {
    PROBE.with(|cell| {
        let probe = cell.borrow();
        probe.frame_kinds & (1 << kind.index()) != 0
    })
}

/// Mark a pending interaction as reflected by the frame being drawn now.
pub fn reflect(kind: Kind) {
    PROBE.with(|cell| cell.borrow_mut().reflect(kind));
}

/// Finish the present stage at an explicit instant (headless harness).
pub fn present_at(at: Instant) {
    PROBE.with(|cell| cell.borrow_mut().present(at));
}

/// Finish the present stage now (native swap span or harness present mark).
#[cfg(test)]
pub fn present_now() {
    present_at(Instant::now());
}

/// Called by the tracing layer when eframe enters its `swap_buffers` scope.
pub fn swap_enter() {
    let now = Instant::now();
    PROBE.with(|cell| cell.borrow_mut().swap_started = Some(now));
}

/// Called by the tracing layer when eframe leaves its `swap_buffers` scope.
/// That scope wraps the actual buffer swap (and on Wayland the pre-present
/// notification), so its exit is the closest observable present endpoint.
pub fn swap_exit() {
    let now = Instant::now();
    PROBE.with(|cell| {
        let mut probe = cell.borrow_mut();
        if let Some(start) = probe.swap_started.take() {
            let ms = now.duration_since(start).as_secs_f32() * 1000.0;
            Probe::push_sample(&mut probe.swap_samples, ms);
        }
        probe.present(now);
    });
}

fn summarize(ring: &[f32]) -> LatencySummary {
    if ring.is_empty() {
        return LatencySummary::default();
    }
    let mut sorted = ring.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pct = |q: f32| -> f32 {
        let idx = ((q * sorted.len() as f32).ceil() as isize - 1)
            .clamp(0, sorted.len() as isize - 1) as usize;
        sorted[idx]
    };
    LatencySummary {
        samples: sorted.len(),
        p50_ms: pct(0.50),
        p95_ms: pct(0.95),
        p99_ms: pct(0.99),
        max_ms: *sorted.last().unwrap_or(&0.0),
    }
}

#[cfg(test)]
pub fn summary(kind: Kind) -> LatencySummary {
    PROBE.with(|cell| summarize(&cell.borrow().samples[kind.index()]))
}

pub fn all_summaries() -> Vec<(Kind, LatencySummary)> {
    PROBE.with(|cell| {
        let probe = cell.borrow();
        Kind::ALL
            .into_iter()
            .map(|kind| (kind, summarize(&probe.samples[kind.index()])))
            .collect()
    })
}

pub fn swap_summary() -> LatencySummary {
    PROBE.with(|cell| summarize(&cell.borrow().swap_samples))
}

pub fn reset() {
    PROBE.with(|cell| {
        let mut probe = cell.borrow_mut();
        let last_screen = probe.last_screen;
        *probe = Probe::new();
        probe.last_screen = last_screen;
    });
}

/// Write every measured latency summary as text lines.
pub fn dump(path: &std::path::Path) -> std::io::Result<()> {
    let mut out = String::from("kind samples p50_ms p95_ms p99_ms max_ms\n");
    for (kind, s) in all_summaries() {
        if s.samples == 0 {
            continue;
        }
        out.push_str(&format!(
            "{} {} {:.3} {:.3} {:.3} {:.3}\n",
            kind.key(),
            s.samples,
            s.p50_ms,
            s.p95_ms,
            s.p99_ms,
            s.max_ms
        ));
    }
    let swap = swap_summary();
    if swap.samples > 0 {
        out.push_str(&format!(
            "swap_buffers {} {:.3} {:.3} {:.3} {:.3}\n",
            swap.samples, swap.p50_ms, swap.p95_ms, swap.p99_ms, swap.max_ms
        ));
    }
    std::fs::write(path, out)
}

/// Tracing layer capturing eframe's `profiling::scope!("swap_buffers")` span.
#[derive(Clone, Copy, Debug, Default)]
pub struct SwapLayer;

impl SwapLayer {
    fn is_swap(&self, name: &str) -> bool {
        name == "swap_buffers"
    }
}

thread_local! {
    static SWAP_SPAN: RefCell<Option<tracing::span::Id>> = const { RefCell::new(None) };
}

impl<S> tracing_subscriber::Layer<S> for SwapLayer
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        if self.is_swap(attrs.metadata().name()) {
            SWAP_SPAN.with(|slot| *slot.borrow_mut() = Some(id.clone()));
        }
    }

    fn on_enter(&self, id: &tracing::span::Id, _ctx: tracing_subscriber::layer::Context<'_, S>) {
        if SWAP_SPAN.with(|slot| slot.borrow().as_ref() == Some(id)) {
            swap_enter();
        }
    }

    fn on_exit(&self, id: &tracing::span::Id, _ctx: tracing_subscriber::layer::Context<'_, S>) {
        if SWAP_SPAN.with(|slot| slot.borrow().as_ref() == Some(id)) {
            swap_exit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    #[test]
    fn event_frame_input_records_once_at_present() {
        reset();
        let raw = RawInput {
            events: vec![Event::PointerButton {
                pos: egui::pos2(10.0, 10.0),
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        capture_input(&raw);
        reflect(Kind::DropPlaced);
        let end = Instant::now();
        present_at(end);
        let s = summary(Kind::DropPlaced);
        assert_eq!(s.samples, 1);
        assert!(s.p50_ms >= 0.0);
        // Presenting again without another reflected interaction records nothing.
        present_now();
        assert_eq!(summary(Kind::DropPlaced).samples, 1);
    }

    #[test]
    fn resize_is_started_and_reflected_only_when_size_changes() {
        reset();
        let size = |w: f32| RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(w, 600.0),
            )),
            ..Default::default()
        };
        capture_input(&size(800.0));
        present_now();
        assert_eq!(summary(Kind::WindowResize).samples, 0);
        capture_input(&size(900.0));
        present_now();
        assert_eq!(summary(Kind::WindowResize).samples, 1);
    }

    #[test]
    fn an_unused_press_is_replaced_by_the_next_press() {
        reset();
        let press = |x: f32| RawInput {
            events: vec![Event::PointerButton {
                pos: egui::pos2(x, 10.0),
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        capture_input(&press(10.0));
        std::thread::sleep(std::time::Duration::from_millis(12));
        capture_input(&press(20.0));
        reflect(Kind::DragStart);
        present_at(Instant::now());
        let s = summary(Kind::DragStart);
        assert_eq!(s.samples, 1);
        assert!(
            s.p50_ms < 12.0,
            "pending press leaked into the next interaction: {} ms",
            s.p50_ms
        );
    }

    #[test]
    fn key_events_start_puzzle_and_pathway_interactions() {
        reset();
        let key = |key: Key| RawInput {
            events: vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        capture_input(&key(Key::H));
        reflect(Kind::PuzzleAction);
        present_at(Instant::now());
        assert_eq!(summary(Kind::PuzzleAction).samples, 1);
        assert_eq!(summary(Kind::PathwayCommand).samples, 0);

        capture_input(&key(Key::ArrowRight));
        reflect(Kind::PathwayCommand);
        present_at(Instant::now());
        assert_eq!(summary(Kind::PathwayCommand).samples, 1);
        assert_eq!(
            summary(Kind::ArrowStep).samples,
            0,
            "a pathway pan is a command, not a board step"
        );

        capture_input(&key(Key::Plus));
        reflect(Kind::PathwayCommand);
        present_at(Instant::now());
        assert_eq!(summary(Kind::PathwayCommand).samples, 2);
    }

    #[test]
    fn reflected_interaction_is_flushed_at_next_input() {
        reset();
        let empty = RawInput::default();
        let press = RawInput {
            events: vec![Event::PointerButton {
                pos: egui::pos2(10.0, 10.0),
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        capture_input(&press);
        reflect(Kind::DragStart);
        std::thread::sleep(std::time::Duration::from_millis(4));
        capture_input(&empty);
        assert_eq!(summary(Kind::DragStart).samples, 1);
    }
}
