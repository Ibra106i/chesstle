# Third-party notices

Chesstle itself is licensed under the GNU General Public License v3.0
(see `LICENSE`). This file lists everything the app ships or drives that comes
from someone else, with the licence it arrives under.

## Bundled assets

### Inter

- Files: `assets/fonts/Inter-Regular.ttf`, `Inter-Medium.ttf`, `Inter-SemiBold.ttf`
- Copyright: 2016-2024 Rasmus Andersson <https://rsms.me/inter/>
- Licence: SIL Open Font License 1.1: full text in `assets/fonts/licenses/OFL-1.1.txt`

### JetBrains Mono

- Files: `assets/fonts/JetBrainsMono-Regular.ttf`, `JetBrainsMono-Medium.ttf`
- Copyright: 2019-2023 The JetBrains Mono Project Authors <https://www.jetbrains.com/lp/mono/>
- Licence: SIL Open Font License 1.1: full text in `assets/fonts/licenses/OFL-1.1.txt`

The OFL permits bundling these fonts with the application and embedding them in
the binary, provided the fonts are not sold on their own and the copyright and
licence notices travel with them. Both notices and the licence text live in this
directory, so they ship with every source release and installer.

### Cburnett chess pieces

- Files: `assets/pieces/cburnett/*.svg` (all twelve pieces)
- Author: Colin M.L. Burnett
- Source: the `pychess` Debian package, which ships the Cburnett set used by
  XBoard, GNOME Chess and Lichess
- Licence: GPL-3.0-or-later: compatible with this application's GPL-3.0
- The SVGs are embedded in the binary with `include_str!` and rasterised at
  runtime by resvg; no artwork is fetched at run time.

## Puzzle data

### Bundled puzzle pack

- File: `assets/puzzles/lichess_db_puzzle.sqlite` (88 MB), imported into the
  active profile database on the first visit to Puzzles, on a worker thread.
- Source: the Lichess open puzzle database,
  <https://database.lichess.org/lichess_db_puzzle.csv.zst>
  (`PuzzleId, FEN, Moves, Rating, RatingDeviation, Popularity, NbPlays, Themes,
  GameUrl, OpeningTags`), downloaded 2026-12-17.
- Licence: CC0 1.0 public domain dedication (the export is published as CC0).
- Filter (the brief's defaults): `Popularity >= 80`, `NbPlays >= 100`,
  `RatingDeviation <= 90`, then balanced by primary theme and 400-point rating
  band. 3,834,400 rows matched the filter; the bundled starter pack keeps
  300,000 of them across ratings 400 to 2997.
- Label: the pack metadata labels it `SAMPLE lichess_db_puzzle.csv.zst`, and
  the Puzzles screen shows that label with the bundled counts. A full pack
  built with `--full` from a file named `lichess_db_puzzle.csv[.zst]` drops
  the prefix and is labelled with just that file name; any partial pack
  (`--limit N`) is always prefixed `SAMPLE`.
- Build script: `tools/build_puzzle_pack.rs`, a standalone two-pass streaming
  CLI. Rebuild the starter pack or a full pack with:

  ```sh
  cargo build --release --bin build_puzzle_pack
  ./target/release/build_puzzle_pack lichess_db_puzzle.csv.zst \
    assets/puzzles/lichess_db_puzzle.sqlite --limit 300000
  # full pack: same command with --full
  ```

  The builder accepts the `.zst` download or an uncompressed `.csv`, writes a
  standalone SQLite file with the `puzzles` table, the rating, theme and
  opening indexes, and a `puzzle_pack_meta` row recording source, limits and
  counts. The app reads that metadata to show the pack label and version.

Users can still import other files in the same CSV format; nothing is
downloaded at build or first-run time. Demo screenshots and tests use three
clearly labelled sample rows generated in `src/data/demo.rs` and inline CSV
fixtures, not Lichess content.

### Tactics curriculum

`content/tactics/*.md` holds 21 authored lessons, one for each Lichess puzzle
theme, with a short explanation under 150 words and per-band focus notes. The
lesson text is original to Chesstle and licensed CC BY-NC-SA 4.0 like the rest
of the learning content; the theme names and their Lichess identifiers are
facts from the Lichess puzzle database's published theme list, not copied text.
`src/learn/tactics.rs` compiles the files into the `chesstle-tactics` course
(84 Read lessons: four rating bands per theme) and seeds it into each profile
once, in the Step 10 course format.

Lichess is a trademark of Lichess.org; the app is not affiliated with or
endorsed by Lichess.

### Middle-game curriculum

`content/middlegame/*.md` holds 15 authored lessons on pawn structures,
plans, piece activity, king safety and prophylaxis. The text is original to
Chesstle and licensed CC-BY-4.0 like the bundled mid-game course in
`chesstle-middlegame`; `src/learn/middlegame.rs` compiles the files into the
course and seeds it once per profile.

## Starter content overview

[`content/README.md`](content/README.md) lists every starter-pack component
(courses, opening library, opening tree pack and starter puzzle pack) with its
source, licence, shipped file and verification entry point.

## Opening data

The Opening Trainer ships two CC0 opening datasets. Neither contains user
data.

### chess-openings TSV library

- Files: `assets/openings/a.tsv`, `b.tsv`, `c.tsv`, `d.tsv`, `e.tsv`
- Source: the Lichess `chess-openings` repository, <https://github.com/lichess-org/chess-openings>
- Licence: CC0 1.0 public domain dedication
- Date checked: 2026-12-17
- Build script: none. The five TSV files are committed verbatim and compiled
  into the binary with `include_str!`; `learn::library::parse_tsv` replays each
  SAN line into UCI moves and a Zobrist hash on a worker at first use, and
  `learn::library::tests::embedded_library_loads_cleanly` verifies every shipped
  row on every test run.

### Lichess monthly opening tree pack

- File: `assets/openings/lichess_2013-01.sqlite` (pack format version 1)
- Source: the Lichess open database standard rated PGN for 2013-01,
  <https://database.lichess.org/#standard_games> (`lichess_db_standard_rated_2013-01.pgn.zst`)
- Licence: CC0 1.0 public domain dedication
- Date built: 2026-12-17
- Build script: `tools/build_opening_pack.rs` (binary target
  `build_opening_pack`). Rebuild with:

  ```sh
  ./target/release/build_opening_pack /path/to/lichess_db_standard_rated_2013-01.pgn.zst \
    assets/openings/lichess_2013-01.sqlite --min-count 30
  ```

- Metadata stored in the pack and shown by the app: source file
  `lichess_db_standard_rated_2013-01.pgn.zst`, 121,332 standard rated games
  seen and included, first 24 plies counted, minimum count 30, 1,703 positions
  and 3,301 moves kept, 1,860,587 moves pruned below the threshold, rating bands
  under 1400, 1400 to 1900 and above 1900.
- Provenance limit: the shipped pack covers one calendar month of rated
  standard games. Its counts are real observations for that month and are
  labelled with the source file and build date. It is a sample tree and is not
  claimed to represent all Lichess history. The app never extrapolates
  positions or counts below the minimum threshold.

## Endgame tablebases (Syzygy)

The Endgames tab and the bundled endgame course can use Ronald de Man's
Syzygy endgame tablebases. They are not bundled with the application; the user
chooses in Settings > Endgames whether to download them.

- Source: the Lichess tablebase mirror at
  <https://tablebase.lichess.ovh/tables/standard/> (`bytes.tsv`, `sha256` and
  `download.txt` list every 3-5 piece file; the base URL is configurable in
  Settings > Endgames).
