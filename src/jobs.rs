//! Background workers and typed job handles for blocking UI operations.
//!
//! The window must never wait on the database, a PGN parse, an image decode,
//! JSON or a file write. Screens own plain request/result data, hand the work
//! to [`WorkerPool`], and poll a typed [`Job`] once per frame. The result
//! channel is `std::sync::mpsc` per job, so each screen keeps its own result
//! type instead of a single untyped message bus.
//!
//! Headless tests use an in-memory database that cannot be shared across
//! threads; [`crate::app::App::db_job`] and `io_job` run the same closure
//! synchronously in that case (with the UI-thread guard suspended), so the
//! existing synchronous tests keep their exact semantics. File-backed runs
//! always go through the pool.

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread;

/// A small fixed-size pool of named worker threads, started on first use.
pub struct WorkerPool {
    tx: Option<Sender<Box<dyn FnOnce() + Send + 'static>>>,
}

impl WorkerPool {
    pub fn new() -> Self {
        Self { tx: None }
    }

    /** A single worker, used for ordered fire-and-forget writes. */
    pub fn single() -> Self {
        Self { tx: None }.with_threads(1)
    }

    fn with_threads(mut self, threads: usize) -> Self {
        self.ensure_started_with(threads);
        self
    }

    fn ensure_started(&mut self) {
        let threads = thread::available_parallelism()
            .map(|n| n.get().saturating_sub(1).clamp(1, 4))
            .unwrap_or(2);
        self.ensure_started_with(threads);
    }

    fn ensure_started_with(&mut self, threads: usize) {
        if self.tx.is_some() {
            return;
        }
        let (tx, rx) = channel::<Box<dyn FnOnce() + Send + 'static>>();
        let rx = Arc::new(Mutex::new(rx));
        for i in 0..threads {
            let rx = Arc::clone(&rx);
            let spawned = thread::Builder::new()
                .name(format!("ct-io-{i}"))
                .spawn(move || {
                    loop {
                        // The lock is held only while receiving; the job itself
                        // runs unlocked so every worker can be busy at once.
                        let next = {
                            let guard = match rx.lock() {
                                Ok(g) => g,
                                Err(_) => break,
                            };
                            guard.recv()
                        };
                        match next {
                            Ok(job) => job(),
                            Err(_) => break,
                        }
                    }
                });
            if spawned.is_err() {
                break;
            }
        }
        self.tx = Some(tx);
    }

    pub fn spawn(&mut self, work: impl FnOnce() + Send + 'static) {
        self.ensure_started();
        if let Some(tx) = &self.tx {
            let _ = tx.send(Box::new(work));
        }
    }
}

impl Default for WorkerPool {
    fn default() -> Self {
        Self::new()
    }
}

/// A typed result channel for one background operation.
pub struct Job<T> {
    rx: Option<Receiver<T>>,
    ready: Option<T>,
    done: bool,
}

impl<T> Job<T> {
    pub fn pending(rx: Receiver<T>) -> Self {
        Self {
            rx: Some(rx),
            ready: None,
            done: false,
        }
    }

    /// A result already available: used by the in-memory test fallback.
    pub fn ready(value: T) -> Self {
        Self {
            rx: None,
            ready: Some(value),
            done: false,
        }
    }

    /// Take the result if the worker has finished, without blocking.
    pub fn poll(&mut self) -> Option<T> {
        if let Some(value) = self.ready.take() {
            self.done = true;
            return Some(value);
        }
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(value) => {
                self.rx = None;
                self.done = true;
                Some(value)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                self.done = true;
                None
            }
        }
    }
}
