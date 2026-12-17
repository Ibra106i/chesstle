//! Live system metrics for the footer, the F3 frame overlay and the scripted
//! performance harness.
//!
//! Reading CPU/RAM on the UI thread can stall a frame, so a background thread
//! refreshes once a second and the UI only reads the last snapshot. The numbers
//! shown are measured, never invented.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sysinfo::System;

pub mod harness;
pub mod latency;

/// Number of frames kept in the overlay's rolling window.
pub const WINDOW: usize = 600;

static DB_QUERIES: AtomicU64 = AtomicU64::new(0);
static TEXTURE_UPLOADS: AtomicU64 = AtomicU64::new(0);

/// Called by SQLite's trace callback for every statement executed on the UI
/// connection.
pub fn count_db_query() {
    DB_QUERIES.fetch_add(1, Ordering::Relaxed);
}

/// Called whenever a new texture is created for upload.
pub fn count_texture_upload() {
    TEXTURE_UPLOADS.fetch_add(1, Ordering::Relaxed);
}

pub fn db_query_total() -> u64 {
    DB_QUERIES.load(Ordering::Relaxed)
}

pub fn texture_upload_total() -> u64 {
    TEXTURE_UPLOADS.load(Ordering::Relaxed)
}

/// A rolling percentile summary over the last [`WINDOW`] frames.
#[derive(Clone, Debug, Default)]
pub struct FrameSummary {
    pub samples: usize,
    pub last_ms: f32,
    pub p50_ms: f32,
    pub p95_ms: f32,
    pub p99_ms: f32,
    pub fps: f32,
    pub ui_ms: f32,
    pub db_per_frame: f32,
    pub textures_per_frame: f32,
    pub repaints_per_frame: f32,
    pub engine_info_per_s: usize,
}

pub struct Tracker {
    last_start: Option<Instant>,
    ring: [f32; WINDOW],
    ring_len: usize,
    ring_cursor: usize,
    last_ms: f32,
    last_ui_ms: f32,
    db_baseline: u64,
    tex_baseline: u64,
    db_queries: u64,
    texture_uploads: u64,
    frames: u64,
    repaints_total: u64,
    repaints_last: usize,
    engine_info: VecDeque<Instant>,
    summary: FrameSummary,
    /// Summary is recomputed lazily at most this often while the overlay is on.
    last_summary: Option<Instant>,
}

impl Default for Tracker {
    fn default() -> Self {
        Self {
            last_start: None,
            ring: [0.0; WINDOW],
            ring_len: 0,
            ring_cursor: 0,
            last_ms: 0.0,
            last_ui_ms: 0.0,
            db_baseline: 0,
            tex_baseline: 0,
            db_queries: 0,
            texture_uploads: 0,
            frames: 0,
            repaints_total: 0,
            repaints_last: 0,
            engine_info: VecDeque::new(),
            summary: FrameSummary::default(),
            last_summary: None,
        }
    }
}

