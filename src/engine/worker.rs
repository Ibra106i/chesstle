//! The per-engine worker thread.
//!
//! One thread per process owns the whole conversation: handshake, option
//! changes, starting searches, cancelling them, and noticing that the process
//! died. The UI only ever posts commands and drains events.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tracing::{debug, warn};

use super::manager::EngineRole;
use super::process::EngineProcess;
use super::{
    AnalyzeRequest, EngineBinary, EngineInfo, EngineOptions, SearchInfo, parse_bestmove,
    parse_info, parse_option,
};

/// What an engine thread reports back to the manager.
///
/// Every event carries the role and search id so a screen can ignore results
/// that belong to a superseded job. Later steps route coach events the same
/// way the live board routes opponent moves today.
#[derive(Clone, Debug)]
pub enum EngineEvent {
    /// Handshake finished; the engine identified itself and its options.
    Ready { role: EngineRole, info: EngineInfo },
    /// A search line with depth or score.
    Info {
        role: EngineRole,
        id: u64,
        info: SearchInfo,
    },
    /// The search finished.
    BestMove {
        role: EngineRole,
        id: u64,
        mv: String,
        #[allow(dead_code)] // parsed for UCI completeness; ponders are not shown.
        ponder: Option<String>,
    },
    /// A non-fatal problem, e.g. a command that could not be written.
    Warning {
        role: EngineRole,
        #[allow(dead_code)] // carried for logging; handled by role.
        message: String,
    },
    /// The process died; recovery follows if it succeeds.
    Crashed { role: EngineRole, message: String },
    /// Recovery succeeded; the engine is usable again.
    Recovered { role: EngineRole },
    /// Recovery was abandoned.
    Failed { role: EngineRole, message: String },
    /// The thread has stopped for good.
    Stopped { role: EngineRole },
    /// A search was cancelled before producing a best move.
    Cancelled { role: EngineRole, id: u64 },
}

impl EngineEvent {
    /// The engine role whose search produced this event.
    pub fn role(&self) -> EngineRole {
        match self {
            EngineEvent::Ready { role, .. }
            | EngineEvent::Info { role, .. }
            | EngineEvent::BestMove { role, .. }
            | EngineEvent::Warning { role, .. }
            | EngineEvent::Crashed { role, .. }
            | EngineEvent::Recovered { role }
            | EngineEvent::Failed { role, .. }
            | EngineEvent::Stopped { role }
            | EngineEvent::Cancelled { role, .. } => *role,
        }
    }
}

#[derive(Clone, Debug)]
pub enum WorkerCommand {
    Analyze {
        role: EngineRole,
        request: AnalyzeRequest,
    },
    Stop,
    SetOptions(EngineOptions),
    NewGame,
    Shutdown,
}

/// Start a worker thread for one process.
///
/// `role` is the worker's primary role; in single-engine mode the other role's
/// jobs are routed here too and still report their own role in events.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Wraps the engine event channel so terminal events wake the interface
/// immediately instead of waiting for the next periodic repaint. Info lines
/// are progress updates and stay on the frame-paced path.
#[derive(Clone)]
struct EventSink {
    tx: Sender<EngineEvent>,
    wake: Option<Wake>,
}

impl EventSink {
    fn send(&self, event: EngineEvent) {
        let terminal = !matches!(event, EngineEvent::Info { .. });
        let _ = self.tx.send(event);
        if terminal && let Some(wake) = &self.wake {
            wake();
        }
    }
}

pub fn spawn(
    binary: EngineBinary,
    role: EngineRole,
    options: EngineOptions,
    events: Sender<EngineEvent>,
    wake: Option<Wake>,
) -> std::io::Result<(Sender<WorkerCommand>, JoinHandle<()>)> {
    let (tx, rx) = std::sync::mpsc::channel();
    let events = EventSink { tx: events, wake };
    let handle = std::thread::Builder::new()
        .name(format!("stockfish-{:?}", role))
        .spawn(move || run(binary, role, options, rx, events))?;
    Ok((tx, handle))
}

/// Restart bookkeeping so a permanently broken binary cannot spin forever.
struct Recovery {
    failures: u32,
    window_start: Instant,
}

