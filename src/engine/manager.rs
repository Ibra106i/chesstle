//! Engine roles and routing.
//!
//! The opponent plays moves; the coach analyses. They are separate processes
//! by default so a coach search can never delay the bot's reply. Low-end mode
//! uses one process for both, in which case jobs are serialised: a coach
//! request waits for the opponent's search to finish rather than corrupting it.

use std::sync::mpsc::{Receiver, Sender};

use tracing::{info, warn};

use super::worker::{EngineEvent, WorkerCommand};
use super::{
    AnalyzeRequest, EngineBinary, EngineInfo, EngineOptions, UciOption,
};

/// Which workload a job belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EngineRole {
    Opponent,
    Coach,
}

impl EngineRole {
    #[allow(dead_code)] // shown in the Settings engine panel in Step 4.
    pub fn label(self) -> &'static str {
        match self {
            EngineRole::Opponent => "opponent",
            EngineRole::Coach => "coach",
        }
    }

    pub fn index(self) -> usize {
        match self {
            EngineRole::Opponent => 0,
            EngineRole::Coach => 1,
        }
    }
}

/// How the manager is currently running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineMode {
    /// Two processes: one for the bot, one for analysis.
    Split,
    /// One process serving both roles, for Low-end machines.
    Single,
}

/// Owns the engine threads and turns their events into something the UI can
/// poll once per frame.
pub struct EngineManager {
    opponent: Option<Sender<WorkerCommand>>,
    coach: Option<Sender<WorkerCommand>>,
    events: Receiver<EngineEvent>,
    event_tx: Sender<EngineEvent>,
    info: Option<EngineInfo>,
    mode: EngineMode,
    binary: Option<EngineBinary>,
    ready: [bool; 2],
    last_error: Option<String>,
    next_id: u64,
}

impl EngineManager {
    /// Start the engine threads. Returns a manager even when no binary was
    /// found, so the UI can show that state without special-casing startup.
    pub fn start(binary: Option<EngineBinary>, mode: EngineMode, options: EngineOptions) -> Self {
        let (event_tx, events) = std::sync::mpsc::channel();
        let mut manager = Self {
            opponent: None,
            coach: None,
            events,
            event_tx,
            info: None,
            mode,
            binary: None,
            ready: [false; 2],
            last_error: None,
            next_id: 1,
        };
        if let Some(binary) = binary {
            manager.binary = Some(binary);
            manager.spawn_workers(&options);
        }
        manager
    }

    fn spawn_workers(&mut self, options: &EngineOptions) {
        let Some(binary) = self.binary.clone() else {
            return;
        };
        self.ready = [false; 2];

        match crate::engine::worker::spawn(
            binary.clone(),
            EngineRole::Opponent,
            options.clone(),
            self.event_tx.clone(),
        ) {
            Ok((tx, _handle)) => self.opponent = Some(tx),
            Err(e) => {
                warn!("opponent engine did not start: {e}");
                self.last_error = Some(format!("opponent engine did not start: {e}"));
            }
        }

        match self.mode {
            EngineMode::Single => {
                // Same process, routed through the opponent worker.
                self.coach = self.opponent.clone();
            }
            EngineMode::Split => {
                let coach_options = EngineOptions::coach(options.hash_mb, options.threads);
                match crate::engine::worker::spawn(
                    binary,
                    EngineRole::Coach,
                    coach_options,
                    self.event_tx.clone(),
                ) {
                    Ok((tx, _handle)) => self.coach = Some(tx),
                    Err(e) => {
                        warn!("coach engine did not start: {e}");
                        self.last_error = Some(format!("coach engine did not start: {e}"));
                    }
                }
            }
        }
        info!(
            "engine manager started in {:?} mode ({})",
            self.mode,
            if self.binary.as_ref().map(|b| b.bundled).unwrap_or(false) {
                "bundled"
            } else {
                "system binary"
            }
        );
    }

