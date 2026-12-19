//! One keyboard shortcut table and one global handler.
//!
//! Every shortcut the application knows about is listed in [`SHORTCUTS`].
//! The cheat-sheet (`?`) and Settings > Keyboard both render that table, so a
//! documented key and a working key cannot drift apart.

use std::time::Duration;

use egui::{
    Align2, Context, CornerRadius, Event, FontId, Key, Modifiers, MouseWheelUnit, RichText, Stroke,
    vec2,
};

use crate::app::{App, Route};
use crate::assets::fonts;
use crate::chess_core::PgnTags;
use crate::chess_core::tree::AnalysisTree;
use crate::ui::screens::game_review::{FreeStep, ReviewScreen};
use crate::ui::screens::training::{self, TrainingKey};
use crate::ui::widgets::{self, ButtonKind};

/// Rows for the cheat-sheet and Settings > Keyboard, in display order.
pub struct ShortcutSection {
    pub title: &'static str,
    pub rows: &'static [(&'static str, &'static str)],
}

pub const SHORTCUTS: &[ShortcutSection] = &[
    ShortcutSection {
        title: "Navigation",
        rows: &[
            ("F1", "Home"),
            ("F2", "Live Game"),
            ("F3", "Frame-time overlay"),
            ("F6", "Bot Ladder"),
            ("F8", "Calibration"),
            ("F", "Flip the active board"),
            ("N", "New game"),
            ("Ctrl+1 … Ctrl+8", "First eight sidebar pages"),
            ("Tab / Shift+Tab", "Move focus between controls"),
            (
                "Type a move + Enter",
                "Play a SAN or UCI move on the active board",
            ),
            ("?", "Keyboard shortcut sheet"),
            ("Esc", "Cancel selection or close overlay"),
        ],
    },
    ShortcutSection {
        title: "Moves and history",
        rows: &[
            ("Left / Right", "Previous / next move"),
            ("Up / Home", "Start of the line"),
            ("Down / End", "End of the line"),
            ("Hold Left / Right", "Repeat navigation about 30 steps/s"),
            ("Mouse wheel over board", "Step backwards / forwards"),
            (
                "Shift+Left / Shift+Right",
                "Previous / next key moment (Review)",
            ),
            ("Up / Down", "Previous / next variation (analysis board)"),
            ("Delete", "Delete the current variation (analysis board)"),
        ],
    },
    ShortcutSection {
        title: "Review and analysis",
        rows: &[
            ("Space", "Start / stop autoplay"),
            ("H", "Show / hide hint arrow"),
            ("B", "Show / hide best-line strip"),
            ("R", "Retry this mistake"),
            ("A", "Analyse this position on the free board"),
        ],
    },
    ShortcutSection {
        title: "Live game",
        rows: &[
            ("Left / Right", "Browse history read-only"),
            ("End", "Return to the live position"),
            ("Ctrl+Z", "Take back the last two plies"),
        ],
    },
    ShortcutSection {
        title: "Training",
        rows: &[
            (
                "Alt+1 / Alt+2 / Alt+3",
                "Switch Openings / Endgames / Vision tabs",
            ),
            ("Space", "Start / stop the training session"),
            ("Left / Right", "Step through the line in Learn mode"),
            ("Enter", "Next move in Learn, or continue after a verdict"),
            ("H", "Show / hide the move hint in Drill"),
            ("R", "Retry the current line"),
            ("1 … 5", "Rate recall when a line finishes"),
            ("Esc", "Back out of Endgames or a session"),
        ],
    },
    ShortcutSection {
        title: "Vision trainer",
        rows: &[
            ("Space", "Start / stop the 60 second round"),
            ("1 / 2 / 3", "Find the square / Square colour / Knight path"),
            ("L / D", "Answer Light or Dark in Square colour"),
            ("Esc", "End the active round"),
        ],
    },
    ShortcutSection {
        title: "Puzzles",
        rows: &[
            ("H", "Show the next move hint"),
            ("S", "Show the full solution"),
            ("R", "Retry the puzzle"),
            ("Enter / Space", "Next puzzle or next mistake"),
        ],
    },
    ShortcutSection {
        title: "Pathway Map",
        rows: &[
            ("Arrow keys", "Pan the map"),
            ("+ / -", "Zoom in / out"),
            ("0", "Reset pan and zoom"),
            ("Enter", "Open the selected step"),
        ],
    },
    ShortcutSection {
        title: "Lesson Player",
        rows: &[
            ("Left / Right", "Step back / forward through the lesson"),
            ("Enter", "Advance to the next step or question"),
            ("H", "Show the hint"),
            ("1 … 9", "Pick a quiz answer"),
            ("Esc", "Back to Learn"),
        ],
    },
    ShortcutSection {
        title: "Review Queue",
        rows: &[
            ("Enter", "Start or resume reviewing the queue"),
            ("P", "Pause or resume the running queue"),
            ("X", "Stop the queue and keep unfinished games"),
        ],
    },
    ShortcutSection {
        title: "Course Creator",
        rows: &[
            ("M", "Start a new course"),
            (
                "Enter",
                "Preview the selected lesson or advance the preview",
            ),
            ("Left / Right", "Step back / forward in the learner preview"),
            ("C", "Close the learner preview"),
            ("V", "Validate the course"),
            ("E", "Export the .course file"),
        ],
    },
    ShortcutSection {
        title: "Game Catalog",
        rows: &[
            ("/", "Focus the search field"),
            ("Enter", "Open the first visible game in review"),
            ("Space", "Select or deselect the first visible game"),
            ("Q", "Queue the selected games"),
            ("C", "Clear the catalog filters"),
        ],
    },
    ShortcutSection {
        title: "Calibration",
        rows: &[
            ("Enter", "Start the configured gauntlet"),
            ("X", "Stop the gauntlet"),
        ],
    },
    ShortcutSection {
        title: "Accounts & Import",
        rows: &[("S", "Sync the first linked account")],
    },
    ShortcutSection {
        title: "Learn",
        rows: &[
            ("Enter", "Play the next lesson"),
            ("P", "Open the Pathway Map"),
            ("C", "Open the Course Creator"),
        ],
    },
    ShortcutSection {
        title: "Home",
        rows: &[("G", "Start a new game"), ("S", "Open Accounts & Import")],
    },
    ShortcutSection {
        title: "Insights",
        rows: &[
            ("R", "Re-profile the games and pathway"),
            ("M", "Practise my mistakes"),
            ("T", "Retry loading the statistics"),
        ],
    },
    ShortcutSection {
        title: "Clipboard",
        rows: &[
            ("Ctrl+C", "Copy FEN"),
            ("Ctrl+Shift+C", "Copy PGN"),
            ("Ctrl+V", "Paste FEN or PGN into the analysis board"),
        ],
    },
];

