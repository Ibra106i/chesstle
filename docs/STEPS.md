# Step ledger

One row per delivered step, with the evidence that proves it. Detailed QA
reports live in `docs/AUDIT.md`; decisions live in `docs/DECISIONS.md`; the
forward plan lives in `docs/PLAN.md`.

| Step | Features | Status | Evidence |
| --- | --- | --- | --- |
| 1 | F1 to F4 foundation, shell, profiles, schema, performance model | Complete | `docs/AUDIT.md` F1 to F4 |
| 2 | F3 chess core and board, Stockfish 19 UCI | Complete | `docs/AUDIT.md` F3, engine suites |
| 3 | F5 to F8 profiles, bot ladder, dynamic strength, calibration | Complete | `docs/AUDIT.md` F5 to F8 |
| 4 | F9 to F11 custom bots, gameplay controls, live evaluation | Complete | `docs/AUDIT.md` F9 to F11 |
| 5 | F12 to F14 classification, coach explanations, strictness | Complete | `docs/AUDIT.md` F12 to F14 |
| 6 | F15 to F17 game review, opening explorer, free board | Complete | `docs/AUDIT.md` F15 to F17 |
| 7 | F18 to F27 importers, sync, queue, storage, filters | Complete | `docs/AUDIT.md` F18 to F27 |
| Catalog | Game catalog addendum, one account per platform | Complete | D60 to D61, catalog tests |
| Design pass | Patterns 1 to 20, lint gate, Terms, Privacy | Complete | `docs/DESIGN_AUDIT.md` |
| 8 | F28 to F31 Insights, weakness report, player statistics, Screen 6 | Complete | `docs/AUDIT.md` Step 8 section, D81 to D85, 441 tests |
| 9 | Puzzles (F32, F33) and Openings: library/explorer (F39), line trainer (F40), repertoire builder (F41), offline opening tree pack (F50), shared SM-2 SRS | Openings complete; F32/F33 delivered in Step 11 | `docs/AUDIT.md` Step 9 Openings section and Step 11 section, D87 to D93, D100+ |
| 10 | Training and courses (F34 to F47): course format and creator (F42, F47), lesson player, auto-commentary (F46), Syzygy endgame drills (F45, F34), Learn hub | Complete | `docs/AUDIT.md` Step 10 section, D94 to D99, 538 tests |
| 11 | Puzzles (F32 Standard mode, F43 tactics curriculum, F54 mistake puzzles), player profile (F51), pathway generator (F52), Pathway Map (F53), re-profile and adapt (F55) | Complete; F33 Rush and Daily wait for Step 12 | `docs/AUDIT.md` Step 11 section, D100 to D109 |
| 12 | Remaining puzzles and training features (F33 Rush and Daily, others named by the route shells) | Not started | Step 12 text not supplied |

## Inputs missing for Steps 9 to 12

`PROMPT-BUNDLE.txt` ends at the Step 8 acceptance criteria, and no file in the
workspace carries the remaining Steps 9 to 12 text: there is no `docs/SPEC.md`,
no `design/` reference directory, and `artifacts/` has no reference
screenshots for Puzzles, Training, Pathway Map, Course Creator or Lesson
Player. The Step 9 openings specification, the Step 10 course, creator,
player, commentary, Syzygy and endgame drill text, and the Step 11 puzzle
pack, trainer, tactics curriculum, profile and pathway text were supplied
separately in working briefs and are delivered. Only the Step 12 text (F33
Rush and Daily puzzles and whatever else the remaining route shells name)
is still absent.

Until that text arrives, Phase 3 work is limited to what the briefs, the
existing schema and the route copy define. No behavior, scoring rule or screen
layout for the missing Step 12 features is inferred.

## Step 9 Openings delivered

Features F39 (opening library and explorer), F40 (line trainer), F41
(repertoire builder), F50 (offline opening tree pack tool) and the shared SM-2
scheduler replace the old Openings route shell in `Route::Training`.

