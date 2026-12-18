# Chesstle implementation plan: remaining phases

Status: Steps 1 to 12 complete and released. Step 12 delivered F33 Rush and
Daily puzzles, F35 Vision trainer and blindfold, F36 Theme Editor, F37 shortcut
completion, F44 middle-game curriculum, F48 Today daily plan, F49 starter
content pack, the release pipeline and the final F1 to F55 regression table.
As of the final regression `cargo test` reports 635 passed in the main binary
including adversarial tests, plus 18 tool tests (653 total across all targets),
0 failed, 0 ignored, `cargo clippy --all-targets -- -D warnings` and
`cargo fmt --check` are clean, `python3 scripts/design_lint.py` exits 0 with 0
failures, and the release build succeeds. Earlier phases (Steps 1 to 11) are
recorded in `docs/AUDIT.md` and `docs/DECISIONS.md` (D1 to D114); release
workflow and Linux artefacts are in D115.

This document remains the single plan and record for Steps 8 to 12. Step 8/12
(F28 to F31) is covered in executable detail; the Phase 3 record covers Steps
9 to 12 (delivered).

## 1. Scope and hard constraints

### 1.1 Spec coverage

| Phase | Features | Status |
| --- | --- | --- |
| Steps 1 to 7 | F1 to F27 | Complete and audited |
| Game Catalog addendum | catalog, one account per platform | Complete |
| Design pass | patterns 1 to 20, lint gate, Terms, Privacy | Complete |
| Step 8/12 | F28 to F31, Screen 6 | Complete (D81 to D85), 441 tests passing |
| Step 9 | F32, F33, F39, F40, F41, F50 | Complete: openings F39/F40/F41/F50 (D87 to D93), F33 in Step 12 |
| Step 10 | F34, F42, F45, F46, F47, Learn hub | Complete (D94 to D99), 538 tests passing |
| Step 11 | F32, F43, F51, F52, F53, F54, F55 | Complete (D100 to D109) |
| Step 12 | F33, F35, F36, F37, F38, F44, F48, F49, release | Complete (D110 to D115), final regression and F1 to F55 table in `docs/AUDIT.md` |

`PROMPT-BUNDLE.txt` ends at the Step 8 acceptance criteria; Steps 9 to 12
were supplied separately and are delivered. The route shells for Puzzles,
Training, Learning Home, Pathway Map, Course Creator, Lesson Player and Theme
Editor have all been replaced by working screens. No feature details for F32
to F55 were inferred beyond the supplied texts.

### 1.2 Rules that every work package must keep

1. Every displayed figure is derived from persisted rows (`games`, `reviews`,
   `review_moves`, `account_ratings`, `profiles`) or from replaying stored PGN.
   No fabricated values, no random demo numbers in normal runs, no invented
   masters data.
2. Empty and insufficient-data states explain what is needed. A missing series
   is omitted with a reason, never padded or estimated.
3. Rating series from different platforms are never merged into one unlabeled
   line. The selected source is named on the chart and in the table.
4. Each change is committed separately, keeps existing tests passing without
   weakening them, and appends its decision to `docs/DECISIONS.md` (next free
   IDs start after D80).
5. Design gate: `python3 scripts/design_lint.py` must exit 0. No em dashes or
   sentence en dashes in code, docs or copy; no pictographs or emoji; no pure
   white; no gradients, glow, shadows or hover/visibility animation; radius
   scale 0/2/4/6/8 only; no neon tokens; plain descriptive copy. Charts use
   neutral `text` / `text_dim` / `glass_border` tokens, with `good` / `warn` /
   `bad` only for semantic results. Accent stays on primary actions, focus and
   selection.
6. Chart values must also be available as text: every chart card renders an
   accessible summary and a expandable or adjacent data table built from the
   same serialisable points. Interactive controls are normal egui focusable
   widgets, not pointer-only painted hot zones. Arrow/Enter/Space/Tab
   navigation works on filters, weakness rows and `Open in review` actions.
7. Blocking database and PGN work runs through `Db` queries and existing
   `App::db_job` worker pattern, never on the interface thread inside draw.
   Follow `ui_thread_guard!` rules.