/// Every (section, key) pair the dispatcher actually routes. Kept separately
/// from [`SHORTCUTS`] so a documented row and a working handler cannot drift
/// apart; `shortcut_table_matches_the_handler_registry` fails if they do.
#[cfg(test)]
pub const HANDLED_SHORTCUTS: &[(&str, &str)] = &[
    ("Navigation", "F1"),
    ("Navigation", "F2"),
    ("Navigation", "F3"),
    ("Navigation", "F6"),
    ("Navigation", "F8"),
    ("Navigation", "F"),
    ("Navigation", "N"),
    ("Navigation", "Ctrl+1 … Ctrl+8"),
    ("Navigation", "Tab / Shift+Tab"),
    ("Navigation", "Type a move + Enter"),
    ("Navigation", "?"),
    ("Navigation", "Esc"),
    ("Moves and history", "Left / Right"),
    ("Moves and history", "Up / Home"),
    ("Moves and history", "Down / End"),
    ("Moves and history", "Hold Left / Right"),
    ("Moves and history", "Mouse wheel over board"),
    ("Moves and history", "Shift+Left / Shift+Right"),
    ("Moves and history", "Up / Down"),
    ("Moves and history", "Delete"),
    ("Review and analysis", "Space"),
    ("Review and analysis", "H"),
    ("Review and analysis", "B"),
    ("Review and analysis", "R"),
    ("Review and analysis", "A"),
    ("Live game", "Left / Right"),
    ("Live game", "End"),
    ("Live game", "Ctrl+Z"),
    ("Training", "Alt+1 / Alt+2 / Alt+3"),
    ("Training", "Space"),
    ("Training", "Left / Right"),
    ("Training", "Enter"),
    ("Training", "H"),
    ("Training", "R"),
    ("Training", "1 … 5"),
    ("Training", "Esc"),
    ("Vision trainer", "Space"),
    ("Vision trainer", "1 / 2 / 3"),
    ("Vision trainer", "L / D"),
    ("Vision trainer", "Esc"),
    ("Puzzles", "H"),
    ("Puzzles", "S"),
    ("Puzzles", "R"),
    ("Puzzles", "Enter / Space"),
    ("Pathway Map", "Arrow keys"),
    ("Pathway Map", "+ / -"),
    ("Pathway Map", "0"),
    ("Pathway Map", "Enter"),
    ("Lesson Player", "Left / Right"),
    ("Lesson Player", "Enter"),
    ("Lesson Player", "H"),
    ("Lesson Player", "1 … 9"),
    ("Lesson Player", "Esc"),
    ("Review Queue", "Enter"),
    ("Review Queue", "P"),
    ("Review Queue", "X"),
    ("Course Creator", "M"),
    ("Course Creator", "Enter"),
    ("Course Creator", "Left / Right"),
    ("Course Creator", "C"),
    ("Course Creator", "V"),
    ("Course Creator", "E"),
    ("Game Catalog", "/"),
    ("Game Catalog", "Enter"),
    ("Game Catalog", "Space"),
    ("Game Catalog", "Q"),
    ("Game Catalog", "C"),
    ("Calibration", "Enter"),
    ("Calibration", "X"),
    ("Accounts & Import", "S"),
    ("Learn", "Enter"),
    ("Learn", "P"),
    ("Learn", "C"),
    ("Home", "G"),
    ("Home", "S"),
    ("Insights", "R"),
    ("Insights", "M"),
    ("Insights", "T"),
    ("Clipboard", "Ctrl+C"),
    ("Clipboard", "Ctrl+Shift+C"),
    ("Clipboard", "Ctrl+V"),
];

/// ~30 steps/s repeat for held navigation keys.
#[derive(Clone, Debug, Default)]
pub struct RepeatState {
    held: Option<(Key, bool)>,
    next_at: f64,
}

impl RepeatState {
    pub const PERIOD: f64 = 1.0 / 30.0;

