//! Deterministic sample profile for screenshots and theme review.
//!
//! Only used by the developer harness (`CT_SHOT_DEMO=1`); normal runs never
//! seed this data. The profile is labelled "Demo profile (sample data)" so a
//! reader can see immediately that the figures are fixtures, not history.

use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use crate::data::{Db, NewGame, ReviewInput, ReviewMoveInput, now};

pub(crate) const DEMO_PROFILE_NAME: &str = "Demo profile (sample data)";

/// Seed the fixture once per database, and apply the harness theme choice.
pub(crate) fn prepare_harness(db: &mut Db) -> Result<()> {
    let profile = seed_demo(db)?;
    if let Ok(theme) = std::env::var("CT_SHOT_THEME") {
        let idx = match theme.trim().to_ascii_lowercase().as_str() {
            "wood" => "1",
            _ => "0",
        };
        db.conn.execute(
            "INSERT INTO settings (profile_id, key, value) VALUES (?1, 'theme.active_index', ?2)
             ON CONFLICT(profile_id, key) DO UPDATE SET value = excluded.value",
            params![profile, idx],
        )?;
    }
    Ok(())
}

fn seed_demo(db: &mut Db) -> Result<i64> {
    let profile: i64 = db
        .conn
        .query_row("SELECT id FROM profiles ORDER BY id LIMIT 1", [], |r| {
            r.get(0)
        })
        .optional()?
        .unwrap_or(1);
    let already: Option<String> = db
        .conn
        .query_row(
            "SELECT value FROM settings WHERE profile_id = ?1 AND key = 'demo.seeded'",
            params![profile],
            |r| r.get(0),
        )
        .optional()?;
    if already.is_some() {
        return Ok(profile);
    }

    db.conn.execute(
        "UPDATE profiles SET name = ?1, avatar = ?2, chesscom_rating = 1320, lichess_rating = 1415
         WHERE id = ?3",
        params![DEMO_PROFILE_NAME, "Knight", profile],
    )?;

    let base = 1_768_003_200i64; // 2026-01-10, fixed for reproducible screenshots
    let white_pgn = build_pgn_ruy();
    let game_id = db.save_game(
        profile,
        &NewGame {
            white: "Demo player",
            black: "Royal Black Bot 1300",
            white_elo: Some(1320),
            black_elo: Some(1300),
            result: "1-0",
            time_control: Some("10+0"),
            eco: Some("C78"),
            opening: Some("Ruy Lopez"),
            played_at: base,
            pgn: &white_pgn,
            time_class: Some("rapid"),
            player_colour: Some("white"),
        },
    )?;

    type DemoGame<'a> = (
        &'a str,
        &'a str,
        Option<i64>,
        Option<i64>,
        &'a str,
        &'a str,
        &'a str,
        &'a str,
    );
    let other_games: [DemoGame; 4] = [
        (
            "Demo player",
            "Royal Black Bot 1200",
            Some(1310),
            Some(1200),
            "0-1",
            "10+0",
            "B20",
            "Sicilian Defence",
        ),
        (
            "Demo player",
            "Club Bot 1250",
            Some(1300),
            Some(1250),
            "1-0",
            "5+3",
            "D02",
            "Queen's Pawn Game",
        ),
        (
            "Club Bot 1180",
            "Demo player",
            Some(1180),
            Some(1290),
            "1/2-1/2",
            "10+0",
            "C50",
            "Italian Game",
        ),
        (
            "Demo player",
            "Wood Bot 1210",
            Some(1290),
            Some(1210),
            "1-0",
            "15+10",
            "A00",
            "Van't Kruijs Opening",
        ),
    ];
    let short_pgns = [
        "[Event \"Demo\"]\n[White \"Demo player\"]\n[Black \"Royal Black Bot 1200\"]\n[Result \"0-1\"]\n\n1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 0-1\n",
        "[Event \"Demo\"]\n[White \"Demo player\"]\n[Black \"Club Bot 1250\"]\n[Result \"1-0\"]\n\n1. d4 d5 2. Nf3 Nf6 3. e3 e6 4. Bd3 c5 1-0\n",
        "[Event \"Demo\"]\n[White \"Club Bot 1180\"]\n[Black \"Demo player\"]\n[Result \"1/2-1/2\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. c3 Nf6 1/2-1/2\n",
        "[Event \"Demo\"]\n[White \"Demo player\"]\n[Black \"Wood Bot 1210\"]\n[Result \"1-0\"]\n\n1. e3 e5 2. d4 exd4 3. exd4 d5 1-0\n",
    ];
    for (i, (g, pgn)) in other_games.iter().zip(short_pgns.iter()).enumerate() {
        db.save_game(
            profile,
            &NewGame {
                white: g.0,
                black: g.1,
                white_elo: g.2,
                black_elo: g.3,
                result: g.4,
                time_control: Some(g.5),
                eco: Some(g.6),
                opening: Some(g.7),
                played_at: base - (i as i64 + 1) * 86_400,
                pgn,
                time_class: Some("rapid"),
                player_colour: Some(if g.0 == "Demo player" {
                    "white"
                } else {
                    "black"
                }),
            },
        )?;
    }

    let account_id = db.link_account(profile, crate::import::Platform::ChessCom, "demo-sample")?;
    db.conn.execute(
        "INSERT INTO games
            (profile_id, account_id, platform, external_id, url, white, black,
             white_elo, black_elo, result, time_control, eco, opening, played_at,
             pgn, imported_at, time_class, player_colour, rated)
         VALUES (?1, ?2, 'chesscom', 'demo-1', 'https://www.chess.com/game/demo-1',
                 'Demo player', 'Imported Bot', 1285, 1270, '1-0', '5+0', 'B01',
                 'Scandinavian Defence', ?3, ?4, ?3, 'blitz', 'white', 1)",
        params![
            profile,
            account_id,
            base - 9 * 86_400,
            "[Event \"Demo\"]\n[White \"Demo player\"]\n[Black \"Imported Bot\"]\n[Result \"1-0\"]\n\n1. e4 d5 2. exd5 Qxd5 3. Nc3 Qa5 1-0\n",
        ],
    )?;
    db.conn.execute(
        "UPDATE linked_accounts SET last_sync_at = ?1 WHERE id = ?2",
        params![base, account_id],
    )?;

    let sans = [
        "e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Ba4", "Nf6", "O-O", "Be7", "Re1", "b5", "Bb3",
        "d6", "c3", "O-O", "h3", "Nb8", "d4", "Nbd7",
    ];
    let classes = [
        "book",
        "book",
        "book",
        "best",
        "best",
        "excellent",
        "good",
        "inaccuracy",
        "mistake",
        "blunder",
        "miss",
        "great",
        "brilliant",
        "book",
        "good",
        "best",
        "excellent",
        "best",
        "mistake",
        "good",
    ];
    let best_moves: [Option<&str>; 20] = [
        None,
        None,
        None,
        Some("g8f6"),
        Some("f1c4"),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    ];
    let comments: [Option<&str>; 20] = [
        Some("A sound, flexible start."),
        None,
        None,
        Some("Develops toward the centre."),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    ];
    let mut moves = Vec::with_capacity(sans.len());
    for i in 0..sans.len() {
        moves.push(ReviewMoveInput {
            ply: i,
            san: sans[i],
            classification: classes[i],
            cp_before: Some(match i % 4 {
                0 => 18,
                1 => -12,
                2 => 25,
                _ => 5,
            }),
            cp_after: Some(match i % 4 {
                0 => 12,
                1 => -18,
                2 => 30,
                _ => -10,
            }),
            win_loss: Some((i as f64 % 5.0) * 0.03),
            accuracy: Some(if i % 5 == 0 { 92.0 } else { 74.5 + i as f64 }),
            best_move: best_moves[i],
            comment: comments[i],
            themes: None,
            alternatives: None,
        });
    }
    db.save_review(
        profile,
        game_id,
        &ReviewInput {
            engine_name: "Stockfish",
            engine_version: "19",
            nnue: Some("nn-1111cefa1111.nnue"),
            settings_hash: "demo-profile",
            accuracy_white: Some(84.5),
            accuracy_black: Some(76.2),
            depth: Some(14),
            thresholds: None,
            accuracy_config: None,
            moves,
        },
    )?;

    // Puzzle bank rows so the count on Home, Insights and Puzzles is real.
    for (id, fen, moves, rating, themes) in [
        (
            "demo-0001",
            "6k1/5ppp/8/8/8/8/5PPP/4R1K1 w - - 0 1",
            "e1e8",
            1180,
            "mate mateIn1",
        ),
        (
            "demo-0002",
            "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5Q2/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
            "f3f7",
            1250,
            "mate mateIn1",
        ),
        (
            "demo-0003",
            "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1",
            "e2e4",
            900,
            "endgame pawn",
        ),
    ] {
        db.conn.execute(
            "INSERT OR IGNORE INTO puzzles (id, fen, moves, rating, themes, popularity)
             VALUES (?1, ?2, ?3, ?4, ?5, 80)",
            params![id, fen, moves, rating, themes],
        )?;
    }

    // One course with two lessons and a completed first lesson.
    db.conn.execute(
        "INSERT INTO courses (profile_id, slug, title, version, author, licence, imported_at)
         VALUES (?1, 'demo-openings', 'Demo opening basics', '1.0', 'Sample author', 'CC0', ?2)",
        params![profile, base],
    )?;
    let course_id = db.conn.last_insert_rowid();
    for (ordinal, kind, title) in [
        (1, "read", "How development works"),
        (2, "find", "Find the developing move"),
    ] {
        db.conn.execute(
            "INSERT INTO lessons (course_id, ordinal, kind, title, payload_json)
             VALUES (?1, ?2, ?3, ?4, '{}')",
            params![course_id, ordinal, kind, title],
        )?;
    }
    db.conn.execute(
        "INSERT INTO lesson_progress (profile_id, lesson_id, completed, score, updated_at)
         SELECT ?1, id, 1, 100.0, ?2 FROM lessons WHERE course_id = ?3 AND ordinal = 1",
        params![profile, base, course_id],
    )?;

    // A repertoire line and a small pathway so Learn shows stored counts.
    db.conn.execute(
        "INSERT INTO repertoires (profile_id, name, colour, created_at)
         VALUES (?1, 'Demo white repertoire', 'white', ?2)",
        params![profile, base],
    )?;
    let repertoire_id = db.conn.last_insert_rowid();
    db.conn.execute(
        "INSERT INTO repertoire_lines (repertoire_id, moves, eco, name, due_at)
         VALUES (?1, 'e2e4 e7e5 g1f3 b8c6 f1b5', 'C60', 'Ruy Lopez', ?2)",
        params![repertoire_id, base],
    )?;
    for (kind, title, state, weakness) in [
        ("opening", "Ruy Lopez plans", "completed", 0.2),
        ("tactic", "Forks in the middlegame", "available", 0.6),
        ("tactic", "Back-rank mates", "locked", 0.8),
    ] {
        db.conn.execute(
            "INSERT INTO pathway_nodes (profile_id, kind, title, state, weakness, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![profile, kind, title, state, weakness, base],
        )?;
    }

    db.conn.execute(
        "INSERT INTO settings (profile_id, key, value) VALUES (?1, 'demo.seeded', '1')
         ON CONFLICT(profile_id, key) DO UPDATE SET value = excluded.value",
        params![profile],
    )?;
    let _ = now();
    Ok(profile)
}

fn build_pgn_ruy() -> String {
    let body = "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 \
                7. Bb3 d6 8. c3 O-O 9. h3 Nb8 10. d4 Nbd7 1-0";
    format!(
        "[Event \"Demo game\"]\n[Site \"Local\"]\n[Date \"2026.01.10\"]\n[Round \"1\"]\n\
[White \"Demo player\"]\n[Black \"Royal Black Bot 1300\"]\n[Result \"1-0\"]\n\
[ECO \"C78\"]\n[Opening \"Ruy Lopez\"]\n\n{body}"
    )
}