- Licence: CC0 1.0 public domain dedication.
- Date checked: 2026-12-17.
- Scope: the app offers only files with at most 5 pieces (`.rtbw` and `.rtbz`),
  290 files totalling 983,957,920 bytes at the date checked. Every file is
  downloaded to a `.part` file with HTTP Range resume, checked against the
  published size and SHA-256 before it is kept, and listed in
  `.verified.json`. A file or set that fails verification is labelled
  `NOT VERIFIED` and is never used for probing.
- Test fixture: `tests/fixtures/syzygy-3/` commits the five 3-piece stems
  `KQvK`, `KRvK`, `KBvK`, `KNvK` and `KPvK` (`.rtbw` and `.rtbz`, 80 to 272
  bytes each) so `learn::syzygy` tests can probe known positions without a
  network or a 1 GB download. Rebuild it with `tools/fetch_syzygy_fixture.sh`,
  which fetches those five stems from the same CC0 mirror.
- Verification tool: `tools/verify_endgames.rs` (binary
  `verify_endgames`) replays every definition in `src/learn/endgames.rs`
  against a real tablebase directory with `--tables <dir>`, and `--self-test`
  proves it fails when given a deliberately wrong definition.

### Bundled endgame curriculum

`src/learn/curriculum.rs` builds the course `chesstle-endgames` in code from
the eleven drill definitions in `src/learn/endgames.rs` plus one authored
intro lesson. The positions are standard chess endgame theory, and the lesson
text and drill definitions were written for Chesstle; no third-party course
file is bundled or downloaded. The course is seeded into each profile once and
plays in the Lesson Player like any imported `.course`.

## Rust crates

Every crate compiled into the binary is declared in `Cargo.toml` with its
upstream version. Their licences are MIT, Apache-2.0, BSD-3-Clause, MPL-2.0,
Unlicense or Zlib; the exact per-crate name, version, author, licence and link
for every package in `Cargo.lock` is generated into `docs/CREDITS.md` and
`assets/credits/manifest.json` (bundled into the app and shown under Settings >
Credits) by:

```sh
python3 scripts/make_credits.py
```

`Cargo.lock` pins the resolution, so the report is reproducible. Re-run the
script after any dependency change so the bundled manifest stays complete.

egui, eframe and epaint are MIT or Apache-2.0, dual-licensed.

## External programs

### Stockfish 19

- Bundled binary: `assets/engine/linux-x86-64/stockfish` (99 MB), the official
  `stockfish-linux-x86-64-universal` build from the Stockfish 19 release.
- Licence: GPL-3.0. The licence text ships as
  `assets/engine/linux-x86-64/Copying.txt` and the authors as `AUTHORS`.
- Complete corresponding source: the upstream project at the matching release,
  <https://github.com/official-stockfish/Stockfish/tree/sf_19>. The binary is
  redistributed unmodified, so that tag is the exact source for this build.
- It runs as a separate process and is driven over the UCI text protocol on a
  pipe. On platforms without a bundled build, Chesstle falls back to a
  Stockfish already installed on the machine.

## Sounds and icons

No third-party audio files or icon fonts are bundled. Move, capture, check and
alert sounds are generated as short WAV files in code by `src/sound.rs` and are
covered by Chesstle's GPL-3.0 licence. The interface icons and brand mark in
`assets/icons` are bespoke work for Chesstle under the same licence. Every
third-party component, including all 44 Lichess piece sets and 27 board themes,
is listed with its author, licence and link in `assets/credits/manifest.json`
and `docs/CREDITS.md`, and shown in-app under Settings > Credits.

## Assets still to come

Any new dataset or bundled asset will be added to `scripts/make_credits.py`
(with source, licence, date and build script) before it ships, so the manifest
and credits screen stay complete.
