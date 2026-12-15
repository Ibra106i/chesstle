//! One Stockfish child process and its stdout reader thread.
//!
//! The reader thread exists so the worker can still write commands (`stop`,
//! `quit`) while a search is producing output. Without it, reading and writing
//! would be serialised and an interrupted search could never be cancelled.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// A running engine process.
pub struct EngineProcess {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<Line>,
}

enum Line {
    Text(String),
    /// Stdout closed; the engine exited or crashed.
    Closed,
}

impl EngineProcess {
    pub fn spawn(path: &Path) -> std::io::Result<Self> {
        let mut child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| std::io::Error::other("engine has no stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| std::io::Error::other("engine has no stdout"))?;

        let (tx, lines) = mpsc::channel();
        std::thread::Builder::new()
            .name("stockfish-reader".into())
            .spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines() {
                    match line {
                        Ok(line) => {
                            if tx.send(Line::Text(line)).is_err() {
                                return;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let _ = tx.send(Line::Closed);
            })?;

        Ok(Self {
            child,
            stdin,
            lines,
        })
    }

    /// Write one command. A broken pipe is reported so the worker can recover.
    pub fn send(&mut self, command: &str) -> std::io::Result<()> {
        self.stdin.write_all(command.as_bytes())?;
        self.stdin.write_all(b"\n")?;
        self.stdin.flush()
    }

    /// Wait for the next line, up to `timeout`.
    pub fn next_line(&mut self, timeout: Duration) -> Option<String> {
        match self.lines.recv_timeout(timeout) {
            Ok(Line::Text(line)) => Some(line),
            Ok(Line::Closed) | Err(RecvTimeoutError::Disconnected) => None,
            Err(RecvTimeoutError::Timeout) => None,
        }
    }

    /// Read lines until one satisfies `done`, or the deadline passes.
    ///
    /// Other lines are handed to `on_line` so handshake output is not lost.
    pub fn read_until<F>(
        &mut self,
        deadline: Instant,
        mut done: F,
        mut on_line: impl FnMut(&str),
    ) -> Option<String>
    where
        F: FnMut(&str) -> bool,
    {
        while Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let Some(line) = self.next_line(remaining.min(Duration::from_millis(250))) else {
                if self.exited() {
                    return None;
                }
                continue;
            };
            on_line(&line);
            if done(&line) {
                return Some(line);
            }
        }
        None
    }

    pub fn exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)) | Err(_))
    }

    /// Ask politely, then insist.
    pub fn shutdown(mut self) {
        let _ = self.send("quit");
        let deadline = Instant::now() + Duration::from_millis(600);
        while Instant::now() < deadline {
            if self.exited() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for EngineProcess {
    fn drop(&mut self) {
        if !self.exited() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