    /// Record the key that is down and report whether it should act now.
    /// The first press acts immediately; repeats fire on our own schedule,
    /// ignoring the OS key-repeat rate.
    pub fn step(&mut self, now: f64, down: Option<(Key, bool)>) -> Option<(Key, bool)> {
        match down {
            Some((key, shift)) => {
                let same = self.held == Some((key, shift));
                if !same {
                    self.held = Some((key, shift));
                    self.next_at = now + Self::PERIOD;
                    Some((key, shift))
                } else if now + 1e-6 >= self.next_at {
                    self.next_at += Self::PERIOD;
                    if self.next_at <= now {
                        self.next_at = now + Self::PERIOD;
                    }
                    Some((key, shift))
                } else {
                    None
                }
            }
            None => {
                self.held = None;
                None
            }
        }
    }

    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    pub fn clear(&mut self) {
        self.held = None;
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

/// Global shortcut handler. Called once at the start of each frame, before any
/// widget draws; text fields own the keyboard while focused.
pub fn handle(app: &mut App, ctx: &Context) {
    pump_paste(app, ctx);
    if ctx.text_edit_focused() {
        app.key_repeat.clear();
        app.wheel_accum = 0.0;
        return;
    }

    // Escape is a priority key: close whatever overlay is on top first.
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        app.key_repeat.clear();
        if app.show_shortcuts {
            app.show_shortcuts = false;
            return;
        }
        if app.profile_menu_open {
            app.profile_menu_open = false;
            return;
        }
        if app.setup.is_some() {
            app.setup = None;
            return;
        }
        if app.delete_confirm.is_some() {
            app.delete_confirm = None;
            return;
        }
        if app.route == Route::Training {
            training::handle_escape(app, crate::data::now());
            return;
        }
        if app.route == Route::LessonPlayer {
            app.navigate(Route::LearnHome, ctx);
            return;
        }
        if app.route == Route::CourseCreator {
            app.navigate(Route::LearnHome, ctx);
            return;
        }
        cancel_board_interaction(app);
        return;
    }

    let now = ctx.input(|i| i.time);

    // Cheat sheet.
    let question = ctx.input_mut(|i| {
        i.consume_key(Modifiers::NONE, Key::Questionmark)
            || i.consume_key(Modifiers::SHIFT, Key::Slash)
    });
    if question {
        app.show_shortcuts = !app.show_shortcuts;
    }

    // Function keys jump to the screens they are labelled with.
    let function_route = ctx.input_mut(|i| {
        if i.consume_key(Modifiers::NONE, Key::F1) {
            Some(Route::Home)
        } else if i.consume_key(Modifiers::NONE, Key::F2) {
            Some(Route::LiveGame)
        } else if i.consume_key(Modifiers::NONE, Key::F6) {
            Some(Route::BotLadder)
        } else if i.consume_key(Modifiers::NONE, Key::F8) {
            Some(Route::Calibration)
        } else {
            None
        }
    });
    if let Some(route) = function_route {
        app.show_shortcuts = false;
        app.navigate(route, ctx);
    }

    // F3 toggles the frame-time overlay. Live Game moved to F2 so this key is
    // reserved for diagnostics without losing a route shortcut.
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F3)) {
        app.show_perf_overlay = !app.show_perf_overlay;
        app.toast(
            if app.show_perf_overlay {
                "Performance overlay on (F3)"
            } else {
                "Performance overlay off (F3)"
            },
            false,
        );
    }

    // Ctrl+1..8 jump to the first eight sidebar pages.
    let digit_keys = [
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
    ];
    if let Some(index) = ctx.input_mut(|i| {
        digit_keys
            .iter()
            .position(|key| i.consume_key(Modifiers::COMMAND, *key))
    }) && let Some(route) = Route::SIDEBAR.get(index).copied()
    {
        app.show_shortcuts = false;
        app.navigate(route, ctx);
    }

    // Clipboard: copy PGN is checked before copy FEN because
    // `matches_logically` ignores an extra Shift.
    let copy_event = ctx.input_mut(|i| {
        let had = i.events.iter().any(|e| matches!(e, Event::Copy));
        i.events.retain(|e| !matches!(e, Event::Copy));
        had
    });
    let copy_pgn_key =
        ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::C));
    let copy_fen_key = if copy_pgn_key {
        false
    } else {
        ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::C))
    };
    if copy_pgn_key {
        copy_pgn(app, ctx);
    } else if copy_event || copy_fen_key {
        copy_fen(app, ctx);
    }

    let pasted: Vec<String> = ctx.input_mut(|i| {
        let mut texts = Vec::new();
        i.events.retain(|event| match event {
            Event::Paste(text) => {
                if !text.is_empty() {
                    texts.push(text.clone());
                }
                false
            }
            _ => true,
        });
        texts
    });
    let _paste_key = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::V));
    for text in pasted {
        paste_clipboard(app, ctx, &text);
    }

    // New game and flip work everywhere.
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::N)) {
        let mode = app
            .live
            .as_ref()
            .map(|s| s.mode)
            .unwrap_or(crate::ui::screens::live_game::GameMode::Bot);
        app.open_game_setup_mode(app.opponent.clone(), mode, ctx);
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F)) {
        flip_active(app);
    }

    // Live-game takeback.
    if matches!(app.route, Route::LiveGame | Route::LiveGameWood)
        && app.live.is_some()
        && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z))
    {
        crate::ui::screens::live_game::take_back(app);
    }

    // Screen-specific keys: Review / analysis board.
    if app.route == Route::GameReview && app.review.is_some() {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
            with_review(app, |_, screen| {
                if screen.tab == 0 {
                    screen.toggle_autoplay(now);
                }
            });
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::H)) {
            with_review(app, |_, screen| {
                if screen.tab == 0 {
                    screen.overlay_best = !screen.overlay_best;
                } else {
                    screen.free.show_hint = !screen.free.show_hint;
                }
            });
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::B)) {
            with_review(app, |_, screen| {
                if screen.tab == 0 {
                    screen.show_best_line = !screen.show_best_line;
                } else {
                    screen.free.show_best_line = !screen.free.show_best_line;
                }
            });
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::R)) {
            with_review(app, |app, screen| {
                if screen.tab == 0 {
                    screen.shortcut_retry(app);
                }
            });
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::A)) {
            with_review(app, |app, screen| {
                if screen.tab == 0 {
                    screen.shortcut_analysis_here(app);
                }
            });
        }
        let delete_free = app.review.as_ref().is_some_and(|s| s.tab == 1);
        if delete_free && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete)) {
            with_review(app, |app, screen| {
                screen.free_step(app, FreeStep::Delete);
            });
        }
    }

    // Training keys: Alt+1/2/3 switch tabs; the active tab owns its keys.
    if app.route == Route::Training {
        let unix_now = crate::data::now();
        // Alt+1..3 are checked first because plain digit shortcuts ignore an
        // extra Alt in egui's logical modifier matching.
        for (key, target) in [(Key::Num1, 0usize), (Key::Num2, 1), (Key::Num3, 2)] {
            if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, key)) {
                training::select_tab(app, target);
            }
        }
        let tab = training::active_tab(app);
        if tab == 2 {
            use crate::ui::screens::vision::VisionKey;
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
                crate::ui::screens::vision::handle_shortcut(app, VisionKey::StartStop);
            }
            for (key, drill) in [(Key::Num1, 0usize), (Key::Num2, 1), (Key::Num3, 2)] {
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                    crate::ui::screens::vision::handle_shortcut(app, VisionKey::Drill(drill));
                }
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::L)) {
                crate::ui::screens::vision::handle_shortcut(app, VisionKey::Light);
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::D)) {
                crate::ui::screens::vision::handle_shortcut(app, VisionKey::Dark);
            }
        } else if tab == 0 {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
                training::handle_shortcut(app, TrainingKey::Toggle, unix_now);
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::H)) {
                training::handle_shortcut(app, TrainingKey::Hint, unix_now);
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::R)) {
                training::handle_shortcut(app, TrainingKey::Retry, unix_now);
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                training::handle_shortcut(app, TrainingKey::Enter, unix_now);
            }
            for (key, quality) in [
                (Key::Num1, 1u8),
                (Key::Num2, 2),
                (Key::Num3, 3),
                (Key::Num4, 4),
                (Key::Num5, 5),
            ] {
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                    training::handle_shortcut(app, TrainingKey::Rate(quality), unix_now);
                }
            }
        }
    }

    // Lesson Player keys: Enter advances, H shows the hint, 1 to 9 pick a
    // quiz answer. Left/Right are handled with hold-repeat in apply_nav.
    if app.route == Route::LessonPlayer {
        let unix_now = crate::data::now();
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            crate::ui::screens::lesson::handle_key(
                app,
                crate::ui::screens::lesson::LessonKey::Enter,
                unix_now,
            );
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::H)) {
            crate::ui::screens::lesson::handle_key(
                app,
                crate::ui::screens::lesson::LessonKey::Hint,
                unix_now,
            );
        }
        for (key, choice) in [
            (Key::Num1, 0usize),
            (Key::Num2, 1),
            (Key::Num3, 2),
            (Key::Num4, 3),
            (Key::Num5, 4),
            (Key::Num6, 5),
            (Key::Num7, 6),
            (Key::Num8, 7),
            (Key::Num9, 8),
        ] {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                crate::ui::screens::lesson::handle_key(
                    app,
                    crate::ui::screens::lesson::LessonKey::Select(choice),
                    unix_now,
                );
            }
        }
    }

    // Puzzle keys: H hint, S solution, R retry, Enter or Space next.
    if app.route == Route::Puzzles {
        use crate::ui::screens::puzzles::PuzzleKey;
        let mut pressed = None;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::H)) {
            pressed = Some(PuzzleKey::Hint);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::S)) {
            pressed = Some(PuzzleKey::Solution);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::R)) {
            pressed = Some(PuzzleKey::Retry);
        }
        if ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Space)
        }) {
            pressed = Some(PuzzleKey::Next);
        }
        if let Some(key) = pressed {
            crate::ui::screens::puzzles::handle_shortcut(app, key);
            crate::perf::latency::reflect(crate::perf::latency::Kind::PuzzleAction);
        }
    }

    // Pathway Map keys: arrows pan, plus/minus zoom, 0 resets, Enter opens.
    if app.route == Route::PathwayMap {
        use crate::ui::screens::pathway::PathwayKey;
        let mut dx = 0.0f32;
        let mut dy = 0.0f32;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft)) {
            dx -= 72.0;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight)) {
            dx += 72.0;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
            dy -= 72.0;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
            dy += 72.0;
        }
        let mut handled = false;
        if dx != 0.0 || dy != 0.0 {
            crate::ui::screens::pathway::handle_shortcut(app, PathwayKey::Pan(dx, dy));
            handled = true;
        }
        let zoom_in = ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Plus)
                || i.consume_key(Modifiers::NONE, Key::Equals)
                || i.consume_key(Modifiers::SHIFT, Key::Equals)
        });
        if zoom_in {
            crate::ui::screens::pathway::handle_shortcut(app, PathwayKey::ZoomIn);
            handled = true;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Minus)) {
            crate::ui::screens::pathway::handle_shortcut(app, PathwayKey::ZoomOut);
            handled = true;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Num0)) {
            crate::ui::screens::pathway::handle_shortcut(app, PathwayKey::Reset);
            handled = true;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            crate::ui::screens::pathway::handle_shortcut(app, PathwayKey::OpenSelected);
            handled = true;
        }
        if handled {
            crate::perf::latency::reflect(crate::perf::latency::Kind::PathwayCommand);
        }
    }

    // Review Queue keys.
    if app.route == Route::ReviewQueue {
        use crate::ui::screens::queue::QueueKey;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            crate::ui::screens::queue::handle_shortcut(app, QueueKey::Start);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::P)) {
            crate::ui::screens::queue::handle_shortcut(app, QueueKey::TogglePause);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::X)) {
            crate::ui::screens::queue::handle_shortcut(app, QueueKey::Stop);
        }
    }

    // Course Creator keys.
    if app.route == Route::CourseCreator {
        use crate::ui::screens::creator::CreatorKey;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::M)) {
            crate::ui::screens::creator::handle_shortcut(app, CreatorKey::New);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            crate::ui::screens::creator::handle_shortcut(app, CreatorKey::PreviewNext);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft)) {
            crate::ui::screens::creator::handle_shortcut(app, CreatorKey::PreviewBack);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight)) {
            crate::ui::screens::creator::handle_shortcut(app, CreatorKey::PreviewNext);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::C)) {
            crate::ui::screens::creator::handle_shortcut(app, CreatorKey::PreviewClose);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::V)) {
            crate::ui::screens::creator::handle_shortcut(app, CreatorKey::Validate);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::E)) {
            crate::ui::screens::creator::handle_shortcut(app, CreatorKey::Export);
        }
    }

    // Game Catalog keys.
    if app.route == Route::GameCatalog {
        use crate::ui::screens::catalog::CatalogKey;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Slash)) {
            crate::ui::screens::catalog::handle_shortcut(app, CatalogKey::FocusSearch, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            crate::ui::screens::catalog::handle_shortcut(app, CatalogKey::OpenFirst, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
            crate::ui::screens::catalog::handle_shortcut(app, CatalogKey::ToggleSelectFirst, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Q)) {
            crate::ui::screens::catalog::handle_shortcut(app, CatalogKey::QueueSelected, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::C)) {
            crate::ui::screens::catalog::handle_shortcut(app, CatalogKey::ClearFilters, ctx);
        }
    }

    // Calibration keys.
    if app.route == Route::Calibration {
        use crate::ui::screens::calibration::CalibrationKey;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            crate::ui::screens::calibration::handle_shortcut(app, CalibrationKey::Start);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::X)) {
            crate::ui::screens::calibration::handle_shortcut(app, CalibrationKey::Stop);
        }
    }

    // Accounts & Import keys.
    if app.route == Route::Accounts && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::S)) {
        crate::ui::screens::accounts::handle_shortcut(
            app,
            crate::ui::screens::accounts::AccountsKey::SyncFirst,
        );
    }

    // Learn keys.
    if app.route == Route::LearnHome {
        use crate::ui::screens::learn::LearnKey;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            crate::ui::screens::learn::handle_shortcut(app, LearnKey::PlayNext, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::P)) {
            crate::ui::screens::learn::handle_shortcut(app, LearnKey::Pathway, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::C)) {
            crate::ui::screens::learn::handle_shortcut(app, LearnKey::Creator, ctx);
        }
    }

    // Home keys.
    if app.route == Route::Home {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::G)) {
            app.navigate(Route::LiveGame, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::S)) {
            app.navigate(Route::Accounts, ctx);
        }
    }

    // Insights keys.
    if app.route == Route::Insights {
        use crate::ui::screens::insights::InsightsKey;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::R)) {
            crate::ui::screens::insights::handle_shortcut(app, InsightsKey::ReProfile, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::M)) {
            crate::ui::screens::insights::handle_shortcut(app, InsightsKey::PracticeMistakes, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::T)) {
            crate::ui::screens::insights::handle_shortcut(app, InsightsKey::Retry, ctx);
        }
    }

    // Wheel over the active board steps the history instead of scrolling the
    // outer page.
    handle_wheel(app, ctx);

    // Arrow / Home / End navigation with our own 30 steps/s hold-repeat.
    handle_nav(app, ctx, now);
}

