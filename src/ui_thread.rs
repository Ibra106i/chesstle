//! Marker for the interface thread and the blocking-I/O guard.
//!
//! `App::draw` marks the thread while a frame is running. Any function that
//! touches the database, the filesystem, the network, PGN parsing above 4 KB,
//! JSON parsing or image decoding asserts its entry with
//! [`crate::ui_thread_guard!`]. In debug builds a call from the marked thread
//! logs a prominent error with a backtrace (and panics at the end of the frame
//! when `CT_UI_GUARD_PANIC=1` is set, which the debug screen sweeps use to
//! fail loudly). Release builds compile the check out.
//!
//! The check is deferred to the end of the frame so a trip inside SQLite's
//! trace callback (called across the C boundary) never unwinds through FFI.
//!
//! The in-memory test fallback deliberately suspends the marker around its
//! synchronous closure so old unit tests can keep calling the same functions
//! directly; file-backed runs always execute the guarded code on workers or
//! outside a frame.

use std::cell::Cell;
#[cfg(debug_assertions)]
use std::cell::RefCell;

thread_local! {
    static UI_DEPTH: Cell<u32> = const { Cell::new(0) };
    #[cfg(debug_assertions)]
    static VIOLATION: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// RAII marker held for the duration of one UI frame pass.
pub struct UiGuard;

pub fn enter_ui_thread() -> UiGuard {
    #[cfg(debug_assertions)]
    {
        UI_DEPTH.with(|depth| {
            if depth.get() == 0 {
                VIOLATION.with(|slot| *slot.borrow_mut() = None);
            }
            depth.set(depth.get() + 1);
        });
    }
    UiGuard
}

impl Drop for UiGuard {
    fn drop(&mut self) {
        #[cfg(debug_assertions)]
        {
            let left = UI_DEPTH.with(|depth| {
                let next = depth.get().saturating_sub(1);
                depth.set(next);
                next
            });
            if left == 0 && std::env::var_os("CT_UI_GUARD_PANIC").is_some() {
                let violation = VIOLATION.with(|slot| slot.borrow_mut().take());
                if let Some(message) = violation {
                    panic!("{message}");
                }
            }
        }
    }
}

/// Temporarily leave the UI-thread marker for the deliberate in-memory
/// synchronous test fallback.
pub struct SuspendGuard {
    previous: u32,
}

pub fn suspend_ui_thread() -> SuspendGuard {
    let previous = UI_DEPTH.with(|depth| {
        let old = depth.get();
        depth.set(0);
        old
    });
    SuspendGuard { previous }
}

impl Drop for SuspendGuard {
    fn drop(&mut self) {
        UI_DEPTH.with(|depth| depth.set(self.previous));
    }
}

#[cfg(debug_assertions)]
pub fn in_ui_thread() -> bool {
    UI_DEPTH.with(|depth| depth.get() > 0)
}

/// Report blocking work attempted on the interface thread.
#[doc(hidden)]
#[cfg(debug_assertions)]
pub fn tripped(what: &str) {
    // Only the first trip in a frame takes a backtrace and logs; the frame
    // ends with a panic when the sweep flag is set, and one report is enough
    // to find the offending call site.
    let first = VIOLATION.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_some() {
            return false;
        }
        let backtrace = std::backtrace::Backtrace::force_capture();
        *slot = Some(format!(
            "blocking work on the UI thread: {what}\n{backtrace}"
        ));
        true
    });
    if first {
        let message = VIOLATION.with(|slot| slot.borrow().clone());
        if let Some(message) = message {
            tracing::error!(target: "ui_thread_guard", "{message}");
        }
    }
    // Outside a frame pass (for example a direct call in a debug test) there
    // is no guard drop to defer to, so report through the panic immediately
    // when the sweep asked for it.
    if UI_DEPTH.with(|depth| depth.get()) == 0
        && std::env::var_os("CT_UI_GUARD_PANIC").is_some()
    {
        let message = VIOLATION.with(|slot| slot.borrow_mut().take());
        if let Some(message) = message {
            panic!("{message}");
        }
    }
}

/// Assert that the caller is not the interface thread in debug builds.
///
/// Warns with a backtrace by default; set `CT_UI_GUARD_PANIC=1` to turn every
/// trip into a panic during the debug screen sweep.
#[macro_export]
macro_rules! ui_thread_guard {
    ($what:expr) => {{
        #[cfg(debug_assertions)]
        {
            if $crate::ui_thread::in_ui_thread() {
                $crate::ui_thread::tripped($what);
            }
        }
    }};
}