- Offline pack: `assets/openings/lichess_2013-01.sqlite`, built by
  `tools/build_opening_pack.rs` from the CC0 Lichess 2013-01 standard rated
  month. Streaming counts over the first 24 plies, rating bands under 1400,
  1400 to 1900 and above 1900, minimum count 30, versioned metadata. The
  build command and provenance are in `THIRD-PARTY.md`.
- Library and explorer: the CC0 `chess-openings` TSVs compiled into the binary,
  replayed to UCI and Zobrist hashes on a worker, with exact move-order and
  transposition lookup, band filter, W-D-L bar, cached coach eval, ECO and name,
  and a single-action empty state when no pack is present.
- Repertoire builder: colour, family, nearest rating band by default, own move
  within 8 win percentage points, opponent replies covering at least 90% with
  at most four per position, depth 14 by default, flagged gaps, suggestions for
  reviewed book exits losing more than 10 win percentage points, background
  coach evaluations with progress and cache, PGN and `.course` stub export,
  and per-profile persistence.
- Line trainer and SRS: Learn, Drill and Test modes, hints costing recall
  quality in Drill, mixed lines and an optional timer in Test, coach-graded
  deviations (Playable, Inaccurate, Refuted with PV), failed lines due sooner,
  and the due counter. SM-2 keeps ease at 2.5 with a 1.3 floor, schedules 1 day
  then 6 days then interval times ease, maps wrong/hesitant/correct/easy to
  qualities 0/3/4/5, and makes failures due now with ease down 0.2.
- Screen and wiring: left tree, centre board, right due counter and line card;
  shortcuts registered in `shortcuts.rs`, the `?` sheet and Settings > Keyboard;
  Endgames labelled as a Step 10 shell; all database, file, parsing and engine
  work off the interface thread. Schema V8 adds the pack, library and eval
  cache tables and the SRS columns, with profile isolation tests.

Verification evidence is in the Step 9 Openings section of `docs/AUDIT.md` and
`docs/PERF.md`: 496 tests passed, clippy clean, design lint exit 0, perf
harness p99 5.012 ms for explore and 0.430 ms for drill.

## Step 10 Courses, auto-commentary and endgames delivered

Features F42 (course format and engine), F47 (course creator), the shared
Lesson Player, F46 (auto-commentary), F45/F34 (Syzygy manager and endgame
drills) and the Learn hub replace the Learn, Lesson Player and Course Creator
shells and the Endgames shell in Training.

- `.course` archive: zip with manifest, content SHA-256, annotated PGN
  lessons, quiz JSON and assets; validation rejects bad manifests, path
  traversal, duplicate names, symlinks, oversized entries and illegal lines;
  import and export are reversible; schema V9/V10 store courses, drafts and
  resume position per profile; a newer version keeps progress by lesson key.
- Lesson Player: all five lesson types on the shared board, step playback with
  comments and arrows, Find the move with any accepted answer, hint and
  explanation, Play it out against coach defences, Quiz with SM-2 review and
  resume where the learner left off.
- Course Creator: record lines, edit comments, arrows and highlights, build
  Find-the-move quizzes, reorder lessons, preview, validate, export, autosave
  drafts, insert generated notes and send a line to the line trainer.
- Auto-commentary: 20 themes including pawn structure, king safety and piece
  activity; short plain notes on eval swings over 15 win percentage points
  naming the idea and engine-preferred move.
- Endgames: Settings > Endgames downloads and verifies the optional 3 to 5
  piece Syzygy set with resume, SHA-256 check, delete and a `NOT VERIFIED`
  label; probing runs on workers with a cache and a clear install prompt when
  tables are missing; 11 verified drills in Convert the win and Defend the
  draw modes, with a Mistake for a WDL bucket drop and extra moves lost on
  wins; bundled endgame course seeded per profile; verification tool with a
  self-test that fails on a deliberately wrong definition.
- Learn hub: installed courses with progress, featured continue item, due
  reviews, expandable lessons, import and create entry points.

Verification evidence is in the Step 10 section of `docs/AUDIT.md` and
`docs/PERF.md`: 538 tests passed, clippy and fmt clean, design lint exit 0,
and perf p99 at or below 3.290 ms with lesson-step input to presented p99
2.864 ms.

## Step 11 Puzzles, tactics, profile and Pathway Map delivered