/// Run a closure with the review screen temporarily taken out of the app so
/// the closure can borrow both the screen and the app.
fn with_review<R>(app: &mut App, f: impl FnOnce(&mut App, &mut ReviewScreen) -> R) -> Option<R> {
    let mut screen = app.review.take()?;
    let result = f(app, &mut screen);
    app.review = Some(screen);
    Some(result)
}

fn active_board_rect(app: &App) -> Option<egui::Rect> {
    match app.route {
        Route::LiveGame | Route::LiveGameWood => app.live.as_ref().and_then(|s| s.board.last_rect),
        Route::GameReview => app.review.as_ref().and_then(|s| {
            if s.tab == 0 {
                s.board.last_rect
            } else {
                s.free.board.last_rect
            }
        }),
        Route::Training => training::active_board_rect(app),
        _ => None,
    }
}

fn board_routes(app: &App) -> bool {
    matches!(
        app.route,
        Route::LiveGame | Route::LiveGameWood | Route::GameReview | Route::Training
    )
}

fn handle_wheel(app: &mut App, ctx: &Context) {
    if !board_routes(app) {
        return;
    }
    let Some(rect) = active_board_rect(app) else {
        return;
    };
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    if !rect.contains(pos) {
        return;
    }
    const WHEEL_STEP: f32 = 40.0;
    let dy = ctx.input_mut(|i| {
        let mut total = 0.0f32;
        i.events.retain(|event| match event {
            Event::MouseWheel { unit, delta, .. } => {
                let scale = match unit {
                    MouseWheelUnit::Point => 1.0,
                    MouseWheelUnit::Line => 40.0,
                    MouseWheelUnit::Page => 400.0,
                };
                total += delta.y * scale;
                false
            }
            _ => true,
        });
        // Keep the outer ScrollArea from also scrolling this frame.
        i.smooth_scroll_delta = vec2(0.0, 0.0);
        total
    });
    if dy == 0.0 {
        return;
    }
    app.wheel_accum += dy;
    let mut back = 0i32;
    while app.wheel_accum >= WHEEL_STEP {
        app.wheel_accum -= WHEEL_STEP;
        back += 1;
    }
    while app.wheel_accum <= -WHEEL_STEP {
        app.wheel_accum += WHEEL_STEP;
        back -= 1;
    }
    for _ in 0..back.abs() {
        if back > 0 {
            apply_nav(app, Key::ArrowLeft, false);
        } else {
            apply_nav(app, Key::ArrowRight, false);
        }
    }
}