impl Tracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a frame. The interval since the previous frame's start is the
    /// frame time recorded in the ring buffer.
    pub fn begin_frame(&mut self) {
        let now = Instant::now();
        if let Some(prev) = self.last_start {
            let ms = now.duration_since(prev).as_secs_f32() * 1000.0;
            self.push_frame(ms);
        }
        self.last_start = Some(now);
        self.db_baseline = db_query_total();
        self.tex_baseline = texture_upload_total();
    }

    fn push_frame(&mut self, ms: f32) {
        self.last_ms = ms;
        self.ring[self.ring_cursor] = ms;
        self.ring_cursor = (self.ring_cursor + 1) % WINDOW;
        self.ring_len = (self.ring_len + 1).min(WINDOW);
    }

    /// Finish the frame: record UI work, per-frame counters and repaint causes.
    pub fn end_frame(&mut self, ctx: &egui::Context, frame_start: Instant) {
        self.last_ui_ms = frame_start.elapsed().as_secs_f32() * 1000.0;
        self.db_queries += db_query_total().saturating_sub(self.db_baseline);
        self.texture_uploads += texture_upload_total().saturating_sub(self.tex_baseline);
        self.frames += 1;
        let causes = ctx.repaint_causes().len();
        self.repaints_last = causes;
        self.repaints_total += causes as u64;
    }

    pub fn record_engine_info(&mut self) {
        let now = Instant::now();
        self.engine_info.push_back(now);
        let cutoff = now - Duration::from_secs(1);
        while self.engine_info.front().is_some_and(|t| *t < cutoff) {
            self.engine_info.pop_front();
        }
    }

    /// Recompute the percentile summary if it is at least 50 ms stale.
    pub fn summary(&mut self) -> FrameSummary {
        let now = Instant::now();
        if let Some(last) = self.last_summary
            && now.duration_since(last) < Duration::from_millis(50)
        {
            return self.summary.clone();
        }
        self.last_summary = Some(now);
        let mut sorted: Vec<f32> = self.ring[..self.ring_len].to_vec();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let pct = |q: f32| -> f32 {
            if sorted.is_empty() {
                return 0.0;
            }
            let idx = ((q * sorted.len() as f32).ceil() as isize - 1)
                .clamp(0, sorted.len() as isize - 1) as usize;
            sorted[idx]
        };
        let frames = self.frames.max(1) as f32;
        let p50 = pct(0.50);
        let cutoff = now - Duration::from_secs(1);
        while self.engine_info.front().is_some_and(|t| *t < cutoff) {
            self.engine_info.pop_front();
        }
        self.summary = FrameSummary {
            samples: self.ring_len,
            last_ms: self.last_ms,
            p50_ms: p50,
            p95_ms: pct(0.95),
            p99_ms: pct(0.99),
            fps: if p50 > 0.0 { 1000.0 / p50 } else { 0.0 },
            ui_ms: self.last_ui_ms,
            db_per_frame: self.db_queries as f32 / frames,
            textures_per_frame: self.texture_uploads as f32 / frames,
            repaints_per_frame: self.repaints_total as f32 / frames,
            engine_info_per_s: self.engine_info.len(),
        };
        self.summary.clone()
    }

    /// Latest summary without forcing a recomputation (for the harness).
    pub fn snapshot(&mut self) -> FrameSummary {
        self.summary()
    }
}

/// Draw the F3 developer overlay. Reads the tracker; never calls into app state.
pub fn draw_overlay(ctx: &egui::Context, tracker: &mut Tracker) {
    let s = tracker.summary();
    egui::Area::new(egui::Id::unique("ct-perf-overlay"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 46.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(egui::Color32::from_rgba_unmultiplied(8, 8, 10, 220))
                .stroke(egui::Stroke::new(
                    1.0,
                    egui::Color32::from_rgb(212, 175, 55),
                ))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    let font = egui::FontId::monospace(10.5);
                    let text = egui::Color32::from_rgb(240, 230, 200);
                    let dim = egui::Color32::from_rgb(170, 165, 150);
                    ui.label(
                        egui::RichText::new(format!(
                            "F3 PERF  {:.0} fps · frame {:.2} ms (ui {:.2})",
                            s.fps, s.last_ms, s.ui_ms
                        ))
                        .font(font.clone())
                        .color(text),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "last {:.2} · p50 {:.2} · p95 {:.2} · p99 {:.2} ms",
                            s.last_ms, s.p50_ms, s.p95_ms, s.p99_ms
                        ))
                        .font(font.clone())
                        .color(text),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "engine info {}/s · DB {:.1}/f · tex {:.2}/f · repaint {:.1}/f",
                            s.engine_info_per_s,
                            s.db_per_frame,
                            s.textures_per_frame,
                            s.repaints_per_frame
                        ))
                        .font(font.clone())
                        .color(dim),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "window {} frames · uploads {} · queries {}",
                            s.samples,
                            texture_upload_total(),
                            db_query_total()
                        ))
                        .font(font.clone())
                        .color(dim),
                    );
                    let latency = latency::all_summaries();
                    let measured: Vec<String> = latency
                        .into_iter()
                        .filter(|(_, l)| l.samples > 0)
                        .map(|(kind, l)| format!("{} {:.1}", kind.key(), l.p95_ms))
                        .collect();
                    if !measured.is_empty() {
                        ui.label(
                            egui::RichText::new(format!(
                                "input to present p95 ms · {}",
                                measured.join(" · ")
                            ))
                            .font(font.clone())
                            .color(dim),
                        );
                    }
                });
        });
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Snapshot {
    pub ram_used: u64,
    pub ram_total: u64,
    pub cpu: f32,
    pub sampled: Option<Instant>,
}

