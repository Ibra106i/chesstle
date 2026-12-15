//! Live system metrics for the footer.
//!
//! Reading CPU/RAM on the UI thread can stall a frame, so a background thread
//! refreshes once a second and the UI only reads the last snapshot. The numbers
//! shown are measured, never invented.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sysinfo::System;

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