impl Recovery {
    fn new() -> Self {
        Self {
            failures: 0,
            window_start: Instant::now(),
        }
    }

    /// Record a failure; returns false once the budget is spent.
    fn should_retry(&mut self) -> bool {
        if self.window_start.elapsed() > Duration::from_secs(60) {
            self.failures = 0;
            self.window_start = Instant::now();
        }
        self.failures += 1;
        self.failures <= 4
    }

    fn backoff(&self) -> Duration {
        Duration::from_millis(150 * u64::from(self.failures.max(1)))
    }
}

fn run(
    binary: EngineBinary,
    role: EngineRole,
    mut options: EngineOptions,
    commands: Receiver<WorkerCommand>,
    events: EventSink,
) {
    let mut recovery = Recovery::new();

    loop {
        let mut process = match EngineProcess::spawn(&binary.path) {
            Ok(p) => p,
            Err(e) => {
                let message = format!(
                    "could not start {} ({}): {e} · CPU: {}",
                    binary.display_name(),
                    binary.path.display(),
                    super::cpu_description()
                );
                warn!("{message}");
                if !recovery.should_retry() {
                    events.send(EngineEvent::Failed { role, message });
                    return;
                }
                std::thread::sleep(recovery.backoff());
                continue;
            }
        };

        let info = match handshake(&mut process, &binary, &options) {
            Some(info) => info,
            None => {
                let message = format!(
                    "{} did not complete the UCI handshake (CPU: {})",
                    binary.display_name(),
                    super::cpu_description()
                );
                warn!("{message}");
                process.shutdown();
                if !recovery.should_retry() {
                    events.send(EngineEvent::Failed { role, message });
                    return;
                }
                std::thread::sleep(recovery.backoff());
                continue;
            }
        };
        debug!("{} ready ({})", info.name, info.path.display());
        let recovered = recovery.failures > 0;
        events.send(EngineEvent::Ready {
            role,
            info: info.clone(),
        });
        if recovered {
            events.send(EngineEvent::Recovered { role });
        }

        match session(&mut process, &info, &commands, &events, &mut options) {
            SessionEnd::Shutdown => {
                process.shutdown();
                events.send(EngineEvent::Stopped { role });
                return;
            }
            SessionEnd::Disconnected => {
                events.send(EngineEvent::Stopped { role });
                process.shutdown();
                return;
            }
            SessionEnd::Crashed(message) => {
                process.shutdown();
                events.send(EngineEvent::Crashed {
                    role,
                    message: message.clone(),
                });
                if !recovery.should_retry() {
                    events.send(EngineEvent::Failed {
                        role,
                        message: format!(
                            "{} crashed repeatedly; automatic recovery stopped (CPU: {})",
                            binary.display_name(),
                            super::cpu_description()
                        ),
                    });
                    return;
                }
                std::thread::sleep(recovery.backoff());
            }
        }
    }
}

enum SessionEnd {
    Shutdown,
    Crashed(String),
    Disconnected,
}

