//! Scripted adversarial scenarios (Step 1–7 audit, item 5).
//!
//! These live inside the binary crate (mounted from `src/main.rs` under
//! `cfg(test)`) because the app has no library target. Each test drives the
//! real production paths (the live game engine-event handler, the review
//! pipeline, the queue runner, the sync driver and the engine worker), with
//! hostile inputs: crashes, truncated streams, stale ids, illegal premoves,
//! mate scores, rate limits, profile mix-ups and a ten-thousand-game stream.

use std::io::{BufRead, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use shakmaty::{Color, Square};

use crate::app::App;
use crate::app::test_support::test_app;
use crate::data::library::InsertOutcome;
use crate::data::{Db, ReviewInput, ReviewMoveInput};
use crate::engine::{
    AnalyzeRequest, EngineBinary, EngineEvent, EngineInfo, EngineManager, EngineMode,
    EngineOptions, EngineRole, Score, SearchInfo, parse_bestmove,
};
use crate::import::http::testing::FakeTransport;
use crate::import::http::{HttpResponse, RetryPolicy, Transport, get_with_retry};
use crate::import::lichess::StreamFormat;
use crate::import::sync::{AccountTarget, SyncConfig, sync_account};
use crate::import::{Cancel, ImportError, ImportedGame, Platform, SyncProgress, TimeClass};
use crate::review::pipeline::{ReviewConfig, ReviewRun, RunState};
use crate::review::queue::{QueueAction, QueueRunner, fake_info};
use crate::ui::screens::game_review::ReviewView;
use crate::ui::screens::live_game::{LiveGameState, test_support as live};

// ---------------------------------------------------------------------------
// Shared fixtures
// ---------------------------------------------------------------------------

fn stockfish_info() -> EngineInfo {
    EngineInfo {
        name: "Stockfish 19".into(),
        author: "the Stockfish developers".into(),
        options: Vec::new(),
        path: PathBuf::from("/engine"),
        bundled: true,
    }
}

fn queue_engine_info() -> EngineInfo {
    EngineInfo {
        name: "Stockfish".into(),
        author: "The Stockfish developers".into(),
        options: Vec::new(),
        path: PathBuf::from("/nonexistent/stockfish"),
        bundled: false,
    }
}

fn live_app() -> App {
    let mut app = test_app();
    app.live = Some(LiveGameState::new());
    app
}

fn opponent_reply(app: &mut App, id: u64, uci: &str) {
    if let Some(state) = app.live.as_mut() {
        live::set_opponent_request(state, Some(id));
    }
    app.live_events.push(EngineEvent::BestMove {
        role: EngineRole::Opponent,
        id,
        mv: uci.into(),
        ponder: None,
    });
    live::handle_engine_events(app);
}

fn imported_game(url: &str, pgn: &str) -> ImportedGame {
    ImportedGame {
        external_id: url.rsplit('/').next().unwrap_or("1").into(),
        url: url.into(),
        white: "Me".into(),
        black: "Them".into(),
        white_elo: Some(1500),
        black_elo: Some(1500),
        result: "1-0".into(),
        time_control: Some("600".into()),
        eco: None,
        opening: None,
        played_at: Some(1_700_000_000),
        rated: true,
        time_class: Some(TimeClass::Rapid),
        variant: None,
        pgn: pgn.into(),
        player: Some(Color::White),
    }
}

const TEST_PGN: &str = "[Event \"Test\"]\n[White \"Me\"]\n[Black \"Them\"]\n[Result \"1-0\"]\n\
                        [TimeControl \"600\"]\n\n1. e4 e5 1-0";

fn chesscom_game(url: &str) -> String {
    serde_json::json!({
        "url": url,
        "pgn": "[Event \"Live Chess\"]\n[White \"Player\"]\n[Black \"Opponent\"]\n\
                [Result \"1-0\"]\n[ECO \"B10\"]\n[Opening \"Caro-Kann Defense\"]\n\
                [TimeControl \"600\"]\n\n1. e4 c6 2. d4 d5 1-0",
        "time_control": "600",
        "end_time": 1_709_366_400i64,
        "rated": true,
        "time_class": "rapid",
        "rules": "chess",
        "uuid": url,
        "white": {"username": "Player", "rating": 1800, "result": "win"},
        "black": {"username": "Opponent", "rating": 1750, "result": "checkmated"}
    })
    .to_string()
}

fn lichess_line(id: &str) -> String {
    serde_json::json!({
        "id": id,
        "rated": true,
        "variant": "standard",
        "speed": "blitz",
        "createdAt": 1_709_366_400_000i64,
        "lastMoveAt": 1_709_366_500_000i64,
        "players": {
            "white": {"user": {"name": "Player"}, "rating": 2100},
            "black": {"user": {"name": "Opponent"}, "rating": 2050}
        },
        "winner": "white",
        "opening": {"eco": "B10", "name": "Caro-Kann Defense"},
        "pgn": "[Event \"Rated Blitz game\"]\n[Site \"https://lichess.org/ID\"]\n\
                [White \"Player\"]\n[Black \"Opponent\"]\n[Result \"1-0\"]\n\n1. e4 c6 1-0"
    })
    .to_string()
    .replace("ID", id)
}

fn account_target(account_id: i64, platform: Platform) -> AccountTarget {
    AccountTarget {
        account_id,
        platform,
        username: "Player".into(),
        since: None,
    }
}

fn coach_answer(id: u64, uci: &str, depth: u32) -> Vec<EngineEvent> {
    let mut events = Vec::new();
    for (slot, line) in [(1, uci), (2, "e7e5"), (3, "e2e4")] {
        let mut info = fake_info(20, line, depth);
        info.multipv = slot;
        events.push(EngineEvent::Info {
            role: EngineRole::Coach,
            id,
            info,
        });
    }
    events.push(EngineEvent::BestMove {
        role: EngineRole::Coach,
        id,
        mv: uci.into(),
        ponder: None,
    });
    events
}

/// Replays a scripted review pass. Mirrors the pipeline's own test driver so
/// the adversarial tests exercise the same state machine.
fn drive_review(run: &mut ReviewRun, scores: &[Score], depth: u32) {
    let mut next_id = 1u64;
    for score in scores {
        let id = next_id;
        next_id += 1;
        run.began(id);
        for slot in 0..run.config.multipv {
            let mut info = SearchInfo {
                depth,
                multipv: slot + 1,
                score: Some(*score),
                pv: vec![if slot == 0 {
                    "e2e4".into()
                } else {
                    "d2d4".into()
                }],
                ..SearchInfo::default()
            };
            if slot > 0 {
                info.pv = vec!["d2d4".into()];
            }
            run.feed(id, &info);
        }
        assert!(run.finished(id), "search finished");
        while let Some(request) = run.next_request() {
            if request.searchmoves.is_empty() {
                break;
            }
            let extra = next_id;
            next_id += 1;
            run.began(extra);
            let mut info = SearchInfo {
                depth,
                multipv: 1,
                score: Some(*score),
                pv: request.searchmoves.clone(),
                ..SearchInfo::default()
            };
            info.pv = request.searchmoves.clone();
            run.feed(extra, &info);
            assert!(run.finished(extra), "extra search finished");
        }
    }
}

// ---------------------------------------------------------------------------
// 1. A premove must survive the opponent's reply
// ---------------------------------------------------------------------------

#[test]
fn premove_survives_the_opponents_reply_and_runs_on_the_players_turn() {
    let mut app = live_app();
    live::play_player_move(&mut app, Square::E2, Square::E4);
    assert_eq!(app.live.as_ref().unwrap().game.ply(), 1);

    {
        let state = app.live.as_mut().unwrap();
        live::set_premove(state, Some((Square::D2, Square::D4)));
    }
    opponent_reply(&mut app, 42, "e7e5");

    let state = app.live.as_ref().unwrap();
    assert_eq!(state.game.ply(), 2);
    assert_eq!(
        live::premove(state),
        Some((Square::D2, Square::D4)),
        "the opponent's move must not consume the player's queued premove"
    );
    assert!(state.error.is_none(), "{:?}", state.error);

    live::resolve_premove(&mut app);
    let state = app.live.as_ref().unwrap();
    assert_eq!(state.game.ply(), 3, "the premove runs once it is legal");
    assert_eq!(state.game.last_entry().unwrap().uci, "d2d4");
    assert_eq!(live::premove(state), None);
}

// ---------------------------------------------------------------------------
// 2. Discarded premoves, takeback guards, and premove clearing
// ---------------------------------------------------------------------------

#[test]
fn premove_lifecycle_discards_with_feedback_and_takeback_clears_it() {
    let mut app = live_app();

    // No moves yet: takeback explains itself instead of panicking.
    {
        let state = app.live.as_mut().unwrap();
        let err = live::takeback(state).unwrap_err();
        assert!(err.contains("no move to take back"), "{err}");
    }

    live::play_player_move(&mut app, Square::E2, Square::E4);
    {
        let state = app.live.as_mut().unwrap();
        live::set_premove(state, Some((Square::D2, Square::D4)));
        let err = live::takeback(state).unwrap_err();
        assert!(err.contains("wait for the opponent"), "{err}");
        assert_eq!(
            live::premove(state),
            Some((Square::D2, Square::D4)),
            "a refused takeback leaves the queued premove alone"
        );
    }
    opponent_reply(&mut app, 43, "e7e5");
    assert_eq!(
        live::premove(app.live.as_ref().unwrap()),
        Some((Square::D2, Square::D4))
    );

    // An illegal premove is dropped with a visible explanation, not silently.
    live::set_premove(app.live.as_mut().unwrap(), Some((Square::A1, Square::A8)));
    let toasts_before = app.toasts.len();
    live::resolve_premove(&mut app);
    {
        let state = app.live.as_ref().unwrap();
        assert_eq!(live::premove(state), None);
        assert_eq!(state.game.ply(), 2, "the illegal premove did not move");
    }
    let toast = app
        .toasts
        .get(toasts_before)
        .map(|(msg, _, _)| msg.as_str())
        .unwrap_or("<no toast>");
    assert!(
        toast.contains("Premove discarded"),
        "a discarded premove must be reported, got {toast:?}"
    );

    // Play two more plies, queue a premove, then take back both moves.
    live::play_player_move(&mut app, Square::D2, Square::D4);
    {
        let state = app.live.as_mut().unwrap();
        live::set_premove(state, Some((Square::G1, Square::F3)));
    }
    opponent_reply(&mut app, 44, "d7d5");
    {
        let state = app.live.as_mut().unwrap();
        assert_eq!(
            live::premove(state),
            Some((Square::G1, Square::F3)),
            "premove still waiting after the second opponent move"
        );
        live::takeback(state).expect("two plies can be taken back");
    }
    let state = app.live.as_ref().unwrap();
    assert_eq!(state.game.ply(), 2);
    assert_eq!(
        live::premove(state),
        None,
        "takeback clears any queued premove"
    );
    assert_eq!(live::marks_count(state), 2);
    assert!(state.game.turn() == Color::White);
}

// ---------------------------------------------------------------------------
// 3. Stale engine events after reset, and repeated resets
// ---------------------------------------------------------------------------

#[test]
fn stale_engine_events_after_reset_are_ignored_and_repeated_resets_stay_clean() {
    let mut app = live_app();
    live::play_player_move(&mut app, Square::E2, Square::E4);
    live::set_opponent_request(app.live.as_mut().unwrap(), Some(7));
    live::set_premove(app.live.as_mut().unwrap(), Some((Square::D2, Square::D4)));

    for _ in 0..50 {
        live::reset_game(&mut app);
        let state = app.live.as_ref().unwrap();
        assert_eq!(state.game.ply(), 0);
        assert_eq!(live::marks_count(state), 1);
        assert_eq!(live::opponent_request(state), None);
        assert!(!live::pending_go(state));
        assert!(state.error.is_none());
        assert_eq!(live::premove(state), None);
    }

    // A bestmove from before the reset has no live request to match.
    app.live_events.push(EngineEvent::BestMove {
        role: EngineRole::Opponent,
        id: 7,
        mv: "e7e5".into(),
        ponder: None,
    });
    live::handle_engine_events(&mut app);
    {
        let state = app.live.as_ref().unwrap();
        assert_eq!(state.game.ply(), 0, "stale bestmove must not move");
        assert!(state.error.is_none());
        assert_eq!(live::failures(state), 0);
    }

    // A bestmove for the wrong id while a request is live is ignored too.
    live::play_player_move(&mut app, Square::E2, Square::E4);
    live::set_opponent_request(app.live.as_mut().unwrap(), Some(8));
    app.live_events.push(EngineEvent::BestMove {
        role: EngineRole::Opponent,
        id: 9,
        mv: "e7e5".into(),
        ponder: None,
    });
    live::handle_engine_events(&mut app);
    let state = app.live.as_ref().unwrap();
    assert_eq!(state.game.ply(), 1);
    assert_eq!(live::opponent_request(state), Some(8));
    assert_eq!(live::failures(state), 0);
}

// ---------------------------------------------------------------------------
// 4. Killing Stockfish mid-search: crash detection, recovery, next search
// ---------------------------------------------------------------------------

#[test]
fn a_killed_engine_is_detected_recovered_and_serves_the_next_search() {
    let Some(binary) = crate::engine::discover() else {
        eprintln!("no Stockfish binary found; skipping the crash-recovery test");
        return;
    };
    // Copy the binary to a unique path so the child we kill is unambiguously
    // ours even if another test spawns the system Stockfish in parallel.
    let unique = std::env::temp_dir().join(format!(
        "chesstle-adversarial-engine-{}",
        std::process::id()
    ));
    std::fs::copy(&binary.path, &unique).expect("copy Stockfish binary");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&unique).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&unique, perms).unwrap();
    }
    let binary = EngineBinary {
        path: unique.clone(),
        bundled: false,
    };

    let mut manager = EngineManager::start(
        Some(binary),
        EngineMode::Single,
        EngineOptions::coach(16, 1),
    );

    let wait_for = |manager: &mut EngineManager, deadline: Instant, what: &str| -> bool {
        while Instant::now() < deadline {
            for event in manager.poll() {
                match (&event, what) {
                    (EngineEvent::Ready { .. }, "ready") => return true,
                    (EngineEvent::Recovered { .. }, "recovered") => return true,
                    (EngineEvent::BestMove { .. }, "bestmove") => return true,
                    (EngineEvent::Crashed { .. }, "crashed") => return true,
                    (EngineEvent::Failed { message, .. }, _) => {
                        panic!("engine failed: {message}");
                    }
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    };

    assert!(
        wait_for(
            &mut manager,
            Instant::now() + Duration::from_secs(20),
            "ready"
        ),
        "engine handshake did not finish"
    );

    let request = {
        let mut req = AnalyzeRequest::new(
            0,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        );
        req.movetime_ms = Some(10_000);
        req
    };
    let first = manager
        .analyze(EngineRole::Coach, request)
        .expect("engine accepts work");

    // Wait until the search is genuinely running before killing the process.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut child = None;
    while Instant::now() < deadline && child.is_none() {
        for event in manager.poll() {
            if matches!(event, EngineEvent::Info { .. }) {}
        }
        if let Ok(mut sys) = sysinfo::System::new_all() {
            sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            if let Some(process) = sys
                .processes()
                .values()
                .find(|p| p.exe().is_some_and(|exe| exe == unique.as_path()))
            {
                child = Some(process.pid());
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let pid = child.expect("Stockfish child process must be running");
    assert!(
        sysinfo::System::new_all()
            .map(|mut sys| {
                sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
                sys.process(sysinfo::Pid::from_u32(pid.as_u32()))
                    .is_some_and(|p| p.kill())
            })
            .unwrap_or(false),
        "could not kill the Stockfish child"
    );

    assert!(
        wait_for(
            &mut manager,
            Instant::now() + Duration::from_secs(10),
            "crashed"
        ),
        "worker did not report the killed process"
    );
    assert!(
        wait_for(
            &mut manager,
            Instant::now() + Duration::from_secs(20),
            "recovered"
        ),
        "worker did not recover after the crash"
    );

    let second_request = {
        let mut req = AnalyzeRequest::new(
            0,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        );
        req.depth = Some(8);
        req
    };
    let second = manager
        .analyze(EngineRole::Coach, second_request)
        .expect("recovered engine accepts work");
    assert_ne!(first, second);
    let mut got_reply = false;
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline && !got_reply {
        for event in manager.poll() {
            if let EngineEvent::BestMove { id, mv, .. } = event
                && id == second
            {
                assert!(!mv.is_empty());
                got_reply = true;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(got_reply, "the recovered engine must serve the next search");

    // Shutdown must leave no surviving child on that unique binary path.
    manager.shutdown();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let mut alive = false;
        if let Ok(mut sys) = sysinfo::System::new_all() {
            sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            alive = sys
                .processes()
                .values()
                .any(|p| p.exe().is_some_and(|exe| exe == unique.as_path()));
        }
        if !alive {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_file(&unique);
}

// ---------------------------------------------------------------------------
// 5. UCI ordering: ucinewgame + isready must be acknowledged before position/go
// ---------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn new_game_followed_immediately_by_analyze_waits_for_readyok() {
    use std::os::unix::fs::PermissionsExt;

    let base = std::env::temp_dir().join(format!(
        "chesstle-adversarial-uci-order-{}",
        std::process::id()
    ));
    let script = base.with_extension("sh");
    let log = base.with_extension("log");
    let flag = base.with_extension("flag");
    let _ = std::fs::remove_file(&log);
    let _ = std::fs::remove_file(&flag);

    let body = format!(
        "#!/bin/sh\n\
         log='{log}'\n\
         flag='{flag}'\n\
         while IFS= read -r line; do\n\
           case \"$line\" in\n\
             uci) printf 'id name FakeFish\\nid author adversarial\\nuciok\\n' ;;\n\
             isready)\n\
               printf 'ISREADY\\n' >> \"$log\"\n\
               if [ -f \"$flag\" ]; then\n\
                 ( sleep 0.25; printf 'READYOK\\n' >> \"$log\"; printf 'readyok\\n' ) &\n\
               else\n\
                 printf 'READYOK\\n' >> \"$log\"\n\
                 printf 'readyok\\n'\n\
               fi ;;\n\
             ucinewgame) printf 'UCINEWGAME\\n' >> \"$log\" ;;\n\
             position*) printf 'POSITION\\n' >> \"$log\" ;;\n\
             go*) printf 'GO\\n' >> \"$log\"; printf 'info depth 1 multipv 1 score cp 10 pv e2e4\\n'; printf 'bestmove e2e4\\n' ;;\n\
             quit) exit 0 ;;\n\
           esac\n\
         done\n",
        log = log.display(),
        flag = flag.display()
    );
    std::fs::write(&script, body).expect("write fake engine");
    let mut perms = std::fs::metadata(&script).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&script, perms).unwrap();

    let mut manager = EngineManager::start(
        Some(EngineBinary {
            path: script.clone(),
            bundled: false,
        }),
        EngineMode::Single,
        EngineOptions::coach(16, 1),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut ready = false;
    while Instant::now() < deadline && !ready {
        for event in manager.poll() {
            if matches!(event, EngineEvent::Ready { .. }) {
                ready = true;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(ready, "fake engine handshake did not finish");

    // Only now does readyok become slow, so the handshake itself is unaffected.
    std::fs::write(&flag, "1").unwrap();
    manager.new_game(EngineRole::Coach);
    let id = manager
        .analyze(
            EngineRole::Coach,
            AnalyzeRequest::new(
                0,
                "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            ),
        )
        .expect("enqueue search");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut replied = false;
    while Instant::now() < deadline && !replied {
        for event in manager.poll() {
            if let EngineEvent::BestMove { id: got, .. } = event
                && got == id
            {
                replied = true;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(replied, "fake engine did not answer the search");

    let text = std::fs::read_to_string(&log).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let new_game_at = lines
        .iter()
        .position(|l| *l == "UCINEWGAME")
        .unwrap_or_else(|| panic!("ucinewgame was never sent; log={lines:?}"));
    let readyok_at = lines
        .iter()
        .rposition(|l| *l == "READYOK")
        .unwrap_or_else(|| panic!("readyok was never logged; log={lines:?}"));
    let position_at = lines
        .iter()
        .rposition(|l| *l == "POSITION")
        .unwrap_or_else(|| panic!("position was never sent; log={lines:?}"));
    let go_at = lines
        .iter()
        .rposition(|l| *l == "GO")
        .unwrap_or_else(|| panic!("go was never sent; log={lines:?}"));
    assert!(
        new_game_at < readyok_at,
        "ucinewgame must be acknowledged; log={lines:?}"
    );
    assert!(
        readyok_at < position_at,
        "position must wait for readyok after ucinewgame; log={lines:?}"
    );
    assert!(
        readyok_at < go_at,
        "go must wait for readyok after ucinewgame; log={lines:?}"
    );

    manager.shutdown();
    let _ = std::fs::remove_file(&script);
    let _ = std::fs::remove_file(&log);
    let _ = std::fs::remove_file(&flag);
}

// ---------------------------------------------------------------------------
// 6. bestmove (none) / 0000 must not look like an unusable engine move
// ---------------------------------------------------------------------------

#[test]
fn bestmove_none_is_not_an_unusable_move() {
    assert_eq!(
        parse_bestmove("bestmove (none)"),
        Some(("(none)".to_string(), None))
    );
    assert_eq!(
        parse_bestmove("bestmove 0000 ponder e2e4"),
        Some(("0000".to_string(), Some("e2e4".to_string())))
    );
    for marker in ["(none)", "0000"] {
        let mut app = live_app();
        live::play_player_move(&mut app, Square::E2, Square::E4);
        {
            let state = app.live.as_mut().unwrap();
            live::set_opponent_request(state, Some(9));
        }
        app.live_events.push(EngineEvent::BestMove {
            role: EngineRole::Opponent,
            id: 9,
            mv: marker.into(),
            ponder: None,
        });
        live::handle_engine_events(&mut app);
        let state = app.live.as_ref().unwrap();
        assert_eq!(state.game.ply(), 1, "{marker} must not move anything");
        assert_eq!(
            live::failures(state),
            0,
            "{marker} is the engine saying it has no move, not a broken move"
        );
        assert_eq!(live::opponent_request(state), None);
        let err = state.error.as_deref().unwrap_or("");
        assert!(
            !err.contains("unusable") && !err.contains("rejected"),
            "{marker} produced a hostile error: {err}"
        );
    }
}

// ---------------------------------------------------------------------------
// 7. Illegal engine moves fail cleanly and the failure cap is reported
// ---------------------------------------------------------------------------

#[test]
fn illegal_engine_moves_do_not_corrupt_the_game_and_the_cap_is_reported() {
    let mut app = live_app();
    live::play_player_move(&mut app, Square::E2, Square::E4);
    for (step, id) in [101u64, 102, 103].into_iter().enumerate() {
        live::set_opponent_request(app.live.as_mut().unwrap(), Some(id));
        app.live_events.push(EngineEvent::BestMove {
            role: EngineRole::Opponent,
            id,
            mv: "e2e5".into(),
            ponder: None,
        });
        live::handle_engine_events(&mut app);
        let state = app.live.as_ref().unwrap();
        assert_eq!(state.game.ply(), 1, "an illegal move never lands");
        assert_eq!(live::opponent_request(state), None);
        assert_eq!(live::failures(state) as usize, step + 1);
    }
    let state = app.live.as_ref().unwrap();
    let err = state.error.as_deref().unwrap_or("");
    assert!(
        err.contains("three unusable moves"),
        "the failure cap must explain itself, got {err:?}"
    );
}

// ---------------------------------------------------------------------------
// 8. Mate scores are exact 100% / 0%, score text is sane, stalemate settles
// ---------------------------------------------------------------------------

#[test]
fn mate_scores_convert_to_exact_one_and_zero_and_stalemate_is_settled_by_rules() {
    let pgn = "[White \"Player\"]\n[Black \"Opponent\"]\n[Result \"0-1\"]\n\n\
               1. f3 e5 2. g4 Qh4# 0-1";
    let mut run = ReviewRun::from_pgn(9, pgn, ReviewConfig::default()).unwrap();
    run.attach_engine(stockfish_info());
    drive_review(
        &mut run,
        &[Score::Cp(15), Score::Cp(20), Score::Cp(10), Score::Cp(25)],
        17,
    );
    assert_eq!(run.next, 4, "the mate position was not searched");
    assert!(run.settle_decided());
    let outcome = run.outcome.as_ref().expect("graded");
    let mated = &outcome.moves[3];
    assert_eq!(mated.san, "Qh4#");
    assert!(
        mated.win_loss.abs() < 1e-12,
        "a mating move costs exactly nothing, got {}",
        mated.win_loss
    );
    let view = ReviewView::from_outcome(outcome);
    let last = *view.series.last().expect("eval series has a value");
    assert!(
        last.abs() < 1e-6,
        "the mated position must be 0% White, got {last}"
    );

    // Evaluation bar shares use the same expectation, and mate must hit 0/1.
    assert!(
        (live::white_eval_share(Score::Mate(1), Color::White) - 1.0).abs() < 1e-6,
        "mate for White must be 100% White"
    );
    assert!(live::white_eval_share(Score::Mate(1), Color::Black).abs() < 1e-6);
    assert!(live::white_eval_share(Score::Mate(0), Color::White).abs() < 1e-6);
    assert!((live::white_eval_share(Score::Mate(0), Color::Black) - 1.0).abs() < 1e-6);
    assert_eq!(live::score_text(Score::Mate(0), Color::White), "#");
    assert_eq!(live::score_text(Score::Mate(0), Color::Black), "#");
    assert_eq!(live::score_text(Score::Mate(2), Color::White), "M2");
    assert_eq!(live::score_text(Score::Mate(2), Color::Black), "-M2");

    // Stalemate: the last position has no legal move and must settle from
    // the rules without ever asking the engine for it.
    let stale_pgn = "[White \"Player\"]\n[Black \"Opponent\"]\n[Result \"1/2-1/2\"]\n\
                     [SetUp \"1\"]\n[FEN \"7k/8/4Q1K1/8/8/8/8/8 w - - 0 1\"]\n\n\
                     1. Qf7 1/2-1/2";
    let mut stale = ReviewRun::from_pgn(10, stale_pgn, ReviewConfig::default()).unwrap();
    assert_eq!(stale.positions(), 2);
    stale.attach_engine(stockfish_info());
    stale
        .next_request()
        .expect("the first position is searched");
    stale.began(77);
    let mut info = SearchInfo {
        depth: 18,
        multipv: 1,
        score: Some(Score::Cp(0)),
        pv: vec!["e6f7".into()],
        ..SearchInfo::default()
    };
    info.pv = vec!["e6f7".into()];
    stale.feed(77, &info);
    assert!(stale.finished(77));
    assert_eq!(stale.next, 1, "the stalemate position is not searched");
    assert!(stale.settle_decided());
    assert_eq!(stale.state, RunState::Done);
    assert_eq!(stale.next, 2);
    assert!(stale.next_request().is_none());
    let stale_out = stale.outcome.as_ref().expect("graded");
    assert!(
        stale_out.moves[0].win_loss.abs() < 1e-12,
        "stalemating move draws exactly, got {}",
        stale_out.moves[0].win_loss
    );
}

// ---------------------------------------------------------------------------
// 9. A Lichess stream cut mid-way keeps stored games and reports failure
// ---------------------------------------------------------------------------

struct GeneratedStream {
    total: usize,
    next: usize,
    generated: usize,
    fail_after_games: Option<usize>,
    buf: Vec<u8>,
    pos: usize,
    padding: usize,
}

impl GeneratedStream {
    fn new(total: usize, fail_after_games: Option<usize>, padding: usize) -> Self {
        Self {
            total,
            next: 0,
            generated: 0,
            fail_after_games,
            buf: Vec::new(),
            pos: 0,
            padding,
        }
    }

    fn line_for(idx: usize, padding: usize) -> Vec<u8> {
        let id = format!("g{idx:07}");
        let mut line = lichess_line(&id);
        if padding > 0 {
            // Pad inside the JSON string to make whole-body buffering visible
            // to the memory assertion without changing what is imported.
            let spaces = " ".repeat(padding);
            let needle = "\"pgn\":\"";
            if let Some(at) = line.find(needle) {
                let insert = at + needle.len();
                line.insert_str(insert, &spaces);
            }
        }
        line.push('\n');
        line.into_bytes()
    }
}

impl Read for GeneratedStream {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let available = self.fill_buf()?;
        if available.is_empty() {
            return Ok(0);
        }
        let n = available.len().min(out.len());
        out[..n].copy_from_slice(&available[..n]);
        self.consume(n);
        Ok(n)
    }
}

impl BufRead for GeneratedStream {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        if self.pos >= self.buf.len() {
            if let Some(limit) = self.fail_after_games
                && self.generated >= limit
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionReset,
                    "simulated stream cut",
                ));
            }
            if self.next >= self.total {
                self.buf.clear();
                self.pos = 0;
                return Ok(&[]);
            }
            let idx = self.next;
            self.next += 1;
            self.generated += 1;
            self.buf = Self::line_for(idx, self.padding);
            self.pos = 0;
        }
        Ok(&self.buf[self.pos..])
    }

    fn consume(&mut self, amt: usize) {
        self.pos = (self.pos + amt).min(self.buf.len());
    }
}

struct StreamTransport {
    total: usize,
    fail_after: Option<usize>,
    padding: usize,
}

impl Transport for StreamTransport {
    fn get(&self, _url: &str, _headers: &[(&str, String)]) -> Result<HttpResponse, ImportError> {
        Ok(HttpResponse {
            status: 200,
            retry_after: None,
            body: Box::new(GeneratedStream::new(
                self.total,
                self.fail_after,
                self.padding,
            )),
        })
    }
}

#[test]
fn lichess_stream_cut_midway_keeps_stored_games_and_marks_the_run_failed() {
    let db = Db::open_in_memory().unwrap();
    let profile = db.create_profile("Player", "").unwrap();
    let account = db
        .link_account(profile, Platform::Lichess, "Player")
        .unwrap();
    let transport = StreamTransport {
        total: 3,
        fail_after: Some(1),
        padding: 0,
    };
    let mut config = SyncConfig::new(account_target(account, Platform::Lichess));
    config.policy = RetryPolicy::instant();
    let err = sync_account(
        &db,
        profile,
        &config,
        &transport,
        &Cancel::new(),
        &mut |_| {},
    )
    .unwrap_err();
    assert!(
        matches!(err, ImportError::Network(_)),
        "a cut stream is a network failure, got {err:?}"
    );
    assert_eq!(
        db.account_game_count(account).unwrap(),
        1,
        "the game already read must be kept"
    );
    let run = &db.sync_runs(profile, 5).unwrap()[0];
    assert_eq!(run.status, "failed");
    assert!(run.error.is_some());
    assert!(
        !db.linked_accounts(profile).unwrap()[0].has_synced(),
        "a failed run must not advance the cursor"
    );

    // The next attempt re-reads the window and dedupes the game it already has.
    let retry_transport = StreamTransport {
        total: 3,
        fail_after: None,
        padding: 0,
    };
    let outcome = sync_account(
        &db,
        profile,
        &config,
        &retry_transport,
        &Cancel::new(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(outcome.added, 2);
    assert_eq!(outcome.duplicates, 1);
    assert_eq!(db.account_game_count(account).unwrap(), 3);
}

// ---------------------------------------------------------------------------
// 10. Cancelling mid-sync keeps stored games and does not advance the cursor
// ---------------------------------------------------------------------------

#[test]
fn cancelled_sync_keeps_stored_games_and_does_not_advance_the_cursor() {
    let db = Db::open_in_memory().unwrap();
    let profile = db.create_profile("Player", "").unwrap();
    let account = db
        .link_account(profile, Platform::Lichess, "Player")
        .unwrap();
    let transport = FakeTransport::new();
    transport.ok(format!(
        "{}\n{}\n",
        lichess_line("aaaaaaaa"),
        lichess_line("bbbbbbbb")
    ));
    let mut config = SyncConfig::new(account_target(account, Platform::Lichess));
    config.policy = RetryPolicy::instant();
    config.format = StreamFormat::NdJson;
    let cancel = Cancel::new();
    let cancel_cb = cancel.clone();
    let mut on_progress = |p: SyncProgress| {
        if p.added >= 1 {
            cancel_cb.cancel();
        }
    };
    let err =
        sync_account(&db, profile, &config, &transport, &cancel, &mut on_progress).unwrap_err();
    assert_eq!(err, ImportError::Cancelled);
    assert_eq!(
        db.account_game_count(account).unwrap(),
        1,
        "the game stored before the cancel stays"
    );
    let run = &db.sync_runs(profile, 5).unwrap()[0];
    assert_eq!(run.status, "cancelled");
    assert!(
        !db.linked_accounts(profile).unwrap()[0].has_synced(),
        "a cancelled run must not advance the cursor"
    );
}

// ---------------------------------------------------------------------------
// 11. 429 backoff is bounded by the policy and cancellable mid-wait
// ---------------------------------------------------------------------------

struct CountingRateLimit {
    calls: AtomicUsize,
    retry_after: Option<u64>,
}

impl Transport for CountingRateLimit {
    fn get(&self, _url: &str, _headers: &[(&str, String)]) -> Result<HttpResponse, ImportError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(HttpResponse {
            status: 429,
            retry_after: self.retry_after,
            body: Box::new(std::io::Cursor::new(Vec::new())),
        })
    }
}

#[test]
fn rate_limit_backoff_is_bounded_and_cancellable() {
    let transport = CountingRateLimit {
        calls: AtomicUsize::new(0),
        retry_after: Some(1),
    };
    let policy = RetryPolicy {
        attempts: 4,
        base: Duration::from_millis(20),
        max_wait: Duration::from_millis(45),
    };
    let started = Instant::now();
    let err = get_with_retry(
        &transport,
        "https://example.test/games",
        &[],
        &Cancel::new(),
        policy,
    )
    .unwrap_err();
    assert_eq!(err, ImportError::RateLimited);
    assert_eq!(transport.calls.load(Ordering::SeqCst), 4);
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(400),
        "backoff ignored max_wait: {elapsed:?}"
    );

    // Cancel during a long wait: return promptly, with no further request.
    let slow = CountingRateLimit {
        calls: AtomicUsize::new(0),
        retry_after: Some(30),
    };
    let cancel = Cancel::new();
    let canceller = cancel.clone();
    let thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(25));
        canceller.cancel();
    });
    let slow_policy = RetryPolicy {
        attempts: 4,
        base: Duration::from_millis(10),
        max_wait: Duration::from_secs(30),
    };
    let started = Instant::now();
    let err = get_with_retry(
        &slow,
        "https://example.test/games",
        &[],
        &cancel,
        slow_policy,
    )
    .unwrap_err();
    let _ = thread.join();
    assert_eq!(err, ImportError::Cancelled);
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "cancel took too long: {:?}",
        started.elapsed()
    );
    assert_eq!(slow.calls.load(Ordering::SeqCst), 1);
}

// ---------------------------------------------------------------------------
// 12. Chess.com truncated month is reported as failure, not "done"
// ---------------------------------------------------------------------------

#[test]
fn chesscom_truncated_month_is_not_marked_done_and_keeps_the_good_game() {
    let db = Db::open_in_memory().unwrap();
    let profile = db.create_profile("Player", "").unwrap();
    let account = db
        .link_account(profile, Platform::ChessCom, "Player")
        .unwrap();
    let transport = FakeTransport::new();
    transport.ok(r#"{"archives":["https://api.chess.com/pub/player/Player/games/2024/03"]}"#);
    let first = chesscom_game("https://www.chess.com/game/live/1");
    let truncated = format!(
        "{{\"games\":[{first},{{\"url\":\"https://www.chess.com/game/live/2\",\"pgn\":\"unterminated"
    );
    transport.ok(truncated);
    transport.ok(r#"{"chess_rapid":{"last":{"rating":1800}}}"#);
    let mut config = SyncConfig::new(account_target(account, Platform::ChessCom));
    config.policy = RetryPolicy::instant();

    let err = sync_account(
        &db,
        profile,
        &config,
        &transport,
        &Cancel::new(),
        &mut |_| {},
    )
    .unwrap_err();
    assert!(
        matches!(err, ImportError::Parse(_) | ImportError::Network(_)),
        "a truncated month is an error, got {err:?}"
    );
    assert_eq!(db.account_game_count(account).unwrap(), 1);
    assert!(
        db.game_pgn(profile, {
            db.conn()
                .query_row("SELECT id FROM games LIMIT 1", [], |r| r.get(0))
                .unwrap()
        })
        .unwrap()
        .is_some()
    );
    let run = &db.sync_runs(profile, 5).unwrap()[0];
    assert_eq!(run.status, "failed", "a truncated month must fail the run");
    assert!(run.error.is_some());
    assert!(
        !db.linked_accounts(profile).unwrap()[0].has_synced(),
        "a truncated month must not advance the sync cursor"
    );
}

// ---------------------------------------------------------------------------
// 13. One corrupt queued game fails its row, the batch keeps going
// ---------------------------------------------------------------------------

#[test]
fn a_corrupt_queued_game_fails_and_the_batch_still_reviews_the_next_one() {
    let mut db = Db::open_in_memory().unwrap();
    let profile = db.create_profile("Me", "").unwrap();
    let account = db.link_account(profile, Platform::Lichess, "Me").unwrap();
    let mut ids = Vec::new();
    for i in 0..2 {
        let url = format!("https://lichess.org/queue{i:04}");
        if let InsertOutcome::Added(id) = db
            .insert_imported_game(
                profile,
                account,
                Platform::Lichess,
                &imported_game(&url, TEST_PGN),
            )
            .unwrap()
        {
            ids.push(id);
        }
    }
    db.enqueue_games(profile, &ids).unwrap();
    db.conn()
        .execute(
            "UPDATE games SET pgn = '[White \"Me\"]\n\n1. e9 e5 *' WHERE id = ?1",
            rusqlite::params![ids[0]],
        )
        .unwrap();

    let engine = queue_engine_info();
    let mut runner = QueueRunner::new(false, 0);
    runner.start(&db, profile).unwrap();
    let mut action = runner.tick(&mut db, profile, Some(&engine), &[]);
    assert!(matches!(action, QueueAction::Analyze(_)), "{action:?}");
    assert_eq!(runner.current_game, Some(ids[1]));
    let err = runner.error.as_deref().unwrap_or("");
    assert!(
        err.contains("could not be replayed"),
        "the corrupt row must be explained: {err:?}"
    );
    assert_eq!(db.queue_failures(profile).unwrap().len(), 1);

    let mut search_id = 1u64;
    let mut searches = 0;
    while let QueueAction::Analyze(_) = action {
        runner.began(search_id);
        searches += 1;
        assert!(searches <= 10, "review did not converge");
        let events = coach_answer(search_id, "e2e4", 18);
        action = runner.tick(&mut db, profile, Some(&engine), &events);
        search_id += 1;
    }
    assert_eq!(searches, 3, "start position plus two plies");
    let counts = db.queue_counts(profile).unwrap();
    assert_eq!(counts.failed, 1);
    assert_eq!(counts.done, 1);
    let stored: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM reviews WHERE game_id = ?1 AND accuracy_white IS NOT NULL",
            rusqlite::params![ids[1]],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, 1, "the good game's review is stored");
}

// ---------------------------------------------------------------------------
// 14. Profiles cannot read each other's reviews, ratings, or history
// ---------------------------------------------------------------------------

#[test]
fn profiles_cannot_read_each_others_reviews_ratings_or_queue() {
    let mut db = Db::open_in_memory().unwrap();
    let profile_a = db.create_profile("Alice", "").unwrap();
    let profile_b = db.create_profile("Bob", "").unwrap();
    let account = db
        .link_account(profile_a, Platform::Lichess, "Alice")
        .unwrap();
    let game_id = match db
        .insert_imported_game(
            profile_a,
            account,
            Platform::Lichess,
            &imported_game("https://lichess.org/adversariala", TEST_PGN),
        )
        .unwrap()
    {
        InsertOutcome::Added(id) => id,
        other => panic!("expected a new game, got {other:?}"),
    };
    db.record_ratings(profile_a, account, &[("blitz".into(), 2100)])
        .unwrap();
    db.enqueue_games(profile_a, &[game_id]).unwrap();
    let review_id = db
        .save_review(
            profile_a,
            game_id,
            &ReviewInput {
                engine_name: "Stockfish",
                engine_version: "19",
                nnue: None,
                settings_hash: "adversarial-hash",
                accuracy_white: Some(90.0),
                accuracy_black: Some(80.0),
                depth: Some(18),
                thresholds: None,
                accuracy_config: None,
                moves: vec![ReviewMoveInput {
                    ply: 0,
                    san: "e4",
                    classification: "best",
                    cp_before: Some(20),
                    cp_after: Some(15),
                    win_loss: Some(0.0),
                    accuracy: Some(100.0),
                    best_move: Some("e2e4"),
                    comment: Some("ok"),
                    themes: None,
                    alternatives: None,
                }],
            },
        )
        .unwrap();

    // Profile A sees its own data.
    assert!(db.latest_review(profile_a, game_id).unwrap().is_some());
    assert!(
        db.reviewed_at(profile_a, game_id, "adversarial-hash")
            .unwrap()
    );
    assert_eq!(db.review_moves(profile_a, review_id).unwrap().len(), 1);
    assert_eq!(
        db.latest_ratings(profile_a, account).unwrap(),
        vec![("blitz".to_string(), 2100)]
    );
    assert_eq!(db.queue(profile_a).unwrap().len(), 1);

    // Profile B's queue is empty, and every review/rating getter must be
    // scoped so B cannot read A's rows by naming A's ids.
    assert!(db.queue(profile_b).unwrap().is_empty());
    assert!(
        db.latest_review(profile_b, game_id).unwrap().is_none(),
        "profile B read profile A's review by game id"
    );
    assert!(
        !db.reviewed_at(profile_b, game_id, "adversarial-hash")
            .unwrap(),
        "profile B saw profile A's reviewed marker"
    );
    assert!(
        db.review_moves(profile_b, review_id).unwrap().is_empty(),
        "profile B read profile A's review moves"
    );
    assert!(
        db.latest_ratings(profile_b, account).unwrap().is_empty(),
        "profile B read profile A's account ratings"
    );
    assert!(
        db.save_review(
            profile_b,
            game_id,
            &ReviewInput {
                engine_name: "Stockfish",
                engine_version: "19",
                nnue: None,
                settings_hash: "adversarial-hash",
                accuracy_white: None,
                accuracy_black: None,
                depth: None,
                thresholds: None,
                accuracy_config: None,
                moves: Vec::new(),
            }
        )
        .is_err(),
        "profile B cannot store a review on profile A's game"
    );
}

// ---------------------------------------------------------------------------
// 15. Ten thousand streamed games import with flat memory
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
fn process_rss_bytes() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096)
}

#[test]
fn ten_thousand_streamed_games_import_with_flat_memory() {
    // The import itself is run in a fresh child process: this test process has
    // already been through the engine tests, and the allocator keeps freed
    // pages from those, so a same-process RSS delta measures heap retention
    // rather than what the streamer holds. The budget and the workload are
    // identical in the child.
    const CHILD_ENV: &str = "CHESSTLE_ADV_10K_MEASURE";
    if std::env::var_os(CHILD_ENV).is_none() {
        let exe = std::env::current_exe().expect("locate the test binary");
        let output = std::process::Command::new(exe)
            .args([
                "adversarial::ten_thousand_streamed_games_import_with_flat_memory",
                "--exact",
                "--test-threads=1",
                "--nocapture",
            ])
            .env(CHILD_ENV, "1")
            .output()
            .expect("start the isolated import process");
        assert!(
            output.status.success(),
            "the isolated 10k import exceeded its memory budget:\n--- stdout ---\n{}\n--- stderr ---\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let base = std::env::temp_dir().join(format!(
        "chesstle-adversarial-10k-{}.sqlite",
        std::process::id()
    ));
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", base.display()));
    }
    let db = Db::open(&base).unwrap();
    let profile = db.create_profile("Player", "").unwrap();
    let account = db
        .link_account(profile, Platform::Lichess, "Player")
        .unwrap();
    let transport = StreamTransport {
        total: 10_000,
        fail_after: None,
        padding: 4_000,
    };
    let mut config = SyncConfig::new(account_target(account, Platform::Lichess));
    config.policy = RetryPolicy::instant();

    let before = process_rss_bytes();
    let outcome = sync_account(
        &db,
        profile,
        &config,
        &transport,
        &Cancel::new(),
        &mut |_| {},
    )
    .unwrap();
    let after = process_rss_bytes();
    assert_eq!(outcome.added, 10_000);
    assert_eq!(outcome.malformed, 0);
    assert_eq!(db.profile_game_count(profile).unwrap(), 10_000);
    assert_eq!(db.account_game_count(account).unwrap(), 10_000);
    if let (Some(before), Some(after)) = (before, after) {
        let growth = after.saturating_sub(before);
        assert!(
            growth < 24 * 1024 * 1024,
            "streaming should not hold the 40 MB body in memory; RSS grew by {} MB",
            growth / (1024 * 1024)
        );
    }

    drop(db);
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", base.display()));
    }
}

// ---------------------------------------------------------------------------
// 16. Step 11: puzzle packs, mistake puzzles and pathway regeneration
// ---------------------------------------------------------------------------

fn adv_step11_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("chesstle-adv-step11-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir.join(name)
}

fn write_pack_fixture(path: &std::path::Path, label: &str, rows: &[(&str, &str, &str, i64, &str)]) {
    let _ = std::fs::remove_file(path);
    let conn = rusqlite::Connection::open(path).expect("open pack fixture");
    conn.execute_batch(
        "CREATE TABLE puzzles (
            id TEXT PRIMARY KEY,
            fen TEXT NOT NULL,
            moves TEXT NOT NULL,
            rating INTEGER NOT NULL,
            themes TEXT NOT NULL,
            game_url TEXT,
            popularity INTEGER,
            rating_deviation INTEGER NOT NULL DEFAULT 0,
            opening_tags TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE puzzle_pack_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    )
    .expect("pack schema");
    for (id, fen, moves, rating, themes) in rows {
        conn.execute(
            "INSERT OR REPLACE INTO puzzles
                (id, fen, moves, rating, themes, game_url, popularity, rating_deviation, opening_tags)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, 90, 60, '')",
            rusqlite::params![id, fen, moves, rating, themes],
        )
        .expect("insert pack row");
    }
    let meta = [
        ("version", "1".to_string()),
        ("label", label.to_string()),
        ("source", "adversarial.csv".to_string()),
        ("built_at", "2026-12-17".to_string()),
        ("rows", rows.len().to_string()),
        ("matched", rows.len().to_string()),
        ("limit", rows.len().to_string()),
        ("min_popularity", "80".to_string()),
        ("min_plays", "100".to_string()),
        ("max_deviation", "90".to_string()),
        ("strategy", "test".to_string()),
    ];
    for (key, value) in meta {
        conn.execute(
            "INSERT INTO puzzle_pack_meta (key, value) VALUES (?1, ?2)",
            rusqlite::params![key, value],
        )
        .expect("insert pack meta");
    }
}

#[test]
fn puzzle_pack_import_rejects_hostile_files_and_scopes_attempts() {
    use crate::data::puzzles::{MasteryConfig, PuzzleQuery, import_pack_into, read_pack_meta};

    let db = Db::open_in_memory().unwrap();
    let profile_a = db.create_profile("Pack A", "").unwrap();
    let profile_b = db.create_profile("Pack B", "").unwrap();

    let missing = adv_step11_path("missing.sqlite");
    let _ = std::fs::remove_file(&missing);
    let garbage = adv_step11_path("garbage.sqlite");
    std::fs::write(&garbage, b"this is not a sqlite database").unwrap();
    let schema_only = adv_step11_path("no-meta.sqlite");
    let _ = std::fs::remove_file(&schema_only);
    {
        let conn = rusqlite::Connection::open(&schema_only).unwrap();
        conn.execute_batch("CREATE TABLE puzzles (id TEXT PRIMARY KEY);")
            .unwrap();
    }
    let valid = adv_step11_path("valid.sqlite");
    let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
    write_pack_fixture(
        &valid,
        "SAMPLE adversarial.csv",
        &[
            ("packA", fen, "e2e4 e8e7 e4e5", 1500, "fork mate"),
            ("packB", fen, "e2e4 e8e7 e4e5", 1500, "pin"),
        ],
    );
    let valid_bytes = std::fs::read(&valid).unwrap();
    let truncated = adv_step11_path("truncated.sqlite");
    std::fs::write(&truncated, &valid_bytes[..100]).unwrap();

    let _guard = crate::ui_thread::suspend_ui_thread();
    for bad in [&missing, &garbage, &schema_only, &truncated] {
        assert!(
            read_pack_meta(bad).is_err(),
            "hostile file must not parse as a pack: {}",
            bad.display()
        );
        let before = db.puzzle_count().unwrap();
        assert!(
            import_pack_into(&db, bad, |_, _| {}).is_err(),
            "hostile pack must be rejected: {}",
            bad.display()
        );
        assert_eq!(
            db.puzzle_count().unwrap(),
            before,
            "a rejected pack changed the bank: {}",
            bad.display()
        );
    }
    assert_eq!(db.puzzle_count().unwrap(), 0);

    let meta = read_pack_meta(&valid).unwrap();
    assert!(meta.is_sample());
    assert_eq!(meta.rows, 2);
    let first = import_pack_into(&db, &valid, |_, _| {}).unwrap();
    assert!(!first.already_present);
    assert_eq!(first.imported, 2);
    assert_eq!(db.puzzle_count().unwrap(), 2);
    let again = import_pack_into(&db, &valid, |_, _| {}).unwrap();
    assert!(again.already_present);
    assert_eq!(again.imported, 0);
    assert_eq!(db.puzzle_count().unwrap(), 2);

    // Attempts and the 30-day repeat window belong to one profile only.
    let now = 1_800_000_000;
    let query = PuzzleQuery {
        theme: Some("fork".into()),
        ..Default::default()
    };
    let picked_a = db
        .select_puzzle(profile_a, &query, now)
        .unwrap()
        .expect("profile A gets the fork puzzle");
    assert_eq!(picked_a.id, "packA");
    db.record_puzzle_result(
        profile_a,
        &picked_a.id,
        false,
        Some("e2e4"),
        Some(1200),
        now,
        MasteryConfig::default(),
    )
    .unwrap();
    assert!(
        db.select_puzzle(profile_a, &query, now + 60)
            .unwrap()
            .is_none(),
        "profile A must not repeat the puzzle inside 30 days"
    );
    let picked_b = db
        .select_puzzle(profile_b, &query, now + 60)
        .unwrap()
        .expect("profile B is unaffected by A's attempt");
    assert_eq!(picked_b.id, "packA");
    assert_eq!(db.puzzle_profile(profile_a).unwrap().attempts, 1);
    assert_eq!(db.puzzle_profile(profile_b).unwrap().attempts, 0);
    assert!(
        db.puzzle_theme_stats(profile_b)
            .unwrap()
            .iter()
            .all(|s| s.attempts == 0),
        "profile B must not see A's theme totals"
    );

    for file in [&garbage, &schema_only, &valid, &truncated] {
        let _ = std::fs::remove_file(file);
    }
}

const PATHWAY_PGN: &str = "[Event \"Test\"]\n[White \"Me\"]\n[Black \"Them\"]\n\
                           [Result \"1-0\"]\n[TimeControl \"600\"]\n\n\
                           1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 1-0";

fn review_with_blunder(db: &mut Db, profile: i64, game_id: i64) {
    let plain = |ply, san, class, best| ReviewMoveInput {
        ply,
        san,
        classification: class,
        cp_before: Some(20),
        cp_after: Some(-20),
        win_loss: Some(0.0),
        accuracy: Some(100.0),
        best_move: Some(best),
        comment: None,
        themes: None,
        alternatives: None,
    };
    db.save_review(
        profile,
        game_id,
        &ReviewInput {
            engine_name: "Stockfish",
            engine_version: "19",
            nnue: None,
            settings_hash: "adversarial-step11",
            accuracy_white: Some(80.0),
            accuracy_black: Some(70.0),
            depth: Some(18),
            thresholds: None,
            accuracy_config: None,
            moves: vec![
                plain(0, "e4", "book", "e2e4"),
                plain(1, "e5", "book", "e7e5"),
                plain(2, "Nf3", "best", "g1f3"),
                plain(3, "Nc6", "best", "b8c6"),
                ReviewMoveInput {
                    ply: 4,
                    san: "Bc4",
                    classification: "blunder",
                    cp_before: Some(30),
                    cp_after: Some(-200),
                    win_loss: Some(0.35),
                    accuracy: Some(20.0),
                    best_move: Some("d2d4"),
                    comment: Some("missed d4"),
                    themes: Some("fork"),
                    alternatives: Some(
                        r#"[{"uci":"d2d4","win":0.53},{"uci":"b1c3","win":0.51},{"uci":"d2d3","win":0.20}]"#,
                    ),
                },
                plain(5, "Bc5", "best", "f8c5"),
            ],
        },
    )
    .unwrap();
}

fn pathway_node_snapshot(
    graph: &crate::data::pathway::PathwayGraph,
) -> Vec<(String, String, String, String, u32, u32, f64)> {
    let mut rows: Vec<_> = graph
        .nodes
        .iter()
        .map(|n| {
            (
                n.source_key.clone(),
                n.kind.clone(),
                n.title.clone(),
                n.state.clone(),
                n.layer,
                n.sort_order,
                n.weakness,
            )
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}

fn pathway_edge_snapshot(graph: &crate::data::pathway::PathwayGraph) -> Vec<(String, String)> {
    let keys: std::collections::HashMap<i64, String> = graph
        .nodes
        .iter()
        .map(|n| (n.id, n.source_key.clone()))
        .collect();
    let mut rows: Vec<_> = graph
        .edges
        .iter()
        .filter_map(|(p, c)| Some((keys.get(p)?.clone(), keys.get(c)?.clone())))
        .collect();
    rows.sort();
    rows
}

#[test]
fn pathway_recompute_is_deterministic_scoped_and_keeps_pins() {
    use crate::learn::pathway::DEFAULT_TOP_N;

    let mut db = Db::open_in_memory().unwrap();
    let profile_a = db.create_profile("Path A", "").unwrap();
    let profile_b = db.create_profile("Path B", "").unwrap();
    let account_a = db.link_account(profile_a, Platform::Lichess, "Me").unwrap();
    let mut game_ids = Vec::new();
    for suffix in ["g1", "g2"] {
        let url = format!("https://lichess.org/adversarialpath{suffix}");
        let id = match db
            .insert_imported_game(
                profile_a,
                account_a,
                Platform::Lichess,
                &imported_game(&url, PATHWAY_PGN),
            )
            .unwrap()
        {
            InsertOutcome::Added(id) => id,
            other => panic!("expected a new game, got {other:?}"),
        };
        review_with_blunder(&mut db, profile_a, id);
        game_ids.push(id);
    }
    let now = 1_800_000_000;
    let _guard = crate::ui_thread::suspend_ui_thread();

    let first = db
        .recompute_profile_and_pathway(profile_a, now, DEFAULT_TOP_N, false, 10)
        .unwrap();
    assert!(first.recomputed);
    assert_eq!(first.reviewed_games, 2);
    assert_eq!(
        first.mistake_puzzles, 1,
        "duplicate positions must collapse into one mistake puzzle"
    );
    assert!(
        first.pathway_nodes >= 4,
        "expected tactic, mistake and opening nodes"
    );
    let snapshot = first.snapshot.clone().unwrap();
    assert_eq!(snapshot.reviewed_games, 2);
    assert_eq!(snapshot.tactics_missed.len(), 1);
    assert_eq!(snapshot.tactics_missed[0].theme, "fork");
    assert_eq!(snapshot.tactics_missed[0].count, 2);
    assert!(snapshot.tactics_missed[0].average_win_loss >= 0.34);
    assert!(
        snapshot
            .first_big_drop
            .as_deref()
            .is_some_and(|text| text.contains("Bc4")),
        "the first big drop should name the blunder: {:?}",
        snapshot.first_big_drop
    );

    let mistakes = db.mistake_puzzles(profile_a).unwrap();
    assert_eq!(mistakes.len(), 1);
    assert_eq!(
        mistakes[0].source_game_id, game_ids[0],
        "the first game in review order owns the duplicate position"
    );
    assert_eq!(mistakes[0].source_ply, 4);
    assert_eq!(mistakes[0].solution_move, "d2d4");
    assert_eq!(
        mistakes[0].accepted_moves(),
        vec!["d2d4".to_string(), "b1c3".to_string()],
        "alternatives within 3 win% are accepted, the far one is not"
    );
    assert!(mistakes[0].themes.contains(&"fork".to_string()));
    assert!(
        mistakes[0].fen.starts_with("r1bqkbnr/pppp1ppp/2n5/4p3"),
        "puzzle FEN must be the position before the mistake: {}",
        mistakes[0].fen
    );

    let graph = db.pathway_graph(profile_a).unwrap();
    let lesson = graph
        .nodes
        .iter()
        .find(|n| n.source_key == "tactic:fork:band:0:lesson")
        .expect("tactic lesson node");
    let puzzles_node = graph
        .nodes
        .iter()
        .find(|n| n.source_key == "tactic:fork:band:0:puzzles")
        .expect("tactic puzzles node");
    assert_eq!(lesson.state, "available");
    assert_eq!(puzzles_node.state, "locked");
    assert!(graph.nodes.iter().any(|n| n.source_key == "mistake:fork"));
    assert!(graph.edges.contains(&(lesson.id, puzzles_node.id)));

    // Staleness gate: fewer than min_new_reviews and no force does nothing.
    let skipped = db
        .recompute_profile_and_pathway(profile_a, now + 1, DEFAULT_TOP_N, false, 10)
        .unwrap();
    assert!(!skipped.recomputed);
    assert_eq!(skipped.reviewed_games, 2);
    assert_eq!(db.player_profile_recompute_count(profile_a).unwrap(), 1);

    // Forced recompute with the same inputs produces the same graph.
    let forced = db
        .recompute_profile_and_pathway(profile_a, now, DEFAULT_TOP_N, true, 10)
        .unwrap();
    assert!(forced.recomputed);
    assert_eq!(db.player_profile_recompute_count(profile_a).unwrap(), 2);
    let regenerated = db.pathway_graph(profile_a).unwrap();
    assert_eq!(
        pathway_node_snapshot(&regenerated),
        pathway_node_snapshot(&graph),
        "same snapshot inputs must produce the same nodes"
    );
    assert_eq!(
        pathway_edge_snapshot(&regenerated),
        pathway_edge_snapshot(&graph),
        "same snapshot inputs must produce the same edges"
    );

    // Pins and skips survive regeneration, even when the node falls out of a
    // narrower top N plan.
    assert!(db.set_pathway_pin(profile_a, "mistake:fork", true).unwrap());
    assert!(
        db.set_pathway_skip(profile_a, "tactic:fork:band:0:lesson", true)
            .unwrap()
    );
    assert!(!db.set_pathway_pin(profile_a, "no-such-node", true).unwrap());
    db.recompute_profile_and_pathway(profile_a, now + 6, 1, true, 10)
        .unwrap();
    let narrowed = db.pathway_graph(profile_a).unwrap();
    assert!(
        narrowed
            .nodes
            .iter()
            .any(|n| n.source_key == "mistake:fork" && n.pinned),
        "pinned node must survive a narrower regeneration"
    );
    assert!(
        narrowed
            .nodes
            .iter()
            .any(|n| n.source_key == "tactic:fork:band:0:lesson" && n.skipped),
        "skipped node must survive a narrower regeneration"
    );
    assert!(
        narrowed
            .nodes
            .iter()
            .all(|n| n.source_key != "tactic:fork:band:0:puzzles"),
        "neither pinned nor skipped nodes may be dropped"
    );

    // SRS state on a mistake puzzle survives the conflict update in recompute.
    let mistake_id = mistakes[0].id;
    let card = db
        .review_mistake_puzzle(profile_a, mistake_id, true, now + 10)
        .unwrap()
        .expect("solved review updates the card");
    assert_eq!(card.reviews, 1);
    assert!(card.interval_days >= 1);
    assert!(card.due_at.unwrap() > now + 10);
    assert!(
        db.due_mistake_puzzles(profile_a, now + 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        db.due_mistake_puzzles(profile_a, now + 10 + 86_400)
            .unwrap()
            .len(),
        1
    );
    db.recompute_profile_and_pathway(profile_a, now + 20, DEFAULT_TOP_N, true, 10)
        .unwrap();
    let kept = db
        .mistake_puzzle(profile_a, mistake_id)
        .unwrap()
        .expect("the mistake row is updated in place");
    assert_eq!(kept.id, mistake_id);
    assert_eq!(kept.card.reviews, 1, "re-profile must keep SRS reviews");
    assert_eq!(kept.card.interval_days, card.interval_days);
    assert_eq!(kept.card.due_at, card.due_at);
    assert_eq!(kept.card.ease, card.ease);
    assert_eq!(kept.updated_at, now + 20);
    assert_eq!(db.mistake_puzzle_count(profile_a).unwrap(), 1);

    // Profile B cannot read or mutate any of A's rows, and its own recompute
    // starts from an empty account.
    assert!(db.player_profile_snapshot(profile_b).unwrap().is_none());
    assert!(db.pathway_graph(profile_b).unwrap().nodes.is_empty());
    assert_eq!(db.mistake_puzzle_count(profile_b).unwrap(), 0);
    assert!(db.mistake_puzzle(profile_b, mistake_id).unwrap().is_none());
    assert!(
        db.review_mistake_puzzle(profile_b, mistake_id, true, now)
            .unwrap()
            .is_none()
    );
    assert!(!db.set_pathway_pin(profile_b, "mistake:fork", true).unwrap());
    let empty = db
        .recompute_profile_and_pathway(profile_b, now, DEFAULT_TOP_N, true, 10)
        .unwrap();
    assert!(empty.recomputed);
    assert_eq!(empty.reviewed_games, 0);
    assert_eq!(empty.mistake_puzzles, 0);
    assert_eq!(empty.pathway_nodes, 0);
    assert!(db.pathway_graph(profile_b).unwrap().nodes.is_empty());
    assert_eq!(
        db.player_profile_snapshot(profile_a)
            .unwrap()
            .unwrap()
            .reviewed_games,
        2
    );
}

#[test]
fn mistake_puzzle_upsert_keeps_srs_state_and_never_crosses_profiles() {
    let db = Db::open_in_memory().unwrap();
    let profile_a = db.create_profile("Mistake A", "").unwrap();
    let profile_b = db.create_profile("Mistake B", "").unwrap();
    let draft = crate::learn::mistakes::MistakeDraft {
        source_game_id: 42,
        source_ply: 6,
        source_date: Some(1_700_000_000),
        move_number: 4,
        opponent: "Them".into(),
        played_san: "Qh5".into(),
        played_move: "d1h5".into(),
        win_loss: 0.33,
        win_before: 0.55,
        fen: "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2".into(),
        solution_move: "g1f3".into(),
        accepted: vec!["g1f3".into(), "b1c3".into()],
        themes: vec!["fork".into(), "hangingPiece".into()],
        position_hash: "adv-step11-hash".into(),
    };
    let now = 1_800_000_000;
    db.upsert_mistake_puzzles(profile_a, &[draft.clone(), draft.clone()], now)
        .unwrap();
    assert_eq!(
        db.mistake_puzzle_count(profile_a).unwrap(),
        1,
        "duplicate hashes collapse to one row"
    );
    let mut rows = db.mistake_puzzles(profile_a).unwrap();
    let row = rows.remove(0);
    assert_eq!(db.mistake_puzzles(profile_b).unwrap().len(), 0);

    let card = db
        .review_mistake_puzzle(profile_a, row.id, true, now + 1)
        .unwrap()
        .expect("review solves the card");
    assert_eq!(card.reviews, 1);
    assert!(
        db.due_mistake_puzzles(profile_a, now + 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        db.due_mistake_puzzles(profile_a, now + 1 + 86_400 + 5)
            .unwrap()
            .len(),
        1
    );

    // Re-inserting the same position with different move data updates the
    // puzzle fields but keeps the SRS card columns.
    let mut changed = draft.clone();
    changed.source_ply = 8;
    changed.source_game_id = 43;
    changed.solution_move = "b1c3".into();
    db.upsert_mistake_puzzles(profile_a, &[changed.clone()], now + 50)
        .unwrap();
    let updated = db.mistake_puzzle(profile_a, row.id).unwrap().unwrap();
    assert_eq!(updated.id, row.id);
    assert_eq!(updated.source_game_id, 43);
    assert_eq!(updated.source_ply, 8);
    assert_eq!(updated.solution_move, "b1c3");
    assert_eq!(updated.updated_at, now + 50);
    assert_eq!(updated.card.reviews, 1, "SRS reviews survived the upsert");
    assert_eq!(updated.card.interval_days, card.interval_days);
    assert_eq!(updated.card.due_at, card.due_at);
    assert_eq!(updated.card.state, card.state);
    assert_eq!(db.mistake_puzzle_count(profile_a).unwrap(), 1);

    // The same position can exist for profile B, but ids and reviews stay
    // isolated.
    db.upsert_mistake_puzzles(profile_b, &[changed.clone()], now + 60)
        .unwrap();
    let mut b_rows = db.mistake_puzzles(profile_b).unwrap();
    assert_eq!(b_rows.len(), 1);
    assert_ne!(b_rows[0].id, row.id);
    assert_eq!(b_rows[0].card.reviews, 0);
    assert!(
        db.review_mistake_puzzle(profile_b, row.id, true, now + 70)
            .unwrap()
            .is_none(),
        "profile B cannot review a profile A id"
    );
    let b_id = b_rows.remove(0).id;
    let b_card = db
        .review_mistake_puzzle(profile_b, b_id, false, now + 80)
        .unwrap()
        .unwrap();
    assert_eq!(b_card.lapses, 1);
    let a_after = db.mistake_puzzle(profile_a, row.id).unwrap().unwrap();
    assert_eq!(a_after.card.reviews, 1);
    assert_eq!(a_after.card.lapses, 0);
}