8. No ignored tests (`D57`). No blanket `#[allow]` (`D56`). Targeted
   allowances need a one-line reason at the site.
9. Local app data is not deleted or reset by these work packages.

## 2. Data model decisions

### 2.1 Review themes persistence (schema V7)

`review_moves` currently stores classification, centipawns, win loss, accuracy,
best move and the joined comment, but the structured `commentary::Theme`
observations computed at review time are dropped. The weakness report needs
real theme counts, and re-parsing comment prose would be brittle.

Decision: bump `SCHEMA_VERSION` to 7 and add `themes TEXT` to `review_moves`
through a `V7` migration. The column stores comma-separated stable theme keys
in priority order, derived from `commentary::Note.observations`. Add
`Theme::key()` and `Theme::from_key()` beside `Theme::label()`. Thread
`themes: Option<&str>` through `ReviewMoveInput`, persist and read it in
`save_review` / `review_moves`, and expose `StoredReviewMove.themes: Vec<Theme>`.
Rows saved before V7 read as an empty list; the weakness report marks them as
"no theme data stored" instead of guessing from comments.

Writers to update: `src/review/pipeline.rs` (`ReviewRun::persist`),
`src/review/coach.rs` test helper, `src/ui/screens/live_game.rs` live coach
persistence, `src/data/demo.rs`, `src/data/mod.rs` tests, and the
`StoredReviewMove` test literal in `src/ui/screens/game_review.rs`. All
constructors are covered by tests that save and reload themes.

### 2.2 Local game metadata

`Db::save_game` inserts `platform = 'local'` rows but leaves the V4 columns
`time_class` and `player_colour` NULL. Insights must show White/Black
performance and performance by time control for in-app games too.

Decision: extend `NewGame` with `time_class: Option<&str>` and
`player_colour: Option<&str>` and write both columns in `save_game`. The live
game save path fills them from `LiveGameState` and its `TimeControl`; imported
rows already populate them. Existing constructors in tests and `demo.rs` are
updated with explicit values or `None`. Games whose metadata is genuinely
unknown stay unknown and are grouped under "Unknown" with an explanation.

### 2.3 Phase split for accuracy and endgame types

Phase accuracy must use actual reviewed moves and stored positions. The
analytics layer replays the stored PGN once per reviewed game with
`chess_core` / `shakmaty` and assigns each ply:

- Opening: plies inside the shipped ECO theory depth returned by
  `learn::options::theory_depth(&ucis)`, with a minimum of the first 8 plies
  when no shipped line is followed, capped at the game's length.
- Endgame: after the first ply where neither side has a queen and the combined
  non-pawn, non-king material is at or below 12 points (Q=9, R=5, B/N=3).
- Middlegame: every ply between the opening boundary and the endgame boundary.

Only moves the active profile actually played (ply parity from `player_colour`,
with a clear fallback for rows without a stored colour) contribute to player
phase accuracy. Ending phase accuracy is the mean of stored per-move accuracy
values; when a move has no accuracy value it is excluded and the sample count
is shown. The same replay classifies each game's endgame material signature as
Pawn, Rook, Minor piece, Queen or Mixed. The split is stated in the Insights
UI and in `docs/DECISIONS.md`.

### 2.4 Opening repertoire metrics

For each player-colour repertoire view, group the filtered games by recognised
opening name (`learn::options::identify` over the stored PGN move order, with
the stored `games.opening` column as fallback label):

- games played, score (wins plus half draws divided by games), average player
  accuracy from stored reviews;
- first move that leaves theory: first player move at or after
  `theory_depth` that is not covered by a shipped line, with SAN and ply;
- first move where evaluation begins to fall: first player move whose stored
  classification is Inaccuracy, Mistake, Miss or Blunder, or when that row has
  no classification, the first player move with stored `win_loss >= 0.05`; SAN
  and ply are kept. When no reviewed moves exist the field says "not reviewed".

The local opening tree means the shipped ECO table plus the profile's stored
games, matching `src/learn/options.rs`. No external opening database is added.