impl Snapshot {
    pub fn ram_pct(&self) -> f32 {
        if self.ram_total == 0 {
            0.0
        } else {
            self.ram_used as f32 / self.ram_total as f32 * 100.0
        }
    }

    pub fn ram_total_gb(&self) -> f32 {
        self.ram_total as f32 / 1024.0 / 1024.0 / 1024.0
    }

    pub fn stale(&self) -> bool {
        self.sampled
            .map(|s| s.elapsed() > Duration::from_secs(3))
            .unwrap_or(true)
    }
}

#[derive(Clone)]
pub struct Monitor {
    shared: Arc<Mutex<Snapshot>>,
    available: bool,
}

impl Monitor {
    pub fn start() -> Self {
        let shared = Arc::new(Mutex::new(Snapshot::default()));
        let sink = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("sys-metrics".into())
            .spawn(move || {
                let Ok(mut sys) = System::new_all() else {
                    return;
                };
                // CPU usage needs two samples separated by the refresh interval.
                sys.refresh_cpu_usage();
                std::thread::sleep(Duration::from_millis(600));
                if sys.cpus().is_empty() {
                    // No CPU topology exposed (container without /proc/stat).
                    return;
                }
                loop {
                    sys.refresh_memory();
                    sys.refresh_cpu_usage();
                    let snap = Snapshot {
                        ram_used: sys.used_memory(),
                        ram_total: sys.total_memory(),
                        cpu: sys.global_cpu_usage(),
                        sampled: Some(Instant::now()),
                    };
                    if let Ok(mut guard) = sink.lock() {
                        *guard = snap;
                    }
                    std::thread::sleep(Duration::from_millis(1000));
                }
            })
            .is_ok();

        Self {
            shared,
            available: spawned,
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.shared.lock().map(|g| *g).unwrap_or_default()
    }

    pub fn available(&self) -> bool {
        self.available
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_use_the_last_six_hundred_frames() {
        let mut t = Tracker::new();
        for i in 0..1000 {
            t.push_frame(if i < 400 { 100.0 } else { 5.0 });
        }
        // 1000 frames recorded, the window holds the last 600 (all 5 ms).
        let s = t.summary();
        assert_eq!(s.samples, WINDOW);
        assert_eq!(s.p50_ms, 5.0);
        assert_eq!(s.p99_ms, 5.0);

        let mut t = Tracker::new();
        // 7 slow frames out of 600 is 1.17%, enough for the 99th percentile
        // (nearest-rank) to land on them.
        for i in 0..600 {
            t.push_frame(if i >= 593 { 40.0 } else { 10.0 });
        }
        let s = t.summary();
        assert_eq!(s.p50_ms, 10.0);
        assert_eq!(s.p99_ms, 40.0, "the top 1% slow frames are p99");
        assert_eq!(s.last_ms, 40.0);
    }

    #[test]
    fn counter_helpers_are_monotonic() {
        let before_db = db_query_total();
        count_db_query();
        assert!(db_query_total() > before_db);
        let before_tex = texture_upload_total();
        count_texture_upload();
        assert!(texture_upload_total() > before_tex);
    }
}