fn handle_nav(app: &mut App, ctx: &Context, now: f64) {
    if !board_routes(app) && app.route != Route::LessonPlayer {
        app.key_repeat.clear();
        return;
    }
    let (chosen, shift) = ctx.input_mut(|i| {
        let blocked = i.modifiers.ctrl || i.modifiers.command || i.modifiers.alt;
        let mut pressed = None;
        for event in &i.events {
            if let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
                && NAV_KEYS.contains(key)
                && !modifiers.ctrl
                && !modifiers.command
                && !modifiers.alt
            {
                pressed = Some(*key);
                break;
            }
        }
        // Consume navigation key events so widgets and scroll areas do not
        // also react to them.
        i.events.retain(|event| {
            !matches!(
                event,
                Event::Key {
                    key,
                    modifiers,
                    ..
                } if NAV_KEYS.contains(key)
                    && !modifiers.ctrl
                    && !modifiers.command
                    && !modifiers.alt
            )
        });
        if blocked {
            (None, false)
        } else {
            let down = pressed.or_else(|| NAV_KEYS.iter().copied().find(|k| i.key_down(*k)));
            (down, i.modifiers.shift)
        }
    });

    let action = app.key_repeat.step(now, chosen.map(|k| (k, shift)));
    if let Some((key, shift)) = action {
        // A fresh press already stamped the latency start in raw input capture;
        // a hold-repeat tick starts at this frame's own scheduled time.
        if !crate::perf::latency::frame_has_input(crate::perf::latency::Kind::ArrowStep) {
            crate::perf::latency::start_frame(crate::perf::latency::Kind::ArrowStep);
        }
        if apply_nav(app, key, shift) {
            crate::perf::latency::reflect(crate::perf::latency::Kind::ArrowStep);
        }
    }
    if app.key_repeat.is_held() {
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

fn apply_nav(app: &mut App, key: Key, shift: bool) -> bool {
    match app.route {
        Route::LiveGame | Route::LiveGameWood => {
            let Some(state) = app.live.as_mut() else {
                return false;
            };
            match key {
                Key::ArrowLeft => state.browse_step(-1),
                Key::ArrowRight => state.browse_step(1),
                Key::ArrowUp | Key::Home => state.browse_home(),
                Key::ArrowDown | Key::End => state.browse_end(),
                _ => false,
            }
        }
        Route::GameReview => {
            let Some(mut screen) = app.review.take() else {
                return false;
            };
            let changed = if screen.tab == 0 {
                let before = screen.ply;
                let last = screen
                    .view
                    .as_ref()
                    .map(crate::ui::screens::game_review::ReviewView::last_ply)
                    .unwrap_or(0);
                match key {
                    Key::ArrowLeft if shift => screen.key_moment_step(-1),
                    Key::ArrowRight if shift => screen.key_moment_step(1),
                    Key::ArrowLeft => screen.goto(screen.ply.saturating_sub(1)),
                    Key::ArrowRight => screen.goto((screen.ply + 1).min(last)),
                    Key::ArrowUp | Key::Home => screen.goto(0),
                    Key::ArrowDown | Key::End => screen.goto(last),
                    _ => {}
                }
                screen.ply != before
            } else {
                let step = match key {
                    Key::ArrowLeft if !shift => Some(FreeStep::Back),
                    Key::ArrowRight if !shift => Some(FreeStep::Forward),
                    Key::ArrowUp => Some(FreeStep::PrevVariation),
                    Key::ArrowDown => Some(FreeStep::NextVariation),
                    Key::Home => Some(FreeStep::Start),
                    Key::End => Some(FreeStep::End),
                    _ => None,
                };
                if let Some(step) = step {
                    screen.free_step(app, step);
                    true
                } else {
                    false
                }
            };
            app.review = Some(screen);
            changed
        }
        Route::Training => training::apply_nav(app, key, crate::data::now()),
        Route::LessonPlayer => match key {
            Key::ArrowLeft => {
                crate::ui::screens::lesson::handle_key(
                    app,
                    crate::ui::screens::lesson::LessonKey::Back,
                    crate::data::now(),
                );
                true
            }
            Key::ArrowRight => {
                crate::ui::screens::lesson::handle_key(
                    app,
                    crate::ui::screens::lesson::LessonKey::Forward,
                    crate::data::now(),
                );
                true
            }
            _ => false,
        },
        _ => false,
    }
}

fn flip_active(app: &mut App) {
    match app.route {
        Route::LiveGame | Route::LiveGameWood => {
            if let Some(state) = app.live.as_mut() {
                state.flip = !state.flip;
            }
        }
        Route::GameReview => {
            if let Some(screen) = app.review.as_mut() {
                if screen.tab == 0 {
                    screen.flip = !screen.flip;
                } else {
                    screen.free.flip = !screen.free.flip;
                }
            }
        }
        Route::Training => training::flip_active(app),
        Route::Puzzles => crate::ui::screens::puzzles::flip_active(app),
        _ => {}
    }
}

fn cancel_board_interaction(app: &mut App) {
    match app.route {
        Route::LiveGame | Route::LiveGameWood => {
            if let Some(state) = app.live.as_mut() {
                state.board.cancel_interaction();
            }
        }
        Route::GameReview => {
            if let Some(screen) = app.review.as_mut() {
                if screen.tab == 0 {
                    screen.board.cancel_interaction();
                } else {
                    screen.free.board.cancel_interaction();
                }
            }
        }
        Route::Training => training::cancel_board_interaction(app),
        Route::Puzzles => crate::ui::screens::puzzles::cancel_board_interaction(app),
        _ => {}
    }
}

fn copy_fen(app: &mut App, ctx: &Context) {
    let fen = match app.route {
        Route::LiveGame | Route::LiveGameWood => {
            app.live.as_ref().map(|state| match state.browse_ply {
                Some(ply) => state.game.position_at(ply).fen(),
                None => state.game.fen(),
            })
        }
        Route::GameReview => app.review.as_ref().and_then(|screen| {
            if screen.tab == 1 {
                Some(screen.free.tree.current_fen())
            } else {
                screen.view.as_ref().map(|view| {
                    view.fens
                        .get(screen.ply.min(view.fens.len().saturating_sub(1)))
                        .cloned()
                        .unwrap_or_else(|| view.position_at(screen.ply).fen())
                })
            }
        }),
        Route::Training => training::current_fen(app),
        Route::Puzzles => crate::ui::screens::puzzles::current_fen(app),
        _ => None,
    }
    .or_else(|| app.live.as_ref().map(|state| state.game.fen()))
    .or_else(|| {
        app.review.as_ref().and_then(|screen| {
            screen
                .view
                .as_ref()
                .map(|view| view.position_at(screen.ply).fen())
                .or_else(|| Some(screen.free.tree.current_fen()))
        })
    });
    let Some(fen) = fen else {
        return;
    };
    ctx.copy_text(fen.clone());
    if app.route == Route::GameReview {
        with_review(app, |_, screen| {
            screen.free.fen_input = fen;
            screen.free.notice = Some("FEN copied.".into());
        });
    }
    app.toast("FEN copied to clipboard", false);
}

fn copy_pgn(app: &mut App, ctx: &Context) {
    let pgn = match app.route {
        Route::LiveGame | Route::LiveGameWood => crate::ui::screens::live_game::current_pgn(app),
        Route::GameReview => app
            .review
            .as_ref()
            .map(|screen| {
                if screen.tab == 1 {
                    screen
                        .free
                        .tree
                        .to_pgn(&PgnTags::with_players("Player", "Analysis"))
                } else if let Some(view) = screen.view.as_ref() {
                    let game = view.position_at(view.last_ply());
                    game.to_pgn(&PgnTags::with_players("White", "Black"))
                } else {
                    String::new()
                }
            })
            .unwrap_or_default(),
        _ => String::new(),
    };
    if pgn.trim().is_empty() {
        return;
    }
    ctx.copy_text(pgn);
    app.toast("PGN copied to clipboard", false);
}

/// A FEN's first field is the board placement: eight ranks separated by
/// slashes, with no PGN header bracket.
pub fn looks_like_fen(text: &str) -> bool {
    text.split_whitespace()
        .next()
        .is_some_and(|field| field.matches('/').count() == 7 && !field.contains('['))
}

/// Result of parsing clipboard text off the UI thread.
pub enum PasteOutcome {
    Pgn {
        tree: AnalysisTree,
        warnings: Vec<String>,
    },
    Fen {
        tree: AnalysisTree,
        fen: String,
    },
    Error {
        message: String,
        navigate: bool,
    },
}

/// Apply a pending clipboard parse result once the worker finishes, even if
/// the user has moved to another screen.
fn pump_paste(app: &mut App, ctx: &Context) {
    let outcome = match app.review.as_mut() {
        Some(screen) => match screen.paste_job.as_mut() {
            Some(job) => {
                let ready = job.poll();
                if ready.is_some() {
                    screen.paste_job = None;
                }
                ready
            }
            None => None,
        },
        None => None,
    };
    let Some(outcome) = outcome else {
        return;
    };
    let Some(mut screen) = app.review.take() else {
        return;
    };
    let navigate = screen.apply_paste(outcome);
    app.review = Some(screen);
    if navigate {
        app.navigate(Route::GameReview, ctx);
    }
}

fn paste_clipboard(app: &mut App, ctx: &Context, text: &str) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return;
    }
    let looks_fen = looks_like_fen(trimmed);
    let text = trimmed.to_string();
    let job = app.io_job(move || {
        let parse_fen = || match AnalysisTree::from_fen(&text) {
            Ok(tree) => PasteOutcome::Fen {
                tree,
                fen: text.clone(),
            },
            Err(e) => PasteOutcome::Error {
                message: format!("Clipboard was not a FEN or PGN: {e}"),
                navigate: true,
            },
        };
        if !looks_fen {
            match AnalysisTree::from_pgn(&text) {
                Ok((tree, warnings)) => return PasteOutcome::Pgn { tree, warnings },
                Err(_) => return parse_fen(),
            }
        }
        parse_fen()
    });
    let mut job = job;
    if let Some(outcome) = job.poll() {
        // In-memory test apps finish synchronously so tests observe the
        // loaded board immediately; file-backed apps always go through the
        // worker and the next frame applies the result.
        let navigate = {
            let screen = app.review.get_or_insert_with(ReviewScreen::default);
            screen.apply_paste(outcome)
        };
        if navigate {
            app.navigate(Route::GameReview, ctx);
        }
        return;
    }
    let screen = app.review.get_or_insert_with(ReviewScreen::default);
    screen.paste_job = Some(job);
    ctx.request_repaint();
}