### 2.5 Weakness report sources

Each weakness bucket carries source references that resolve to a stored game
and ply, never to synthetic examples:

| Bucket | Source |
| --- | --- |
| Most common mistakes | `review_moves.classification` on player problem moves, count plus total `win_loss` |
| Tactical themes missed | V7 `review_moves.themes` themes on player problem moves |
| Endgame types | phase replay material signature plus player results and problem moves in those games |
| Time-trouble performance | PGN `Termination` timeout labels from stored games, plus stored `TimeTrouble` themes when present; otherwise an explicit empty state naming the missing clock data |
| Accuracy by phase | section 2.3 computation |
| Recurring positional weaknesses | positional themes (WeakKing, DoubledPawns, IsolatedPawn, PassedPawn, BadBishop, OpenFile, DevelopmentLead) from V7 themes on player problem moves |

Every row exposes at least one source `(game_id, ply)` and the UI turns it
into an `Open in review` action.

### 2.6 Practice My Mistakes interface (F31)

The Insights screen builds a `MistakePracticeRequest` from actual stored player
problem moves in the current filter: ordered by win loss descending, capped at
a documented constant (for example 30), each item carrying game id, ply, SAN,
classification and primary theme. A pending request lives on `App`
(`mistake_request: Option<MistakePracticeRequest>`), and the Insights entry
point sets it and navigates to `Route::Puzzles`. The Puzzles shell renders the
prepared session summary (count, source games, themes) and states that the
solving session arrives with Step 11 F54. Step 11 replaces the shell body
without changing the Insights button or the request type. When no reviewed
problem moves exist the button explains what is needed and stays disabled.

## 3. Public interfaces and file ownership

Work packages are split so concurrent agents never edit the same file. Each
agent leaves changes uncommitted for review; commits are made one package at a
time after tests and lint pass.

### 3.1 WP0 Foundation (subagent A) - DONE, `57e5508`

Owns: `src/data/mod.rs`, `src/review/commentary.rs`, `src/review/pipeline.rs`,
`src/review/coach.rs`, `src/data/demo.rs`, `src/ui/screens/live_game.rs`,
`src/ui/screens/game_review.rs` (only the `StoredReviewMove` test literal).

Deliverables: section 2.1 and 2.2, schema V7, tests covering migration from
V6, theme round-trip and replacement on re-save, local game metadata fields,
and all existing tests still green.

### 3.2 WP1 Analytics engine (subagent B) - DONE, `5c3faee`

Owns: new `src/data/analytics.rs` and its module tests. The `pub mod analytics;`
registration in `src/data/mod.rs` is added before launch and is not edited by B.

Deliverables: read-only queries and aggregation for F28 to F31 over the active
profile:

- filter types (`PlatformFilter::{Combined, ChessCom, Lichess, InApp}`,
  inclusive `DateRange` over `COALESCE(played_at, imported_at)`, active profile);
- overall totals, win/draw/loss breakdown, White/Black split, time-control
  split, opening split;
- rating history series per platform and category from `account_ratings` plus
  labeled in-app series when rated local rows exist; combined view keeps
  ratings unmerged;
- per-reviewed-game accuracy trend and phase accuracy;
- weakness report with source refs for every bucket;
- White and Black repertoire views with theory exit and evaluation-fall moves;
- mistake source list and `MistakePracticeRequest`.

All aggregate types are public, `Clone + Debug + PartialEq` where practical,
serialisable to plain text tables, and documented. Tests use in-memory DB
fixtures covering platform filtering, date boundaries, empty states, profile
isolation, phase split, source references and no cross-platform rating mixing.

### 3.3 WP2 Review deep link (subagent C) - DONE, `b2406bd`

Owns: `src/ui/screens/game_review.rs` excluding the WP0 literal, which lands
before this package starts.

Deliverables: `ReviewScreen::open_at(app, game_id, ply)` plus a
`jump_to_ply: Option<usize>` field applied when the stored view or run view
becomes available, clamped to `last_ply`, clearing autoplay and board state.
Tests prove clicking a weakness source navigates to `Route::GameReview` with
the selected game and ply, including clamp beyond the last ply. Keyboard and
focus handling remains standard egui button activation.