/// Send `uci` and collect the identity and options.
fn handshake(
    process: &mut EngineProcess,
    binary: &EngineBinary,
    options: &EngineOptions,
) -> Option<EngineInfo> {
    process.send("uci").ok()?;

    let mut name = String::new();
    let mut author = String::new();
    let mut engine_options = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(8);
    process.read_until(
        deadline,
        |line| line.starts_with("uciok"),
        |line| {
            if let Some(rest) = line.strip_prefix("id name ") {
                name = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("id author ") {
                author = rest.trim().to_string();
            } else if let Some(opt) = parse_option(line) {
                engine_options.push(opt);
            }
        },
    )?;

    if name.is_empty() {
        name = "Unknown engine".into();
    }

    let info = EngineInfo {
        name,
        author,
        options: engine_options,
        path: binary.path.clone(),
        bundled: binary.bundled,
    };

    apply_options(process, &info, options)?;
    Some(info)
}

/// Set every option we care about, then wait for the engine to acknowledge.
fn apply_options(
    process: &mut EngineProcess,
    info: &EngineInfo,
    options: &EngineOptions,
) -> Option<()> {
    let set = |process: &mut EngineProcess, name: &str, value: &str| {
        if info.option(name).is_some() {
            let _ = process.send(&format!("setoption name {name} value {value}"));
        }
    };

    #[cfg(feature = "capture-tool")]
    let capture = crate::capture::is_active();
    #[cfg(not(feature = "capture-tool"))]
    let capture = false;
    let threads = if capture { 1 } else { options.threads };
    // The engine's own strength limiter seeds a wall-clock RNG, so a capture
    // disables it to keep a live screenshot run reproducible. Fixture games are
    // generated separately with fixed depth searches.
    let limit_strength = options.limit_strength && !capture;
    set(process, "Threads", &threads.to_string());
    set(process, "Hash", &options.hash_mb.to_string());
    set(process, "MultiPV", &options.multipv.to_string());
    set(
        process,
        "UCI_LimitStrength",
        if limit_strength { "true" } else { "false" },
    );
    if let (true, Some(elo)) = (limit_strength, options.elo) {
        set(process, "UCI_Elo", &elo.to_string());
    }
    if let Some(path) = &options.syzygy {
        set(process, "SyzygyPath", &path.display().to_string());
    }

    process.send("isready").ok()?;
    process
        .read_until(
            Instant::now() + Duration::from_secs(10),
            |line| line == "readyok",
            |_| {},
        )
        .map(|_| ())
}

/// Start a new game in the engine and wait until it says it is ready, so a
/// search is never issued on top of an unacknowledged `ucinewgame`.
fn apply_new_game(process: &mut EngineProcess) -> Option<()> {
    process.send("ucinewgame").ok()?;
    process.send("isready").ok()?;
    process
        .read_until(
            Instant::now() + Duration::from_secs(10),
            |line| line == "readyok",
            |_| {},
        )
        .map(|_| ())
}

fn session(
    process: &mut EngineProcess,
    info: &EngineInfo,
    commands: &Receiver<WorkerCommand>,
    events: &EventSink,
    options: &mut EngineOptions,
) -> SessionEnd {
    let mut searching: Option<(EngineRole, u64)> = None;
    // A request that arrived while the previous search was still running.
    let mut pending: Option<(EngineRole, AnalyzeRequest)> = None;
    // Work that must wait until the engine is idle.
    let mut pending_options: Option<EngineOptions> = None;
    let mut pending_new_game = false;
    let mut pending_stop = false;
    let mut last_tick = Instant::now();

    loop {
        // Commands first: a stop must not wait behind a pending bestmove.
        let _commands_span = tracing::trace_span!("engine_commands").entered();
        loop {
            match commands.try_recv() {
                Ok(WorkerCommand::Analyze { role, request }) => {
                    if searching.is_some() {
                        pending = Some((role, request));
                        let _ = process.send("stop");
                    } else {
                        // Options queued before this search must be applied
                        // first: a strength change that arrived one frame
                        // earlier still has to configure the engine.
                        if pending_new_game {
                            pending_new_game = false;
                            if apply_new_game(process).is_none() {
                                return SessionEnd::Crashed(
                                    "ucinewgame was not acknowledged".into(),
                                );
                            }
                        }
                        if let Some(next) = pending_options.take() {
                            *options = next;
                            if apply_options(process, info, options).is_none() {
                                return SessionEnd::Crashed("options were not acknowledged".into());
                            }
                        }
                        if start_with_width(
                            process,
                            info,
                            role,
                            &request,
                            options,
                            &mut searching,
                            events,
                        )
                        .is_some()
                        {
                            return SessionEnd::Crashed("options were not acknowledged".into());
                        }
                    }
                }
                Ok(WorkerCommand::Stop) => {
                    pending = None;
                    if searching.is_some() {
                        pending_stop = true;
                        let _ = process.send("stop");
                    }
                }
                Ok(WorkerCommand::SetOptions(next)) => {
                    pending_options = Some(next);
                    if searching.is_some() {
                        pending = None;
                        let _ = process.send("stop");
                    }
                }
                Ok(WorkerCommand::NewGame) => {
                    pending_new_game = true;
                    if searching.is_some() {
                        pending = None;
                        let _ = process.send("stop");
                    }
                }
                Ok(WorkerCommand::Shutdown) => return SessionEnd::Shutdown,
                Err(TryRecvError::Disconnected) => return SessionEnd::Disconnected,
                Err(TryRecvError::Empty) => break,
            }
        }

        drop(_commands_span);
        // Then engine output.
        let _output_span = tracing::trace_span!("engine_output").entered();
        while let Some(line) = process.next_line(Duration::from_millis(0)) {
            if let Some((mv, ponder)) = parse_bestmove(&line) {
                if let Some((role, id)) = searching.take() {
                    if pending_stop {
                        pending_stop = false;
                        events.send(EngineEvent::Cancelled { role, id });
                    } else {
                        events.send(EngineEvent::BestMove {
                            role,
                            id,
                            mv,
                            ponder,
                        });
                    }
                }
                // Apply deferred work now that the engine is idle.
                if let Some(next) = pending_options.take() {
                    *options = next;
                    if apply_options(process, info, options).is_none() {
                        return SessionEnd::Crashed("options were not acknowledged".into());
                    }
                }
                if pending_new_game {
                    pending_new_game = false;
                    if apply_new_game(process).is_none() {
                        return SessionEnd::Crashed("ucinewgame was not acknowledged".into());
                    }
                }
                if let Some((role, request)) = pending.take()
                    && start_with_width(
                        process,
                        info,
                        role,
                        &request,
                        options,
                        &mut searching,
                        events,
                    )
                    .is_some()
                {
                    return SessionEnd::Crashed("options were not acknowledged".into());
                }
                continue;
            }
            if let Some(search_info) = parse_info(&line)
                && let Some((role, id)) = searching
            {
                events.send(EngineEvent::Info {
                    role,
                    id,
                    info: search_info,
                });
            }
        }

        drop(_output_span);
        // Idle work that does not need a search to finish.
        if searching.is_none() {
            if let Some(next) = pending_options.take() {
                *options = next;
                if apply_options(process, info, options).is_none() {
                    return SessionEnd::Crashed("options were not acknowledged".into());
                }
            }
            if pending_new_game {
                pending_new_game = false;
                if apply_new_game(process).is_none() {
                    return SessionEnd::Crashed("ucinewgame was not acknowledged".into());
                }
            }
        }

        if process.exited() {
            return SessionEnd::Crashed("the engine process exited".into());
        }

        // Keeps the loop from spinning while the engine is silent.
        if last_tick.elapsed() > Duration::from_millis(20) {
            last_tick = Instant::now();
            std::thread::sleep(Duration::from_millis(4));
        }
    }
}

/// Begin a search, first applying the MultiPV width the request asked for.
///
/// MultiPV is a UCI *option*, not a `go` parameter: an engine ignores an
/// unknown `go` token, so asking in the `go` line silently produces a single
/// line. The width is applied here so a coach search really returns three.
/// Returns `Some(())` when the option change could not be acknowledged.
fn start_with_width(
    process: &mut EngineProcess,
    info: &EngineInfo,
    role: EngineRole,
    request: &AnalyzeRequest,
    options: &mut EngineOptions,
    searching: &mut Option<(EngineRole, u64)>,
    events: &EventSink,
) -> Option<()> {
    if let Some(width) = request.multipv
        && width != options.multipv
    {
        options.multipv = width;
        apply_options(process, info, options)?;
    }
    start(process, role, request, searching, events);
    None
}

fn start(
    process: &mut EngineProcess,
    role: EngineRole,
    request: &AnalyzeRequest,
    searching: &mut Option<(EngineRole, u64)>,
    events: &EventSink,
) {
    if let Err(e) = process.send(&request.position_command()) {
        events.send(EngineEvent::Warning {
            role,
            message: format!("could not send position: {e}"),
        });
        return;
    }
    if let Err(e) = process.send(&request.go_command()) {
        events.send(EngineEvent::Warning {
            role,
            message: format!("could not start search: {e}"),
        });
        return;
    }
    *searching = Some((role, request.id));
}
