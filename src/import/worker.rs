//! Running one account's sync off the interface thread.
//!
//! The importer is blocking: an account with thousands of games takes minutes,
//! and the window has to stay usable while it does. The job owns a channel, a
//! cancellation flag and a worker thread; the screen drains the channel once a
//! frame and shows what the importer is doing.
//!
//! The worker opens its own database connection. `rusqlite::Connection` is not
//! `Sync`, so handing the interface's connection to a thread is not an option,
//! and a second connection to the same file is exactly what WAL mode is for.
//! The connection waits on a lock rather than failing, so a read in the
//! interface can never abort an import.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::data::Db;

use super::http::{RetryPolicy, UreqTransport};
use super::lichess::StreamFormat;
use super::sync::{AccountTarget, SyncConfig, sync_account};
use super::{Cancel, ImportError, ImportFilters, SyncOutcome, SyncProgress};

/// What the worker reports while it runs.
#[derive(Debug)]
enum Message {
    Progress(SyncProgress),
    Done(Result<SyncOutcome, ImportError>),
}

/// The settings one sync needs, owned so they can move into the thread.
#[derive(Clone, Debug)]
pub struct SyncRequest {
    pub target: AccountTarget,
    pub filters: ImportFilters,
    /// A Lichess token. Never written to a log or a run row.
    pub token: Option<String>,
    pub format: StreamFormat,
    pub policy: RetryPolicy,
}

impl SyncRequest {
    pub fn new(target: AccountTarget) -> Self {
        Self {
            target,
            filters: ImportFilters::default(),
            token: None,
            format: StreamFormat::NdJson,
            policy: RetryPolicy::default(),
        }
    }
}

/// One running sync, as the interface sees it.
pub struct SyncJob {
    pub username: String,
    pub progress: SyncProgress,
    pub started: Instant,
    cancel: Cancel,
    rx: Receiver<Message>,
    handle: Option<JoinHandle<()>>,
    outcome: Option<Result<SyncOutcome, ImportError>>,
}

impl SyncJob {
    /// Start one account's sync in the background.
    pub fn spawn(db_path: PathBuf, profile_id: i64, request: SyncRequest) -> Self {
        let (tx, rx) = channel();
        let cancel = Cancel::new();
        let worker_cancel = cancel.clone();
        let account_id = request.target.account_id;
        let username = request.target.username.clone();

        let handle = std::thread::spawn(move || {
            let result = match Db::open(&db_path) {
                Ok(db) => {
                    // `new` seeds the defaults this app uses; the request's own
                    // choices override them field by field.
                    let config = SyncConfig {
                        filters: request.filters,
                        token: request.token.as_deref(),
                        format: request.format,
                        policy: request.policy,
                        ..SyncConfig::new(request.target)
                    };
                    let transport = UreqTransport::new();
                    sync_account(
                        &db,
                        profile_id,
                        &config,
                        &transport,
                        &worker_cancel,
                        &mut |progress| {
                            // A closed receiver means the window is gone; the
                            // sync finishes into the database regardless.
                            let _ = tx.send(Message::Progress(progress));
                        },
                    )
                }
                Err(e) => Err(ImportError::Storage(format!(
                    "could not open the database for the import: {e}"
                ))),
            };
            let _ = tx.send(Message::Done(result));
        });

        Self {
            username,
            progress: SyncProgress {
                account_id,
                ..SyncProgress::default()
            },
            started: Instant::now(),
            cancel,
            rx,
            handle: Some(handle),
            outcome: None,
        }
    }

    /// Take any progress the worker has reported.
    ///
    /// Returns the finished result exactly once; after that the screen keeps
    /// showing the last progress it was given.
    pub fn pump(&mut self) -> Option<Result<SyncOutcome, ImportError>> {
        if self.outcome.is_some() {
            self.reap();
            return None;
        }
        loop {
            match self.rx.try_recv() {
                Ok(Message::Progress(progress)) => self.progress = progress,
                Ok(Message::Done(result)) => {
                    self.outcome = Some(result);
                    self.reap();
                    return self.outcome.clone();
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    // The thread died without a result: report it as a failure
                    // rather than leaving the interface waiting forever.
                    let result = Err(ImportError::Network(
                        "the import thread stopped unexpectedly".into(),
                    ));
                    self.outcome = Some(result.clone());
                    self.reap();
                    return Some(result);
                }
            }
        }
    }

    /// Ask the worker to stop. The games it already stored stay stored.
    pub fn cancel(&mut self) {
        self.cancel.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Join the finished thread so a repeated check costs nothing.
    fn reap(&mut self) {
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for SyncJob {
    fn drop(&mut self) {
        // A job dropped while running must not leave the process hanging on
        // join at shutdown: cancel, then join so the thread does not outlive
        // the database handle it owns.
        self.cancel.cancel();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::Platform;

    #[test]
    fn a_request_defaults_to_ndjson_and_the_profiles_filters() {
        let request = SyncRequest::new(AccountTarget {
            account_id: 4,
            platform: Platform::Lichess,
            username: "Player".into(),
            since: None,
        });
        assert_eq!(request.format, StreamFormat::NdJson);
        assert_eq!(request.filters, ImportFilters::default());
        assert!(request.token.is_none());
        assert_eq!(request.target.username, "Player");
    }

    #[test]
    fn a_cancelled_job_reports_itself_as_cancelled() {
        let cancel = Cancel::new();
        assert!(!cancel.is_cancelled());
        cancel.cancel();
        assert!(cancel.is_cancelled());
    }

    #[test]
    fn a_job_whose_database_cannot_be_opened_reports_a_storage_error() {
        // A directory is not a database file, so opening fails inside the
        // worker. The job must report that rather than appearing to run.
        let mut job = SyncJob::spawn(
            std::env::temp_dir(),
            1,
            SyncRequest::new(AccountTarget {
                account_id: 1,
                platform: Platform::ChessCom,
                username: "Player".into(),
                since: None,
            }),
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut result = None;
        while result.is_none() {
            result = job.pump();
            assert!(Instant::now() < deadline, "the job never finished");
            if result.is_none() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(result.is_some(), "the job reported an outcome");
        let error = result.unwrap().unwrap_err();
        assert!(
            matches!(error, ImportError::Storage(_)),
            "unexpected error: {error:?}"
        );
    }
}