/// Draw the `?` cheat-sheet from the shared table.
pub fn draw_sheet(app: &mut App, ctx: &Context) {
    if !app.show_shortcuts {
        return;
    }
    let theme = app.theme().clone();
    let mut close = false;
    egui::Window::new("shortcuts")
        .id(egui::Id::unique("shortcuts-sheet"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .frame(
            egui::Frame::NONE
                .fill(theme.surface.c())
                .stroke(Stroke::new(1.0, theme.border.c()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(18)),
        )
        .show(ctx, |ui| {
            ui.set_width(420.0);
            widgets::section_label(ui, &theme, "Keyboard shortcuts");
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .id_salt("shortcuts-sheet-scroll")
                .max_height(480.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    render_keyboard_list(ui, &theme, app.locale);
                });
            ui.add_space(6.0);
            widgets::divider(ui, &theme);
            ui.add_space(8.0);
            if widgets::button(ui, &theme, "Close", ButtonKind::Ghost).clicked() {
                close = true;
            }
        });
    if close {
        app.show_shortcuts = false;
    }
}

/// Localized action text for the one shortcut whose wording differs by locale.
fn action_text(locale: crate::locale::Locale, action: &'static str) -> &'static str {
    match action {
        "Analyse this position on the free board" => locale.pick(
            "Analyse this position on the free board",
            "Analyze this position on the free board",
        ),
        other => other,
    }
}

/// The read-only shortcut list, shared by the cheat-sheet and Settings.
pub fn render_keyboard_list(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    locale: crate::locale::Locale,
) {
    for (si, section) in SHORTCUTS.iter().enumerate() {
        if si > 0 {
            ui.add_space(8.0);
        }
        widgets::section_label(ui, theme, section.title);
        ui.add_space(2.0);
        for (key, action) in section.rows {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(*key)
                        .font(fonts::mono(10.5))
                        .color(theme.accent.c()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(action_text(locale, action))
                            .font(FontId::proportional(11.0))
                            .color(theme.text.c()),
                    );
                });
            });
            ui.add_space(2.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Route;
    use crate::app::test_support::test_app;
    use crate::chess_core::Game;
    use crate::ui::screens::game_review::ReviewScreen;
    use crate::ui::screens::live_game::LiveGameState;
    use egui::{Event, Key, Modifiers, RawInput};

    fn key_event(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn ctrl() -> Modifiers {
        Modifiers::CTRL | Modifiers::COMMAND
    }

    fn run(ctx: &egui::Context, app: &mut App, raw: RawInput) -> Vec<egui::OutputCommand> {
        let output = ctx.run_pass(raw, |ctx| handle(app, ctx));
        let commands = output.platform_output.commands.clone();
        output.drop_without_applying_deltas();
        commands
    }

    fn copy_texts(commands: &[egui::OutputCommand]) -> Vec<String> {
        commands
            .iter()
            .filter_map(|c| match c {
                egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_shortcut_table_lists_every_documented_key_once() {
        assert!(!SHORTCUTS.is_empty());
        let mut rows = Vec::new();
        for section in SHORTCUTS {
            assert!(!section.title.is_empty());
            assert!(!section.rows.is_empty(), "{} is empty", section.title);
            for (key, action) in section.rows {
                assert!(!key.is_empty() && !action.is_empty());
                rows.push((section.title, *key));
            }
        }
        let mut unique = rows.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), rows.len(), "duplicate shortcut rows");

        let keys: Vec<&str> = SHORTCUTS
            .iter()
            .flat_map(|s| s.rows.iter().map(|(k, _)| *k))
            .collect();
        for expected in [
            "F1",
            "F2",
            "F3",
            "F6",
            "F8",
            "F",
            "N",
            "?",
            "Esc",
            "Left / Right",
            "Up / Home",
            "Down / End",
            "Shift+Left / Shift+Right",
            "Delete",
            "Space",
            "H",
            "B",
            "R",
            "A",
            "Enter",
            "1 … 5",
            "Ctrl+Z",
            "Ctrl+C",
            "Ctrl+Shift+C",
            "Ctrl+V",
        ] {
            assert!(keys.contains(&expected), "missing shortcut {expected}");
        }
    }

    #[test]
    fn shortcut_table_matches_the_handler_registry() {
        let mut table: Vec<(&str, &str)> = SHORTCUTS
            .iter()
            .flat_map(|section| {
                section
                    .rows
                    .iter()
                    .map(move |(key, _)| (section.title, *key))
            })
            .collect();
        let mut handled = HANDLED_SHORTCUTS.to_vec();
        table.sort_unstable();
        handled.sort_unstable();
        assert_eq!(
            table, handled,
            "the ? shortcut sheet and the handlers have drifted apart"
        );
        table.dedup();
        assert_eq!(table.len(), handled.len(), "duplicate handled shortcut row");
    }

    #[test]
    fn repeat_fires_immediately_then_about_thirty_times_a_second() {
        let mut repeat = RepeatState::default();
        let key = Some((Key::ArrowLeft, false));
        assert_eq!(repeat.step(0.0, key), Some((Key::ArrowLeft, false)));
        // Same frame / before the period: nothing.
        assert_eq!(repeat.step(0.005, key), None);
        let mut steps = 1usize;
        let mut t = 0.0;
        // Simulate 120 Hz frames for three seconds while the key stays down.
        for _ in 0..360 {
            t += 1.0 / 120.0;
            if repeat.step(t, key).is_some() {
                steps += 1;
            }
        }
        // 3 s at ~30/s plus the first immediate press.
        assert!((89..=92).contains(&steps), "got {steps} steps in 3 s");
        assert!(repeat.is_held());
        assert_eq!(repeat.step(t, None), None);
        assert!(!repeat.is_held());
    }

    #[test]
    fn fen_detection_does_not_mistake_pgn_for_fen() {
        let start = Game::new().fen();
        assert!(looks_like_fen(&start));
        assert!(looks_like_fen(&format!("  {start}  ")));
        assert!(!looks_like_fen("1. e4 e5 2. Nf3"));
        assert!(!looks_like_fen("[Event \"X\"]\n\n1. e4 e5"));
        assert!(!looks_like_fen(""));
    }

    #[test]
    fn plain_copy_event_copies_the_live_fen() {
        let mut app = test_app();
        let mut state = LiveGameState::new();
        state.game.play_uci("e2e4").unwrap();
        let fen = state.game.fen();
        app.live = Some(state);
        app.route = Route::LiveGame;
        let ctx = egui::Context::default();
        let copied = copy_texts(&run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![Event::Copy],
                ..Default::default()
            },
        ));
        assert_eq!(copied, vec![fen]);
    }

    #[test]
    fn ctrl_shift_c_copies_pgn_while_ctrl_c_copies_fen() {
        let mut app = test_app();
        let mut screen = ReviewScreen::default();
        let tree = AnalysisTree::from_pgn("[White \"A\"]\n[Black \"B\"]\n\n1. e4 e5 2. Nf3 Nc6 *")
            .expect("pgn tree")
            .0;
        screen.free.tree = tree;
        screen.tab = 1;
        app.review = Some(screen);
        app.route = Route::GameReview;
        let ctx = egui::Context::default();
        let commands = run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::C, ctrl() | Modifiers::SHIFT)],
                ..Default::default()
            },
        );
        let pgn = copy_texts(&commands)
            .into_iter()
            .next()
            .expect("copy command");
        assert!(pgn.contains("1. e4 e5 2. Nf3 Nc6"), "got {pgn:?}");
        assert!(!looks_like_fen(&pgn));

        let commands = run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::C, ctrl())],
                ..Default::default()
            },
        );
        let fen = copy_texts(&commands)
            .into_iter()
            .next()
            .expect("copy command");
        assert!(looks_like_fen(&fen), "got {fen:?}");
    }

    #[test]
    fn paste_event_loads_a_fen_and_a_pgn_into_the_analysis_board() {
        let mut app = test_app();
        let start = Game::new().fen();
        let ctx = egui::Context::default();
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![Event::Paste(start.clone())],
                ..Default::default()
            },
        );
        assert_eq!(app.route, Route::GameReview);
        let screen = app.review.as_ref().expect("review screen");
        assert_eq!(screen.tab, 1);
        assert_eq!(screen.free.tree.current_fen(), start);

        let mut app = test_app();
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![Event::Paste(
                    "[White \"A\"]\n[Black \"B\"]\n\n1. e4 e5 2. Nf3 Nc6 *".into(),
                )],
                ..Default::default()
            },
        );
        let screen = app.review.as_ref().expect("review screen");
        assert_eq!(screen.tab, 1);
        assert_eq!(screen.free.tree.nodes.len(), 4, "four plies loaded");
    }

    #[test]
    fn invalid_paste_reports_an_error_without_panicking() {
        let mut app = test_app();
        assert!(app.review.is_none());
        let ctx = egui::Context::default();
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![Event::Paste("not a fen or a pgn {{{".into())],
                ..Default::default()
            },
        );
        let screen = app.review.as_ref().expect("review screen exists");
        let error = screen.free.error.as_deref().unwrap_or("");
        assert!(error.contains("not a FEN or PGN"), "got {error:?}");
        assert!(screen.free.tree.nodes.is_empty());
    }

    #[test]
    fn keyboard_navigation_works_in_live_history_without_clicking_the_board() {
        let mut app = test_app();
        let mut state = LiveGameState::new();
        for mv in ["e2e4", "e7e5", "g1f3", "b8c6"] {
            state.game.play_uci(mv).unwrap();
        }
        app.live = Some(state);
        app.route = Route::LiveGame;
        let ctx = egui::Context::default();
        let mut t = 1.0;
        run(
            &ctx,
            &mut app,
            RawInput {
                time: Some(t),
                events: vec![key_event(Key::ArrowLeft, Modifiers::NONE)],
                ..Default::default()
            },
        );
        let live = app.live.as_ref().unwrap();
        assert_eq!(live.game.ply(), 4, "browsing never edits the game");
        assert_eq!(live.browse_ply, Some(3));

        // Hold Left: the own timed repeat steps further back without new
        // press events.
        for _ in 0..40 {
            t += 1.0 / 60.0;
            run(
                &ctx,
                &mut app,
                RawInput {
                    time: Some(t),
                    ..Default::default()
                },
            );
        }
        let live = app.live.as_ref().unwrap();
        assert_eq!(live.game.ply(), 4);
        assert_eq!(live.browse_ply, Some(0), "held Left reached the start");

        // End snaps back to the live position.
        run(
            &ctx,
            &mut app,
            RawInput {
                time: Some(t + 0.1),
                events: vec![key_event(Key::End, Modifiers::NONE)],
                ..Default::default()
            },
        );
        let live = app.live.as_ref().unwrap();
        assert_eq!(live.browse_ply, None);
        assert_eq!(live.game.ply(), 4);
    }

    #[test]
    fn ctrl_digits_and_f_flip_follow_the_shared_table() {
        let mut app = test_app();
        let mut screen = ReviewScreen::default();
        screen.free.tree = AnalysisTree::from_fen(&Game::new().fen()).unwrap();
        screen.tab = 1;
        app.review = Some(screen);
        app.route = Route::GameReview;
        let ctx = egui::Context::default();
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::Num3, ctrl())],
                ..Default::default()
            },
        );
        assert_eq!(app.route, Route::SIDEBAR[2]);
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::Num5, ctrl())],
                ..Default::default()
            },
        );
        assert_eq!(app.route, Route::SIDEBAR[4]);
    }

    #[test]
    fn screen_shortcut_handlers_route_home_learn_creator_catalog_and_vision() {
        let ctx = egui::Context::default();

        // Home: G starts a game, S opens Accounts & Import.
        let mut app = test_app();
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::G, Modifiers::NONE)],
                ..Default::default()
            },
        );
        assert_eq!(app.route, Route::LiveGame);
        app.route = Route::Home;
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::S, Modifiers::NONE)],
                ..Default::default()
            },
        );
        assert_eq!(app.route, Route::Accounts);

        // Learn: P opens the Pathway Map.
        app.route = Route::LearnHome;
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::P, Modifiers::NONE)],
                ..Default::default()
            },
        );
        assert_eq!(app.route, Route::PathwayMap);

        // Course Creator: V validates the current draft.
        app.route = Route::CourseCreator;
        app.creator = Some(crate::ui::screens::creator::CreatorUi::default());
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::V, Modifiers::NONE)],
                ..Default::default()
            },
        );
        assert!(
            app.creator
                .as_ref()
                .and_then(|c| c.status.as_deref())
                .is_some()
        );

        // Game Catalog: C clears active filters.
        app.creator = None;
        app.route = Route::GameCatalog;
        app.catalog_ui.search = "sicilian".into();
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::C, Modifiers::NONE)],
                ..Default::default()
            },
        );
        assert!(app.catalog_ui.search.is_empty());

        // Training: Alt+2 selects Endgames, Alt+3 selects Vision; Space starts
        // a Vision round.
        app.route = Route::Training;
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::Num2, Modifiers::ALT)],
                ..Default::default()
            },
        );
        assert_eq!(training::active_tab(&app), 1);
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::Num3, Modifiers::ALT)],
                ..Default::default()
            },
        );
        assert_eq!(training::active_tab(&app), 2);
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::Space, Modifiers::NONE)],
                ..Default::default()
            },
        );
        assert!(app.vision_ui.is_active());
    }

    #[test]
    fn free_board_accepts_a_typed_move_for_mouse_free_review() {
        let mut free = crate::ui::screens::game_review::FreeBoard::default();
        let game = Game::new();
        free.typed_move = "e4".into();
        assert!(free.submit_typed(&game, "e4"));
        assert_eq!(free.tree.ply(), 1);
        assert!(free.typed_move.is_empty());
        assert!(!free.submit_typed(&game, "not-a-move"));
        assert!(
            free.error
                .as_deref()
                .is_some_and(|e| e.contains("Could not read"))
        );
    }

    #[test]
    fn a_focused_text_field_owns_the_keyboard() {
        let mut app = test_app();
        let mut screen = ReviewScreen::default();
        screen.free.tree = AnalysisTree::from_fen(&Game::new().fen()).unwrap();
        screen.free.flip = false;
        screen.tab = 1;
        app.review = Some(screen);
        app.route = Route::GameReview;
        let ctx = egui::Context::default();
        let mut text = String::from("typing");
        // First pass gives the TextEdit focus and stores its edit state.
        let output = ctx.run_ui(RawInput::default(), |ui| {
            let response = ui.text_edit_singleline(&mut text);
            response.request_focus();
        });
        output.drop_without_applying_deltas();
        let output = ctx.run_ui(
            RawInput {
                events: vec![
                    key_event(Key::F, Modifiers::NONE),
                    key_event(Key::N, Modifiers::NONE),
                ],
                ..Default::default()
            },
            |ui| {
                ui.text_edit_singleline(&mut text);
                let ctx = ui.ctx().clone();
                assert!(ctx.text_edit_focused(), "test must focus a text field");
                handle(&mut app, &ctx);
            },
        );
        output.drop_without_applying_deltas();
        assert_eq!(app.route, Route::GameReview, "N must not open setup");
        assert!(app.setup.is_none());
        let screen = app.review.as_ref().unwrap();
        assert!(!screen.free.flip, "F must not flip the board");
    }

    #[test]
    fn question_mark_toggles_the_sheet_and_escape_closes_it_first() {
        let mut app = test_app();
        let ctx = egui::Context::default();
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::Questionmark, Modifiers::SHIFT)],
                ..Default::default()
            },
        );
        assert!(app.show_shortcuts);
        run(
            &ctx,
            &mut app,
            RawInput {
                events: vec![key_event(Key::Escape, Modifiers::NONE)],
                ..Default::default()
            },
        );
        assert!(!app.show_shortcuts);
    }
}