    /// Stop every thread and start again with new settings or mode.
    pub fn restart(&mut self, binary: Option<EngineBinary>, mode: EngineMode, options: EngineOptions) {
        self.shutdown();
        self.mode = mode;
        self.info = None;
        self.ready = [false; 2];
        self.binary = binary;
        self.next_id = 1;
        if self.binary.is_some() {
            self.spawn_workers(&options);
        }
    }

    pub fn shutdown(&mut self) {
        for tx in [self.opponent.take(), self.coach.take()].into_iter().flatten() {
            let _ = tx.send(WorkerCommand::Shutdown);
        }
        self.ready = [false; 2];
    }

    #[allow(dead_code)] // surfaced by the engine panel in Step 4.
    pub fn mode(&self) -> EngineMode {
        self.mode
    }

    pub fn engine_info(&self) -> Option<&EngineInfo> {
        self.info.as_ref()
    }

    #[allow(dead_code)] // surfaced by the engine panel in Step 4.
    pub fn binary(&self) -> Option<&EngineBinary> {
        self.binary.as_ref()
    }

    pub fn is_ready(&self, role: EngineRole) -> bool {
        self.ready[role.index()]
    }

    #[allow(dead_code)] // read by the engine diagnostics panel in Step 4.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// The engine's advertised options, once the handshake has happened.
    #[allow(dead_code)] // the Settings engine panel lists these in Step 4.
    pub fn options(&self) -> &[UciOption] {
        self.info.as_ref().map(|i| i.options.as_slice()).unwrap_or(&[])
    }

    /// Submit a search. The id is allocated here so callers cannot collide.
    pub fn analyze(&mut self, role: EngineRole, mut request: AnalyzeRequest) -> Option<u64> {
        request.id = self.next_id;
        let id = request.id;
        self.next_id += 1;
        let tx = self.sender(role)?;
        tx.send(WorkerCommand::Analyze { role, request }).ok()?;
        Some(id)
    }

    pub fn stop(&self, role: EngineRole) {
        if let Some(tx) = self.sender(role) {
            let _ = tx.send(WorkerCommand::Stop);
        }
    }

    /// Tell the engine a new game started, so it clears its transposition
    /// table (keeps review results reproducible between games).
    pub fn new_game(&self, role: EngineRole) {
        if let Some(tx) = self.sender(role) {
            let _ = tx.send(WorkerCommand::NewGame);
        }
    }

    #[allow(dead_code)] // strength settings change from the Settings screen in Step 4.
    pub fn set_options(&self, role: EngineRole, options: EngineOptions) {
        if let Some(tx) = self.sender(role) {
            let _ = tx.send(WorkerCommand::SetOptions(options));
        }
    }

    fn sender(&self, role: EngineRole) -> Option<Sender<WorkerCommand>> {
        match role {
            EngineRole::Opponent => self.opponent.clone(),
            EngineRole::Coach => self.coach.clone(),
        }
    }

    /// Collect everything the engines have said since the last frame.
    pub fn poll(&mut self) -> Vec<EngineEvent> {
        let mut out = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            match &event {
                EngineEvent::Ready { info, .. } => {
                    self.info = Some(info.clone());
                    // In Single mode both roles share one process.
                    match self.mode {
                        EngineMode::Single => self.ready = [true, true],
                        EngineMode::Split => {}
                    }
                }
                EngineEvent::Recovered { .. } => self.last_error = None,
                EngineEvent::Crashed { message, .. } | EngineEvent::Failed { message, .. } => {
                    self.last_error = Some(message.clone());
                }
                _ => {}
            }
            out.push(event);
        }
        // In Split mode, mark readiness per role from the events above.
        for event in &out {
            if let EngineEvent::Ready { role, .. } = event {
                if self.mode == EngineMode::Split {
                    self.ready[role.index()] = true;
                }
            }
        }
        out
    }
}

impl Drop for EngineManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}
