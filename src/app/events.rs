//! Engine-event coalescing.
//!
//! Stockfish emits an `info` line many times per second, and a frame that
//! forwards every one of them to the UI spends most of its budget rebuilding
//! panels for numbers nobody can read. This buffer keeps only the newest line
//! per `(role, search id, multipv)`, releases them at most once per
//! [`EngineEventCoalescer::INFO_INTERVAL`], and always flushes a search's
//! pending lines immediately before its terminating event so the final result
//! is complete.

use std::time::{Duration, Instant};

use crate::engine::{EngineEvent, EngineRole};

/// At most ~15 coalesced info updates per second (the target is <= 20).
pub const INFO_INTERVAL: Duration = Duration::from_millis(60);

#[derive(Default)]
pub struct EngineEventCoalescer {
    pending_info: Vec<EngineEvent>,
    last_info_flush: Option<Instant>,
}

impl EngineEventCoalescer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.pending_info.clear();
        self.last_info_flush = None;
    }

    #[cfg(test)]
    pub fn pending_len(&self) -> usize {
        self.pending_info.len()
    }

    /// Fold fresh events in and return the events the UI should handle now.
    ///
    /// Non-info events are returned immediately in arrival order. Their
    /// search's pending info lines are flushed first when the event ends or
    /// fails that search. Pending info is also released when the throttle
    /// interval has elapsed.
    pub fn accept(&mut self, fresh: Vec<EngineEvent>, now: Instant) -> Vec<EngineEvent> {
        let mut out = Vec::with_capacity(fresh.len());
        for event in fresh {
            match event {
                EngineEvent::Info { .. } => self.remember_info(event),
                event @ EngineEvent::BestMove { role, id, .. } => {
                    self.flush_request(&mut out, role, id);
                    out.push(event);
                }
                event @ EngineEvent::Cancelled { role, id } => {
                    self.flush_request(&mut out, role, id);
                    out.push(event);
                }
                event @ EngineEvent::Crashed { role, .. }
                | event @ EngineEvent::Failed { role, .. }
                | event @ EngineEvent::Stopped { role } => {
                    self.flush_role(&mut out, role);
                    out.push(event);
                }
                other => out.push(other),
            }
        }
        let due = self
            .last_info_flush
            .is_none_or(|last| now.duration_since(last) >= INFO_INTERVAL);
        if due && !self.pending_info.is_empty() {
            out.append(&mut self.pending_info);
            self.last_info_flush = Some(now);
        }
        out
    }

    /// Keep the newest complete line for this `(role, id, multipv)`.
    /// Bound cutoffs carry truncated PVs and are ignored so they can never
    /// replace a complete line in the pending set.
    fn remember_info(&mut self, event: EngineEvent) {
        let EngineEvent::Info { role, id, info } = &event else {
            return;
        };
        if info.is_bound {
            return;
        }
        let key = (*role, *id, info.multipv);
        for pending in &mut self.pending_info {
            if let EngineEvent::Info {
                role: r,
                id: i,
                info: line,
            } = pending
                && (*r, *i, line.multipv) == key
            {
                *pending = event;
                return;
            }
        }
        self.pending_info.push(event);
    }

    fn flush_request(&mut self, out: &mut Vec<EngineEvent>, role: EngineRole, id: u64) {
        self.flush_where(out, |event| {
            matches!(
                event,
                EngineEvent::Info { role: r, id: i, .. } if *r == role && *i == id
            )
        });
    }

    fn flush_role(&mut self, out: &mut Vec<EngineEvent>, role: EngineRole) {
        self.flush_where(
            out,
            |event| matches!(event, EngineEvent::Info { role: r, .. } if *r == role),
        );
    }

    fn flush_where(
        &mut self,
        out: &mut Vec<EngineEvent>,
        mut predicate: impl FnMut(&EngineEvent) -> bool,
    ) {
        let mut index = 0;
        while index < self.pending_info.len() {
            if predicate(&self.pending_info[index]) {
                out.push(self.pending_info.remove(index));
            } else {
                index += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Score, SearchInfo};

    fn info(role: EngineRole, id: u64, multipv: u32, cp: i32, depth: u32) -> EngineEvent {
        EngineEvent::Info {
            role,
            id,
            info: SearchInfo {
                depth,
                seldepth: depth,
                multipv,
                score: Some(Score::Cp(cp)),
                pv: vec![format!("move-{depth}")],
                nodes: 100,
                nps: 1000,
                time_ms: 10,
                hashfull: 0,
                tbhits: 0,
                is_bound: false,
            },
        }
    }

    fn bound(role: EngineRole, id: u64, multipv: u32) -> EngineEvent {
        let EngineEvent::Info { role, id, mut info } = info(role, id, multipv, 999, 99) else {
            unreachable!()
        };
        info.is_bound = true;
        EngineEvent::Info { role, id, info }
    }

    fn bestmove(role: EngineRole, id: u64) -> EngineEvent {
        EngineEvent::BestMove {
            role,
            id,
            mv: "e2e4".into(),
            ponder: None,
        }
    }

    #[test]
    fn info_lines_are_coalesced_per_multipv_key() {
        let mut buffer = EngineEventCoalescer::new();
        let t0 = Instant::now();
        let out = buffer.accept(
            vec![
                info(EngineRole::Coach, 1, 1, 10, 2),
                info(EngineRole::Coach, 1, 1, 20, 4),
                info(EngineRole::Coach, 1, 2, 30, 3),
                info(EngineRole::Coach, 1, 2, 40, 5),
            ],
            t0,
        );
        assert_eq!(out.len(), 2);
        let cp: Vec<i32> = out
            .iter()
            .map(|event| match event {
                EngineEvent::Info { info, .. } => info.score.unwrap().centipawns(),
                _ => panic!("expected info"),
            })
            .collect();
        assert_eq!(cp, vec![20, 40], "newest line per slot wins");
        assert_eq!(buffer.pending_len(), 0);
    }

    #[test]
    fn info_updates_respect_the_interval_and_keep_latest() {
        let mut buffer = EngineEventCoalescer::new();
        let t0 = Instant::now();
        let first = buffer.accept(vec![info(EngineRole::Coach, 1, 1, 10, 2)], t0);
        assert_eq!(first.len(), 1);
        // Inside the interval: kept for later, not delivered yet.
        let second = buffer.accept(
            vec![
                info(EngineRole::Coach, 1, 1, 20, 3),
                info(EngineRole::Coach, 1, 1, 30, 4),
            ],
            t0 + Duration::from_millis(10),
        );
        assert!(second.is_empty());
        assert_eq!(buffer.pending_len(), 1);
        let third = buffer.accept(Vec::new(), t0 + INFO_INTERVAL + Duration::from_millis(1));
        assert_eq!(third.len(), 1);
        let EngineEvent::Info { info, .. } = &third[0] else {
            panic!("expected info");
        };
        assert_eq!(info.depth, 4, "the interval flush carries the newest line");
        assert_eq!(buffer.pending_len(), 0);
    }

    #[test]
    fn bestmove_flushes_pending_lines_first() {
        let mut buffer = EngineEventCoalescer::new();
        let t0 = Instant::now();
        // The first update opens the throttle window.
        let _ = buffer.accept(vec![info(EngineRole::Coach, 7, 1, 10, 2)], t0);
        // Inside the interval: the newer line is held back...
        let held = buffer.accept(vec![info(EngineRole::Coach, 7, 1, 20, 3)], t0);
        assert!(held.is_empty());
        assert_eq!(buffer.pending_len(), 1);
        // ...but an ending event must still arrive after the pending lines.
        let out = buffer.accept(vec![bestmove(EngineRole::Coach, 7)], t0);
        assert_eq!(out.len(), 2);
        assert!(matches!(&out[0], EngineEvent::Info { id: 7, .. }));
        assert!(matches!(&out[1], EngineEvent::BestMove { id: 7, .. }));
        assert_eq!(buffer.pending_len(), 0);
    }

    #[test]
    fn flush_before_bestmove_only_touches_that_request() {
        let mut buffer = EngineEventCoalescer::new();
        let t0 = Instant::now();
        // Open the throttle window with an older request.
        let _ = buffer.accept(vec![info(EngineRole::Coach, 9, 1, 5, 1)], t0);
        let half = t0 + Duration::from_millis(10);
        let held = buffer.accept(
            vec![
                info(EngineRole::Coach, 1, 1, 10, 2),
                info(EngineRole::Opponent, 2, 1, 20, 2),
            ],
            half,
        );
        assert!(held.is_empty());
        let out = buffer.accept(vec![bestmove(EngineRole::Coach, 1)], half);
        assert_eq!(out.len(), 2);
        assert!(matches!(
            &out[0],
            EngineEvent::Info {
                role: EngineRole::Coach,
                id: 1,
                ..
            }
        ));
        assert!(matches!(
            &out[1],
            EngineEvent::BestMove {
                role: EngineRole::Coach,
                id: 1,
                ..
            }
        ));
        assert_eq!(
            buffer.pending_len(),
            1,
            "the opponent line is still pending"
        );
    }

    #[test]
    fn bound_lines_do_not_replace_complete_lines() {
        let mut buffer = EngineEventCoalescer::new();
        let t0 = Instant::now();
        let out = buffer.accept(
            vec![
                info(EngineRole::Coach, 1, 1, 12, 6),
                bound(EngineRole::Coach, 1, 1),
            ],
            t0,
        );
        assert_eq!(out.len(), 1);
        let EngineEvent::Info { info, .. } = &out[0] else {
            panic!("expected info");
        };
        assert_eq!(info.score.unwrap().centipawns(), 12);
        assert!(!info.is_bound);
    }

    #[test]
    fn clear_discards_pending_lines() {
        let mut buffer = EngineEventCoalescer::new();
        let t0 = Instant::now();
        let _ = buffer.accept(vec![info(EngineRole::Coach, 1, 1, 10, 2)], t0);
        buffer.clear();
        assert_eq!(buffer.pending_len(), 0);
        // First update after a clear is due immediately.
        let out = buffer.accept(vec![info(EngineRole::Coach, 2, 1, 15, 3)], t0);
        assert_eq!(out.len(), 1);
    }
}