Features F32 (puzzle engine, Standard mode only), F43 (tactics curriculum),
F54 (personalised mistake puzzles), F51 (player profile), F52 (pathway
generator), F53 (Pathway Map) and F55 (re-profile and adapt) replace the
Puzzles and Pathway Map route shells. Rush and Daily puzzles (F33) wait for
Step 12, and the existing Insights `MistakePracticeRequest` handoff is now
consumed by the Puzzles screen.

- Puzzle pack: `tools/build_puzzle_pack.rs` streams the CC0 Lichess puzzle CSV
  (`.zst` or plain), filters popularity 80, plays 100 and deviation 90, balances
  by primary theme and 400-point rating band, and writes a standalone SQLite
  pack with the rating, theme and opening indexes plus metadata. The bundled
  starter pack at `assets/puzzles/lichess_db_puzzle.sqlite` keeps 300,000 of
  3,834,400 matched rows, is labelled `SAMPLE lichess_db_puzzle.csv.zst`, and
  imports on a worker on first visit. `--full` builds the complete pack. The
  source, licence and rebuild commands are in `THIRD-PARTY.md`.
- Puzzle engine (F32): unlimited offline puzzles filtered by theme, rating and
  opening tag; rating starts 1500 with an Elo update (K 32, 16 after 30
  attempts); selection stays within about 100 points of the user rating, weights
  themes at 2x where accuracy from `theme_accuracy_json` is weak, and avoids
  repeats for 30 days; the solution accepts the stored move or any move that
  checkmates, following the Lichess order (FEN is before the opponent's
  reply, `Moves[0]` is the opponent's move, solver moves alternate). Hint,
  solution, retry, next and streak, with `puzzle_attempts` and `puzzle_stats`
  recorded per profile.
- Tactics curriculum (F43): 21 original theme lessons in `content/tactics/`
  under 150 words each, expanded to four rating bands (under 1200, 1200 to 1600,
  1600 to 2000, 2000 plus) as 84 Read lessons in `chesstle-tactics`; a band is
  mastered at 80% accuracy over the last 20 attempts in that band (configurable)
  and unlocks the next; per-profile theme accuracy appears in Insights.
- Mistake puzzles (F54): when Insights sends a `MistakePracticeRequest` or the
  Pathway Map opens a Mistake node, the builder reads `review_moves` for the
  user's moves that lost at least 20 win percentage points, sets the puzzle
  before the mistake, and accepts the engine best move plus every move within 3
  win percentage points stored from MultiPV 3. It skips decided positions
  (under 10 or over 90 win percentage before the move), single-legal-move
  positions and duplicate position hashes, shows the source game, move number
  and date with Open in Review, and schedules reviews with the shared SM-2
  module. Generated puzzles persist and keep their SRS state on rebuild.
- Player profile (F51): `player_profile` aggregates reviewed games into
  openings by colour with score and accuracy, first move out of theory, first
  big evaluation drop, accuracy by phase, missed tactic themes mapped to Lichess
  theme names, endgame types and conversion, time-trouble behaviour and rating
  band, recomputed on a worker.
- Pathway generator (F52): `pathway_nodes` and `pathway_edges` hold a directed
  graph per account with Opening, Tactic, Mistake, Endgame and Middlegame
  nodes. Weakness is frequency times average win percentage lost times a
  recency weight with a 90-day half-life; the top 12 by default are linked with
  prerequisite edges (lesson before puzzles, line before test). Openings come
  from the most-played lines through the Step 9 repertoire builder, Tactic nodes
  use the F43 bands, Mistake nodes use F54, Endgame nodes appear only for
  types that occurred, and Middlegame nodes link to pawn-structure lessons that
  are flagged placeholders until Step 12 adds that content.
- Pathway Map (F53): a layered directed-graph layout drawn with a custom
  painter, virtualized so only visible nodes are painted, pan and zoom with
  mouse and keyboard, node states (locked, available, in progress, mastered,
  needs work), pinned and skipped markers, next recommended step panel and a
  details card; clicking a node opens its trainer (lesson, puzzle band, mistake
  session, endgame drill, opening line/test, or placeholder notice). Keyboard
  shortcuts are registered in `shortcuts.rs`, the `?` sheet and Settings >
  Keyboard. The screen opens under a second with 300 nodes in the perf fixture.
- Re-profile and adapt (F55): profile and path recompute after each sync and
  every 10 newly reviewed games, or on demand from Insights or the Pathway Map.
  Mastered nodes stay mastered, failed nodes return sooner, new weaknesses add
  nodes and old strengths fade; the path is automatic by default while pinned
  topics and skipped nodes survive regeneration.
- Schema V11 adds pack metadata and puzzle columns, `puzzle_profile`,
  `puzzle_band_mastery`, `mistake_puzzles`, pathway node keys and layers,
  `review_moves.alternatives` and the `player_profile` recompute counters, with
  profile isolation and adversarial file tests.

Verification evidence is in the Step 11 section of `docs/AUDIT.md` and
`docs/PERF.md`.

## Step 12 complete

- F33 Rush/Daily puzzle modes, F35 Vision trainer and blindfold Live Game, and
  F36 Theme Editor presets, live button states, asset pickers and JSON files
  are delivered (commits `e857cd1` and `fcac2c6`); their audit rows are in
  `docs/AUDIT.md`.
- F37 shortcut and usability completion: keyboard handlers for every sidebar
  screen, typed SAN/UCI entry on Live Game, the free review board and
  Endgames, and a table-vs-handler drift test; evidence in the Step 12 F37
  section of `docs/AUDIT.md` and D110.
- F38 engine version display and opt-in update: release check, checksum-verified
  download, staged install and rollback, with NOT VERIFIED on network/digest
  failures; evidence in the Step 12 F38 section of `docs/AUDIT.md` and D111.

- F44 middle-game curriculum: 15 original lessons over pawn structures,
  plans, piece activity, king safety and prophylaxis in the `chesstle-middlegame`
  course; Find the plan lessons are scored by the engine, lessons link to
  matching puzzles and openings, and Pathway middlegame nodes open the real
  lessons; evidence in the Step 12 F44 section of `docs/AUDIT.md` and D112.

- F48 Today daily plan: the Home dashboard opens with Today, building a daily
  session from capped due SRS items, next pathway nodes, a puzzle set on the
  weakest theme and one unreviewed game in 10, 20 or 40 minute boxes, with
  streak, per-module progress and idempotent SRS updates on completion; every
  action routes to its real screen. Evidence in the Step 12 F48 section of
  `docs/AUDIT.md` and D113.

- F49 starter content pack: opening tree pack and named opening lines, the
  300,000-row SAMPLE starter puzzle pack, 21 tactics themes across four bands,
  the verified endgame course and the 15-lesson middle-game course all ship
  and seed offline; `content/README.md` lists every source and licence, and
  `learn::starter` verifies the bundle and a fresh profile. Evidence in the
  Step 12 F49 section of `docs/AUDIT.md` and D114.

- Release pipeline and artefacts: `build.rs` version stamp (`<cargo
  version>+<git short sha7>`), `src/version.rs` (`--version`, Settings About),
  `scripts/make_notices.py` build-time THIRD-PARTY notices,
  `scripts/fetch_stockfish.py`, `scripts/package.py` and
  `.github/workflows/release.yml`. The Linux portable tar.gz, deb and AppImage
  were built locally from commit `79a66c8` (stamp `0.1.0+79a66c8`) and
  extracted and checked; Windows and macOS artefacts are NOT VERIFIED on this
  host. Evidence and the final F1 to F55 table are in `docs/AUDIT.md` and D115.

Step 12 is complete and the final regression is recorded: full test suite
(635 main-binary tests including adversarial tests plus 18 tool tests),
clippy `-D warnings`, fmt, design lint and release build, with p99 under
16.7 ms for every measured scenario in `docs/PERF.md`.

## Phase 3 rules

The eight Phase 3 rules supplied with the Phase 3 brief are recorded as D86 and
apply to every new work package: threading, responsiveness, UI tokens,
shortcuts, migrations with profile isolation, content licensing, quality gates,
and per-step reporting.
