# Starter content pack

Chesstle ships everything needed to start learning on a fresh install with no
downloads. The tables below list every component, where it comes from and the
licence it ships under. Full legal notices for the application and all
third-party assets live in [`THIRD-PARTY.md`](../THIRD-PARTY.md).

## Learning content

| Component | Source | Licence | Shipped as |
|---|---|---|---|
| Endgame drills course (`chesstle-endgames`) | Written for Chesstle from standard endgame theory; the eleven drill positions are verified against Syzygy tablebases by `tools/verify_endgames.rs` | CC-BY-4.0 | Built in `src/learn/curriculum.rs` from `src/learn/endgames.rs`; seeded once per profile |
| Tactics lessons | Original text written for Chesstle in `content/tactics/*.md`; theme names and identifiers are facts from the Lichess puzzle theme list | CC-BY-NC-SA-4.0 | 21 markdown files compiled into `chesstle-tactics` by `src/learn/tactics.rs`; 84 lessons over four rating bands |
| Middle-game lessons | Original text written for Chesstle in `content/middlegame/*.md` | CC-BY-4.0 | 15 markdown files compiled into `chesstle-middlegame` by `src/learn/middlegame.rs` |

## Opening data

| Component | Source | Licence | Shipped as |
|---|---|---|---|
| Named opening lines | Lichess `chess-openings` repository, <https://github.com/lichess-org/chess-openings>, checked 2026-12-17 | CC0-1.0 | `assets/openings/a.tsv` to `e.tsv`, 3,000+ named lines compiled into the binary and imported once per profile on a worker |
| Opening tree pack | Lichess standard rated games for 2013-01, <https://database.lichess.org/#standard_games>, built 2026-12-17 | CC0-1.0 | `assets/openings/lichess_2013-01.sqlite`, 121,332 games seen and included, 1,703 positions and 3,301 moves; rebuild with `tools/build_opening_pack.rs` |

## Puzzles

| Component | Source | Licence | Shipped as |
|---|---|---|---|
| Starter puzzle pack | Lichess open puzzle database, <https://database.lichess.org/lichess_db_puzzle.csv.zst>, downloaded 2026-12-17 | CC0-1.0 | `assets/puzzles/lichess_db_puzzle.sqlite`, 300,000 of 3,834,400 matched rows across ratings 400 to 2997, labelled `SAMPLE lichess_db_puzzle.csv.zst`; rebuild with `tools/build_puzzle_pack.rs` |

The SQLite pack is imported into the profile database once on a worker when
the app starts, and the opening tree pack and library are imported once on a
worker the first time the Opening Trainer opens. Neither requires a network
connection.

## Optional downloads (not part of the starter pack)

| Component | Source | Licence | Notes |
|---|---|---|---|
| Syzygy tablebases | Lichess tablebase mirror, <https://tablebase.lichess.ovh/tables/standard/>, checked 2026-12-17 | CC0-1.0 | Optional 3 to 5 piece files downloaded only when the user asks in Settings > Endgames; every file is checked against its published SHA-256 |
| Stockfish updates | <https://github.com/official-stockfish/Stockfish>, release `sf_19` | GPL-3.0 | Opt-in check and download in Settings > Engine; the bundled engine ships with the installer |

## Fonts and pieces

Fonts (Inter, JetBrains Mono) are SIL Open Font License 1.1 and the Cburnett
chess pieces are GPL-3.0-or-later. Details and licence texts are in
`assets/fonts/licenses/` and `THIRD-PARTY.md`.

## Verification

`src/learn/starter.rs` holds the machine-readable manifest, installs the three
bundled courses into a fresh profile and checks that the bundled opening and
puzzle files exist, parse and contain rows. `cargo test --bin chess-trainer
starter` runs those checks; `cargo test --bin chess-trainer` covers each
component in its own module. Lichess is a trademark of Lichess.org; Chesstle
is not affiliated with or endorsed by Lichess.