### 3.4 WP3 Insights screen and charts (subagent D) - DONE, `e093d85`

Owns: new `src/ui/screens/insights.rs` (charts may live inside this file or in
new files under `src/ui/screens/insights/`), `src/ui/mod.rs` only if a new
shared chart module is added, `src/ui/screens/mod.rs`, `src/app/mod.rs`
(`insights: InsightsUi`, `mistake_request`, test support, profile switch
invalidation), `src/app/shell.rs` (route dispatch), `src/ui/screens/stub.rs`
(remove Insights from the shell and update its test expectations).

Depends on WP1 and WP2 APIs. Deliverables: full Screen 6 layout matching the
reference structure, platform toggle, date range presets plus custom range,
profile label and active-profile scoping, stat cards and charts for rating
history, accuracy trend, win/loss, White/Black, time control, openings, phase
accuracy, weakness report with source links, White/Black repertoire views, and
the prominent Practice My Mistakes entry. Charts are custom egui painter
drawings with flat theme tokens, no gradients or animations, keyboard reachable
controls, text summaries and data tables, loading and error states, empty
states naming the missing data. Add focused tests for state, filtering,
navigation and mistake request handoff. Remove stale Insights stub copy and
keep the stub spec test passing for remaining routes.

### 3.5 WP4 Verification and documentation (main agent) - DONE, this commit

Owns: `docs/DECISIONS.md` additions, `docs/AUDIT.md` Step 8 section,
`docs/PLAN.md` status updates, `tests/adversarial/` additions if needed.
Verification: `cargo test --bin chess-trainer` (441 passed, 0 failed, 0
ignored), `cargo clippy --all-targets -- -D warnings` (clean),
`python3 scripts/design_lint.py` (exit 0, total failures 0), release build
(succeeded), and fresh deterministic demo captures for Insights and Puzzles
copied to `docs/media/insights.png` and `docs/media/puzzles.png`. Decisions
D81 to D84 were recorded with their packages and D85 records this verification
and its honest limits.

## 4. Execution order

1. Write this plan and register the analytics module hook. Done (`df29a9d`).
2. Launch WP0 foundation, review and commit after tests. Done (`57e5508`).
3. Launch WP1 analytics and WP2 deep link in parallel, review and commit. Done
   (`5c3faee`, `b2406bd`).
4. Launch WP3 Insights UI against the merged APIs, review and commit. Done
   (`e093d85`).
5. Run WP4 verification, design lint, clippy, full test suite and docs. Done
   in this commit.
6. Report Step 8 status to the owner and request the missing Steps 9 to 12 spec
   text before starting Phase 3. Next action.

## 5. Acceptance map for Step 8

| Requirement | Covered by | Evidence |
| --- | --- | --- |
| F28 stat cards: rating history, accuracy trend, win/loss, White, Black, time control, opening | WP1 queries, WP3 cards and charts | Analytics unit tests plus screen state tests |
| Platform toggle Chess.com, Lichess, in-app, combined | WP1 `PlatformFilter`, WP3 segmented control | Filter tests including local games and a persisted-row screen test |
| Profile and date filtering on every chart | WP1 profile scoping and `DateRange`, WP3 controls | Inclusive custom boundary tests, presets, and platform filter tests |
| Genuine records only, empty states | WP1 queries and WP3 empty states | No synthetic data; headless draw on an empty app and a persisted fixture |
| Rating history never mixes platforms unlabeled | WP1 series separation, WP3 source label | Test that combined rating series stay unmerged |
| Phase accuracy from actual reviewed moves | WP1 replay phase split | Fixture with known phases and stored accuracy |
| F29 weakness report with game/position links | WP1 weakness sources, WP2 deep link, WP3 buttons | Navigation test sets route, game id and ply; clamp and pending-jump tests in WP2 |
| F29 time-trouble and positional weaknesses | WP1 timeout/theme aggregation | Fixture test and empty state test |
| F30 White/Black repertoire views | WP1 repertoire report, WP3 tabs | Tests for both colours, score, accuracy, exits and declines |
| F31 Practice My Mistakes entry | WP1 request type, WP3 entry point, App request, Puzzles shell summary | Test of request contents, navigation and Puzzles shell draw; documented Step 11 F54 seam |
| Accessibility and keyboard | WP3 standard widgets, chart summaries and tables | Focus/keyboard tests where headless egui supports them; manual note |
| Design gate and docs | all packages plus WP4 | design_lint exit 0, clippy clean, 441 tests passing, D81 to D85 |

