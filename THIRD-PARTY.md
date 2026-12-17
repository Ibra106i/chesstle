# Third-party notices

Chess Trainer itself is licensed under the GNU General Public License v3.0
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

No puzzle rows are bundled with the application. The Puzzles screen imports a
puzzle CSV that the user supplies, using the column format of the Lichess puzzle
database (PuzzleId, FEN, Moves, Rating, RatingDeviation, Popularity, NbPlays,
Themes, GameUrl, OpeningTags).

- Source: Lichess open puzzle database, https://database.lichess.org/#puzzles
- Licence: CC0 1.0 public domain dedication (the export is published as CC0)
- Date checked: 2026-12-17
- Build script: none, because nothing is downloaded or committed at build time.
  The importer parses whatever file the user opens and stores it in the local
  database; no data leaves the machine.

Demo screenshots and tests use three clearly labelled sample rows generated in
`src/data/demo.rs` and inline CSV fixtures, not Lichess content.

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
Unlicense or Zlib; run

```sh
cargo install cargo-license --locked
cargo license
```

to print the exact set for a given build. `Cargo.lock` pins the resolution, so
the report is reproducible.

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
  pipe. On platforms without a bundled build, Chess Trainer falls back to a
  Stockfish already installed on the machine.

## Assets still to come

Sound files are not part of this build. Any new dataset will be added to this
file with its source, licence, date and build script before it ships.
