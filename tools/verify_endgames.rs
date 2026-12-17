//! F34/F45 endgame theory verification tool.
//!
//! Checks every shipped drill definition in `src/learn/endgames.rs` against
//! real Syzygy tablebases: the stated result, the move that keeps it and the
//! move that changes it. Exits non-zero on any mismatch, missing table or
//! probe error, so a wrong theory result cannot pass unnoticed.
//!
//! Usage:
//!   verify_endgames [--tables <dir>] [--self-test]
//!
//! `--tables` defaults to the app data folder used by Settings > Endgames.
//! `--self-test` feeds a deliberately wrong definition through the same
//! verification code and fails if the checker does not reject it.

#[path = "../src/learn/endgames.rs"]
#[allow(dead_code)]
mod endgames;

use std::path::PathBuf;

use endgames::{DRILLS, DrillDef, DrillMode, WdlDtz, verify_definitions, verify_definitions_with};
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess};
use shakmaty_syzygy::Tablebase;

fn data_dir() -> PathBuf {
    directories::ProjectDirs::from("org", "chesstrainer", "ChessTrainer")
        .map(|d| d.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("data"))
}

struct ProbeSet {
    tables: Tablebase<Chess>,
}

impl ProbeSet {
    fn open(dir: &std::path::Path) -> Result<Self, String> {
        if !dir.is_dir() {
            return Err(format!(
                "No Syzygy tables found at {}. Download the 3 to 5 piece set in Settings > Endgames or pass --tables <dir>.",
                dir.display()
            ));
        }
        let mut tables = Tablebase::<Chess>::new();
        let added = tables
            .add_directory(dir)
            .map_err(|e| format!("Could not read the Syzygy folder: {e}"))?;
        if added == 0 || tables.max_pieces() == 0 {
            return Err(format!("The folder {} has no table files.", dir.display()));
        }
        Ok(Self { tables })
    }

    fn probe(&mut self, fen: &str) -> Result<WdlDtz, String> {
        let parsed = Fen::from_ascii(fen.trim().as_bytes())
            .map_err(|e| format!("Invalid FEN {fen}: {e}"))?;
        let pos = parsed
            .into_position(CastlingMode::Standard)
            .map_err(|e| format!("Invalid position {fen}: {e}"))?;
        let wdl = self
            .tables
            .probe_wdl_after_zeroing(&pos)
            .map_err(|e| format!("Could not probe {fen}: {e}"))?;
        let dtz = self
            .tables
            .probe_dtz(&pos)
            .map_err(|e| format!("Could not probe {fen}: {e}"))?;
        Ok(WdlDtz {
            wdl: i32::from(wdl),
            dtz: dtz.ignore_rounding().0,
        })
    }
}

fn self_test() -> Result<(), String> {
    // KQK is a win with Qg7 mate; the stub claims the exact opposite. The
    // checker must report it.
    let mut stub = |fen: &str| -> Result<WdlDtz, String> {
        if fen.starts_with("7k/8/5KQ1/") {
            Ok(WdlDtz { wdl: 2, dtz: 1 })
        } else if fen.starts_with("7k/6Q1/") {
            Ok(WdlDtz { wdl: -2, dtz: -1 })
        } else {
            Ok(WdlDtz { wdl: 0, dtz: 0 })
        }
    };
    let wrong = [DrillDef {
        id: "deliberately-wrong",
        title: "Deliberately wrong result",
        theme: "Self test",
        fen: "7k/8/5KQ1/8/8/8/8/8 w - - 0 1",
        mode: DrillMode::DefendDraw,
        intro: "",
        expected_wdl: 0,
        right_move: Some("g6g7"),
        wrong_move: Some("g6g1"),
        lesson_key: "self-test",
    }];
    match verify_definitions_with(&wrong, &mut stub) {
        Ok(count) => Err(format!(
            "self-test failed: the checker accepted {count} deliberately wrong definition"
        )),
        Err(errors) => {
            println!(
                "Self test passed: the deliberately wrong definition was rejected with {} error(s).",
                errors.len()
            );
            for e in &errors {
                println!("  {e}");
            }
            Ok(())
        }
    }
}

fn main() {
    let mut dir: Option<PathBuf> = None;
    let mut self_test_only = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--tables" => {
                let Some(value) = args.next() else {
                    eprintln!("verify_endgames: --tables needs a directory");
                    std::process::exit(2);
                };
                dir = Some(PathBuf::from(value));
            }
            "--self-test" => self_test_only = true,
            "--help" | "-h" => {
                eprintln!("usage: verify_endgames [--tables <dir>] [--self-test]");
                std::process::exit(0);
            }
            other => {
                eprintln!("verify_endgames: unknown argument {other}");
                std::process::exit(2);
            }
        }
    }

    if let Err(e) = self_test() {
        eprintln!("verify_endgames: {e}");
        std::process::exit(1);
    }
    if self_test_only {
        return;
    }

    let dir = dir.unwrap_or_else(|| data_dir().join("syzygy"));
    let mut probes = match ProbeSet::open(&dir) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("verify_endgames: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "Verifying {} drills against tables in {} (up to {} pieces).",
        DRILLS.len(),
        dir.display(),
        probes.tables.max_pieces()
    );
    let mut probe_fen = |fen: &str| probes.probe(fen);
    match verify_definitions(&mut probe_fen) {
        Ok(count) => {
            println!("All {count} endgame drill definitions match the tablebase.");
        }
        Err(errors) => {
            eprintln!("{} endgame drill check(s) failed:", errors.len());
            for e in &errors {
                eprintln!("  {e}");
            }
            std::process::exit(1);
        }
    }
}