## 6. Phase 3: Steps 9 to 12 (F32 to F55)

Status: Steps 9, 10, 11 and 12 delivered. The Step 9 openings brief (F39, F40,
F41, F50 and shared SM-2 SRS), the Step 10 brief (F42, F47, F46, F45, F34 and
the Learn hub), the Step 11 brief (puzzle pack and F32 Standard mode, F43,
F51, F52, F53, F54, F55) and the Step 12 brief (F33 Rush and Daily, F35
Vision and blindfold, F36 Theme Editor, F37 shortcuts, F38 engine updates,
F44 middle-game curriculum, F48 Today plan, F49 starter content pack and the
release pipeline) were supplied separately and are done. No scoring rule,
screen layout or acceptance criterion was invented beyond the supplied
texts.

Work packages:

| WP | Scope | Status |
| --- | --- | --- |
| WP5 Puzzle bank and attempt storage | `src/data/puzzles.rs`: parse the published puzzle CSV, write the existing `puzzles` table in bounded batches, read back by id and by rating/theme index without loading the bank, record per-profile `puzzle_attempts` and fold them into `puzzle_stats` per theme, with profile isolation tests. No rating algorithm and no UI. | Done (D87) |
| WP6 Puzzle trainer interface (F32, F33) | Solving flow, board interaction, theme practice, per-profile ratings and streaks. | Done: F32 Standard mode (D102), F33 Rush and Daily in Step 12 |
| WP7 Training (F39, F40, F41, F50) | Offline opening tree pack builder, CC0 opening library and explorer, repertoire builder, line trainer, shared SM-2 SRS and the Openings workspace on `Route::Training`; Endgames labelled for Step 10. | Done (D88 to D93) |
| WP8 Courses and endgames (F34, F42, F45, F46, F47) | `.course` archive format, course creator, lesson player, auto-commentary, Syzygy manager and endgame drills, bundled curriculum and Learn hub. | Done (D94 to D99) |
| WP9 Pathway and mistake puzzles (F51 to F55) | Dependency graph over `pathway_nodes`, `pathway_edges`; F54 consumes the Step 8 `MistakePracticeRequest`. | Done (D100 to D109) |

WP5 was the first package that could be built without inventing behavior: every
column it writes already exists in schema V1, the puzzle format is the published
Lichess format with its own semantics, and the route copy already states that
the set is imported into the `puzzles` table. WP7 was then specified in the
Step 9 openings brief and delivered as follows.

### 6.1 Step 9 Openings (WP7, F39 F40 F41 F50)

