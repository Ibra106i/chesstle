#!/usr/bin/env python3
"""Build a deterministic 10,000-game catalog fixture from an app database.

Usage:
    python3 tools/make_catalog_fixture.py \
        --template /path/to/chess-trainer.sqlite \
        --out /tmp/ct-10k/chesstrainer/chess-trainer.sqlite \
        --count 10000

The template is any database the app has already migrated (for example a copy
of a real profile database). The script copies it, ensures a linked Chess.com
account exists for the chosen profile, and inserts `count` synthetic imported
games with realistic PGN headers and a legal, reversible 80-ply knight dance in
the movetext. Runs are deterministic: re-running against the same template
produces the same rows and URLs, and `INSERT OR IGNORE` makes the URL unique
constraint tolerant of an already-populated fixture.
"""

from __future__ import annotations

import argparse
import shutil
import sqlite3
import sys
from pathlib import Path

OPENINGS = [
    ("B22", "Sicilian Defense: Alapin Variation"),
    ("C42", "Petrov Defense"),
    ("D02", "Queen's Pawn Game"),
    ("B01", "Scandinavian Defense"),
    ("C50", "Italian Game"),
    ("A45", "Indian Game"),
    ("D10", "Slav Defense"),
    ("C00", "French Defense"),
]

# Legal from the start position and repeats without changing any material:
# 1.Nf3 Nf6 2.Ng1 Ng8 ... repeated 20 times = 80 plies.
KNIGHT_DANCE = " ".join(
    f"{move_no}. Nf3 Nf6 {move_no + 1}. Ng1 Ng8" for move_no in range(1, 41, 2)
)

BASE_PLAYED = 1_700_000_000


def build_pgn(index: int) -> str:
    white = f"FixtureWhite{index % 97}"
    black = f"FixtureBlack{index % 89}"
    result = ["1-0", "0-1", "1/2-1/2"][index % 3]
    eco, opening = OPENINGS[index % len(OPENINGS)]
    minute = 60 * ((index % 50) + 1)
    # A full date/time in UTC keeps each PGN's header block distinct.
    day = 1 + (index // 288) % 28
    month = 1 + (index // (288 * 28)) % 12
    hour = (index // 12) % 24
    return (
        f'[Event "Fixture Blitz #{index}"]\n'
        f'[Site "https://www.chess.com/game/live/{index}"]\n'
        f'[Date "2024.{month:02d}.{day:02d}"]\n'
        f'[Round "{index + 1}"]\n'
        f'[White "{white}"]\n'
        f'[Black "{black}"]\n'
        f'[Result "{result}"]\n'
        f'[WhiteElo "{1200 + index % 800}"]\n'
        f'[BlackElo "{1200 + (index * 7) % 800}"]\n'
        f'[TimeControl "{minute}"]\n'
        f'[ECO "{eco}"]\n'
        f'[ECOUrl "https://www.chess.com/openings/Fixture-{index}"]\n'
        f'[Termination "Fixture ended after {80 + index % 20} moves"]\n'
        f'[WhiteRatingDiff "+{(index % 11) - 5}"]\n'
        f'[BlackRatingDiff "+{5 - (index % 11)}"]\n'
        f'[EventDate "2024.{month:02d}.{day:02d}"]\n'
        f'[EventTime "{(index // 12) % 24:02d}:{index % 60:02d}:00"]\n'
        f'[UTCDate "2024.{month:02d}.{day:02d}"]\n'
        f'[UTCTime "{hour:02d}:{index % 60:02d}:00"]\n\n'
        f"{KNIGHT_DANCE} {result}\n"
    )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--template", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--count", type=int, default=10_000)
    parser.add_argument("--profile", type=int, default=None)
    args = parser.parse_args()

    if not args.template.exists():
        print(f"template database not found: {args.template}", file=sys.stderr)
        return 1
    if args.out.resolve() == args.template.resolve():
        print("refusing to overwrite the template database", file=sys.stderr)
        return 1
    args.out.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(args.template, args.out)

    conn = sqlite3.connect(args.out)
    try:
        if args.profile is None:
            row = conn.execute("SELECT id FROM profiles ORDER BY id LIMIT 1").fetchone()
            if row is None:
                cur = conn.execute(
                    "INSERT INTO profiles (name, avatar, created_at) VALUES ('Player', 'Knight', ?)",
                    (BASE_PLAYED,),
                )
                profile_id = cur.lastrowid
            else:
                profile_id = row[0]
        else:
            exists = conn.execute(
                "SELECT 1 FROM profiles WHERE id = ?", (args.profile,)
            ).fetchone()
            if not exists:
                print(f"profile {args.profile} does not exist", file=sys.stderr)
                return 1
            profile_id = args.profile

        row = conn.execute(
            "SELECT id FROM linked_accounts WHERE profile_id = ? AND platform = 'chesscom' ORDER BY id LIMIT 1",
            (profile_id,),
        ).fetchone()
        if row is None:
            cur = conn.execute(
                "INSERT INTO linked_accounts (profile_id, platform, username, created_at) "
                "VALUES (?, 'chesscom', 'FixturePlayer', ?)",
                (profile_id, BASE_PLAYED),
            )
            account_id = cur.lastrowid
        else:
            account_id = row[0]

        start_id = conn.execute("SELECT COALESCE(MAX(id), 0) FROM games").fetchone()[0]
        rows = []
        for i in range(args.count):
            index = i + 1
            result = ["1-0", "0-1", "1/2-1/2"][index % 3]
            eco, opening = OPENINGS[index % len(OPENINGS)]
            played_at = BASE_PLAYED + index * 600
            rows.append(
                (
                    profile_id,
                    account_id,
                    "chesscom",
                    f"fixture-{index}",
                    f"https://www.chess.com/game/live/fixture-{index}",
                    f"FixtureWhite{index % 97}",
                    f"FixtureBlack{index % 89}",
                    1200 + index % 800,
                    1200 + (index * 7) % 800,
                    result,
                    str(60 * ((index % 50) + 1)),
                    eco,
                    opening,
                    played_at,
                    build_pgn(index),
                    played_at,
                    ["blitz", "rapid", "bullet", "classical"][index % 4],
                    "white" if index % 2 == 0 else "black",
                    1 if index % 5 != 0 else 0,
                )
            )
        conn.executemany(
            """INSERT OR IGNORE INTO games
               (profile_id, account_id, platform, external_id, url,
                white, black, white_elo, black_elo, result, time_control,
                eco, opening, played_at, pgn, imported_at, time_class,
                player_colour, rated)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
            rows,
        )
        conn.commit()
        count = conn.execute(
            "SELECT COUNT(*) FROM games WHERE profile_id = ? AND url IS NOT NULL",
            (profile_id,),
        ).fetchone()[0]
        max_id = conn.execute("SELECT COALESCE(MAX(id), 0) FROM games").fetchone()[0]
        print(
            f"profile {profile_id}: {count} catalog games "
            f"({args.count} requested, ids {start_id + 1}..{max_id})"
        )
    finally:
        conn.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