| Deliverable | Implementation | Evidence |
| --- | --- | --- |
| F50 offline opening tree tool | `src/learn/opening_pack.rs` (shared format and streaming collector), `tools/build_opening_pack.rs`, `assets/openings/lichess_2013-01.sqlite`, rebuild command in `THIRD-PARTY.md` | 5 pack unit tests; pack built from 121,332 standard rated 2013-01 games, 24 plies, bands under 1400 / 1400 to 1900 / above 1900, minimum count 30, 1,703 positions and 3,301 moves kept |
| F39 library and explorer | CC0 `assets/openings/a.tsv` to `e.tsv` embedded via `include_str!`, `src/learn/library.rs` index with SAN to UCI and Zobrist replay, `src/data/openings.rs` import, explorer queries, eval cache, `src/ui/screens/training.rs` Explore workspace | 4 library tests including transposition lookup and a sub-50 ms lookup test; pack import rejects missing, wrong-version and tampered files while preserving the existing pack; eval cache round-trip and malformed JSON fallback; worker seeding on file-backed databases with regression test |
| F41 repertoire builder | `src/learn/repertoire.rs` pure builder, suggestions and PGN / `.course` stub export; Build workspace and background eval queue in `training.rs` | 8 repertoire tests covering the 8 point own margin, 90% coverage with four reply cap, depth 14, deterministic tree, gaps, nearest band, 10 point suggestion threshold and exports |
| Shared SM-2 SRS | `src/learn/srs.rs`; schema V8 SRS columns on `lesson_progress` and `repertoire_lines`; storage in `src/data/openings.rs` | 9 SRS tests including 1 and 6 day intervals, ease floor, failure due now, leap day, overdue and backwards clock, clamped stored values; profile isolation tests for repertoire lines and lesson progress |
| F40 line trainer | `src/learn/trainer.rs` Learn, Drill, Test state machine and deviation verdicts; Train workspace, session shortcuts, timer and due counter in `training.rs` | 10 trainer tests including hint quality, mixed Test order, wrong move due now, verdict thresholds, SAN-replayed verdict fixture, timer expiry and Playable continuation; screen draw and PV SAN tests |
| Screen, shortcuts and gates | Left tree / centre board / right line card on `Route::Training`, Endgames Step 10 shell, `shortcuts.rs` and `?` sheet and Settings > Keyboard entries; all jobs on workers | `docs/AUDIT.md` Step 9 section; `docs/PERF.md` Step 9 section; 496 tests, clippy clean, design lint exit 0 |

Execution order was: F50 pack format and builder and shipped sample pack; F39
library, schema V8, pack import, explorer and Learn/Explore screen; F41
repertoire builder and SM-2 storage; F40 trainer state machine and full
session UI; docs and verification. The harness readiness fix keeps pending
worker jobs across polls and adds scenarios `training_explore`,
`training_drill` and `latency_training_step`.

### 6.2 Step 10 Courses, auto-commentary and endgames (WP8, F34 F42 F45 F46 F47)

| Deliverable | Implementation | Evidence |
| --- | --- | --- |
| F42 course format and storage | `src/learn/course.rs` zip manifest, SHA-256 content hash, annotated PGN lessons, quiz JSON and assets; validation and replay; schema V9/V10 and `src/data/courses.rs` profile-scoped store with progress-preserving upgrade | Zip round trip, malformed and malicious archive tests, upgrade keeping progress test, profile isolation tests; v4 migration fixture covers the new schema objects |
| F42/F47 Lesson Player | `src/learn/player.rs` pure session for Read, Watch the line, Find the move, Play it out and Quiz; `src/ui/screens/lesson.rs` board, coach defence jobs, SM-2 grading and resume position; shortcuts registered | 8 player tests; screen tests; `latency_lesson_step` p99 2.875 ms and input to presented p99 2.864 ms |
| F47 Course Creator | `src/ui/screens/creator.rs` draft autosave, line recording, comments, arrows, highlights, Find-the-move quizzes, reorder, preview, validate, export and trainer handoff | `three_lesson_course_export_delete_reimport_and_play` builds a Read/FindMove/Quiz course, exports, deletes, re-imports and plays it |
| F46 auto-commentary | `src/review/commentary.rs` 20 themes including pawn structure, king safety and piece activity; `generated_comment` at a 15 win percentage point swing | 11 commentary tests with SAN-replayed fixtures; creator inserts notes as editable comments |
| F45 Syzygy manager and prober | `src/learn/syzygy.rs` plan for 5 pieces or fewer, resumable `.part` downloads, SHA-256 verification, delete, `NOT VERIFIED`, worker `Prober` with cache and install prompt; Settings > Endgames | Plan parsing, status label, probe cache and missing-table prompt tests; known 3-piece positions checked against the committed fixture |
| F34 endgame drills and curriculum | `src/learn/endgames.rs` 11 verified drills in Convert the win and Defend the draw modes; `judge_move` WDL bucket mistakes and extra moves lost; `src/learn/curriculum.rs` bundled course; Training Endgames tab | Known-position and Lucena mistake tests; `tools/verify_endgames.rs` verifies all definitions against real tables and `--self-test` rejects a deliberately wrong one |
| Learn hub | `src/ui/screens/learn.rs` installed courses with progress, featured continue item, due reviews, expandable lessons, import and create entry points, async delete | Headless draw and state tests; `learn_home` p99 3.191 ms |
| Gates and ledger | fmt, clippy, tests, design lint, perf scenarios and docs | 538 tests passed, clippy and fmt clean, design lint exit 0; `docs/PERF.md` Step 10 numbers; `THIRD-PARTY.md` Syzygy and curriculum entries |

### 6.3 Step 11 Puzzles, tactics, profile and Pathway Map (WP9, F32 F43 F51 F52 F53 F54 F55)

| Deliverable | Implementation | Evidence |
| --- | --- | --- |
| Puzzle pack builder and starter pack | `tools/build_puzzle_pack.rs` streaming `.zst`/`.csv` builder (popularity 80, plays 100, deviation 90, theme x 400-point band balance, `--limit`/`--full`, metadata, SAMPLE label); `assets/puzzles/lichess_db_puzzle.sqlite` 300,000 of 3,834,400 matched rows; `src/data/puzzles.rs` pack lookup, metadata and worker import | 5 builder tests; pack meta read back; `puzzle_pack_import_rejects_hostile_files_and_scopes_attempts`; 300,003 rows imported in the perf fixture; `THIRD-PARTY.md` entry with rebuild command |
| F32 puzzle engine and Standard Puzzles screen | `src/learn/puzzles.rs` Lichess move order, mate acceptance, Elo rating (K 32/16, 1500 start), 100-point selector with 2x weak themes and 30-day no-repeat; `Db::select_puzzle` and `record_puzzle_result`; `src/ui/screens/puzzles.rs` filters, board, hint/solution/retry/next, streak, pack label, shortcuts | 11 engine tests and 14 data tests (move order, mate-in-N alternatives, Elo, selector weighting, 30-day repeat, mastery unlock); 4 screen tests; `puzzles_open` p99 2.331 ms and `latency_puzzles_action` p99 3.425 ms |
| F43 tactics curriculum | 21 authored `content/tactics/*.md` files under 150 words; `src/learn/tactics.rs` themes, Lichess name mapping, 4 bands (84 Read lessons), `chesstle-tactics` course seeding; mastery 80% over last 20 attempts; Insights theme accuracy | 5 tactics tests (word limit, every theme parses, band keys, course shape, seeding); `mastery_unlock` tests in the data layer |
| F54 mistake puzzles | `src/learn/mistakes.rs` 20-point loss, decided/single-legal/duplicate filters, accepted best + 3-point MultiPV 3 alternatives; `src/data/mistakes.rs` `mistake_puzzles` persistence, SRS review, source lookup; Puzzles mistake session with source game, move number, date and Open in Review; Insights handoff; review pipeline stores alternatives | 3 builder tests and 2 data tests; `mistake_puzzle_upsert_keeps_srs_state_and_never_crosses_profiles`; accepted alternatives fixture in the adversarial tests; review pipeline stores MultiPV alternatives from the best-move search lines |
| F51 player profile | `build_player_profile` snapshot (openings by colour, out-of-theory moves, first big drop, phase accuracy, missed themes, endgame types, time trouble, rating band); `player_profile` persistence and worker recompute; Insights profile card, theme accuracy and Re-profile | 6 pathway tests (deterministic fixture scoring, snapshot fields); 4 data pathway tests (staleness gate, recompute count); Insights draw test and Practice my mistakes handoff test cover the extended screen |
| F52 pathway generator | `plan_pathway` five node kinds, weakness = frequency x average win% lost x 90-day recency, top 12, prerequisite edges (lesson before puzzles, line before test), F43 bands, F54 themes, endgame types that occurred, Step 9 repertoire openings, flagged Middlegame placeholders; `pathway_nodes`/`pathway_edges` persistence | Pathway fixture tests for ranking and edges; `pathway_recompute_is_deterministic_scoped_and_keeps_pins`; 303 seeded nodes in the perf fixture |
| F53 Pathway Map | `src/ui/screens/pathway.rs` layered layout, custom painter with culling, drag/wheel and keyboard pan/zoom, five node states, pinned/skipped markers, next step, details card, click opens trainer, shortcuts registered | 4 screen layout tests; `pathway_open_300` p99 0.572 ms, `pathway_pan_zoom` p99 1.201 ms, `latency_pathway_command` p99 2.671 ms with input to presented p99 2.977 ms |
| F55 re-profile and adapt | Recompute after sync, every 10 reviewed games and on demand; mastered lock-in, needs-work regression at 0.35 weakness, new nodes, fading strengths; pins and skips preserved by `source_key` | Data tests for gate, pin/skip survival and stale node removal; adversarial pin test; app triggers in `poll_sync`, review pipeline and Insights/Pathway buttons |
| Gates and ledger | fmt, clippy, tests, design lint, perf scenarios and docs | 585 main-binary tests plus 6 + 5 + 7 tool tests (603 total), clippy and fmt clean, design lint exit 0; `docs/PERF.md` Step 11 numbers; D100 to D109 |

### 6.4 Step 12 remaining features, release and final regression (F33 F35 F36 F37 F38 F44 F48 F49)

| Deliverable | Implementation | Evidence |
| --- | --- | --- |
| F33 Rush and Daily | `RushState` 3 or 5 minute runs, minus 300 start, 25 point ramp, three strikes; deterministic Daily seed from date and band; `puzzle_rush_scores` and `puzzle_daily_results` storage; Standard/Rush/Daily mode switch in `src/ui/screens/puzzles.rs` | Rush and Daily unit/data tests; `puzzles_rush` p99 3.025 ms and `puzzles_daily` p99 2.111 ms |
| F35 Vision and blindfold | Coordinate, Square colour and Knight path drills with deterministic prompts and saved scores; Live Game blindfold overlay hides pieces while keeping click and typed moves | Vision tests and `vision_trainer` p99 0.465 ms |
| F36 Theme Editor | Shipped presets plus two editable slots, validation, JSON export/import on workers, preview with Normal/Hover/Pressed states, board and piece preview | Theme validation and round-trip tests; `theme_editor` p99 0.920 ms |
| F37, F38, F44, F48, F49 | Keyboard completion (D110), opt-in engine update and rollback (D111), middle-game course (D112), Today plan (D113), starter content pack (D114) | Step 12 audit sections in `docs/AUDIT.md`; `today_idle` p99 0.405 ms |
| Release pipeline | Build-time version stamp, generated third-party notices, Stockfish fetch, `scripts/package.py`, `packaging/windows/chesstle.iss`, `.github/workflows/release.yml` | Linux tar.gz, deb and AppImage built from `79a66c8` and verified; Windows and macOS NOT VERIFIED on this host (D115) |
| Final regression | Full test suite, clippy `-D warnings`, fmt, design lint, release build, perf for every new screen | 635 main-binary tests plus 18 tool tests passing; clippy, fmt, design lint clean; final F1 to F55 table in `docs/AUDIT.md` with no MISSING rows |

## 7. Risks and honest limits

- Ratings for in-app games may not exist in stored rows; the rating card shows
  a named empty state instead of inventing an in-app rating series.
- Time-trouble analysis depends on persisted clock/timeout data. Stored
  timeout terminations are genuine and usable; per-move clock pressure is
  reported only where stored theme data exists, with an explicit explanation
  otherwise.
- Existing reviews created before V7 have no stored themes; the weakness report
  marks them as missing theme data until re-reviewed.
- Full live engine review of a large 600+ game library is still expensive and
  is not run as part of test verification; fixtures cover aggregation, while
  the real review pipeline is covered by existing tests and stored passes.
- Curated stills `docs/media/insights.png` and `docs/media/puzzles.png` were
  refreshed from a deterministic demo run on the release binary at WP4, showing
  the top viewport of each screen. Charts below the first viewport were not
  viewed as stills; headless tests verify their state and data, not full pixel
  judgement.
