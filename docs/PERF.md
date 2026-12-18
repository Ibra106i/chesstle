# Performance report: `release`, 1920×1080

All numbers below were produced by the scripted harness in `src/perf/harness.rs`
running the production `App::draw` path in the release binary, on the same
machine (Linux x86_64, 4 cores, no display). `XDG_DATA_HOME` pointed at a
fixture database holding **5,000 imported games** (all with URLs so the catalog
shows real rows, schema v6) and completed reviews for the review scenarios.

## Method

```bash
# sample size 600 frames per scenario (default); narrow with CT_PERF_SCENARIOS
XDG_DATA_HOME=/tmp/ct-perf/data \
CT_PERF_OUT=/tmp/ct-perf/after.txt \
  target/release/chess-trainer
```

Each frame calls `egui::Context::run_ui` with `App::draw` and then tessellates
the resulting shapes, so `last/p50/p95/p99` include layout, paint and
tessellation. `ui_ms` is the painter/UI portion measured inside `App::draw`.
The F3 overlay (`F3`, or `CT_PERF_OVERLAY=1`) shows the same live metrics in
the window: frame time last/p50/p95/p99 over a 600-frame ring, FPS, engine info
messages/s, DB queries/frame, texture uploads/frame and repaints requested/frame.

Scenarios: idle Home, idle Live game, dragging a piece, holding Right for 3 s
in Review (the app's own 30/s repeat), opening a 60-move review, scrolling the
5,000-row catalog, scrolling the review move list (120 plies).

### Caveats / honesty notes

- **GPU upload and present are excluded.** The workspace is headless; the
  harness stops after tessellation and drops texture deltas. Values are
  UI-thread frame cost, not display-presented latency.
- **Tight-loop timing.** Frames are executed back-to-back rather than at vsync.
  `fps` is therefore theoretical throughput, not observed display FPS.
- **Fixture input-leak fixed after the BEFORE run.** The BEFORE harness did not
  send an `ArrowRight` key-up after `review_hold_right`, so the BEFORE
  `scroll_moves` p99 of 52.428 ms was contaminated by the app's repeat state
  stepping the review and running explorer work each frame. That BEFORE number
  is kept as recorded, and the harness now releases keys/mouse between
  scenarios. The real BEFORE move-list cost is better represented by its p50
  (2.301 ms); the AFTER run has no leak.
- `review_hold_right` loops for three real seconds, so a slow build runs fewer
  frames (57 BEFORE vs 600 AFTER) while a fast build runs more.
- The fixture's 5,000 synthetic games had their URLs backfilled, because the
  original fixture games without URLs are intentionally excluded from the
  catalog. Review rows were added so both review scenarios have a 60-move game.

## BEFORE to AFTER

BEFORE = baseline tree/before performance fixes (`/tmp/ct-perf/before.txt`),
plus the four original perf commits. AFTER = HEAD after the remaining cache,
review, catalog, event, live-game, widget, piece and engine-option changes.

| Scenario | BEFORE p50 | BEFORE p95 | BEFORE p99 | AFTER p50 | AFTER p95 | AFTER p99 | Target p99 |
|---|---:|---:|---:|---:|---:|---:|---:|
| idle Home | 30.051 | 31.432 | 32.229 | 0.415 | 1.126 | 3.078 | ≤16.7 |
| idle Live game | 12.691 | 13.295 | 14.523 | 0.423 | 0.834 | 2.373 | ≤16.7 |
| drag piece | 12.693 | 13.467 | 15.889 | 0.424 | 0.616 | 1.564 | ≤16.7 |
| hold Right 3 s (Review) | 51.675 | 55.737 | 62.323 | 0.872 | 1.081 | 1.469 | ≤16.7 |
| open 60-move review | 2.418 | 2.746 | 2.879 | 0.852 | 0.972 | 1.119 | ≤16.7 |
| scroll 5,000-game catalog | 1.081 | 1.684 | 2.226 | 0.827 | 1.025 | 2.004 | ≤16.7 |
| scroll 120-ply move list* | 2.301 | 51.325 | 52.428* | 0.724 | 0.874 | 1.026 | ≤16.7 |

\*BEFORE contaminated by the harness's unreleased key (see caveats).

### Supporting counters (AFTER)

| Scenario | UI ms | DB queries/frame | Texture uploads/frame | Repaints/frame | Engine info/s |
|---|---:|---:|---:|---:|---:|
| idle Home | 0.207 | 0.00 | 0.000 | 1.0 | 0 |
| idle Live game | 0.187 | 0.00 | 0.000 | 3.0 | 2 |
| drag piece | 0.181 | 0.00 | 0.000 | 10.7 | 4 |
| hold Right | 0.377 | 0.00 | 0.000 | 3.8 | 0 |
| open review | 0.380 | 0.00 | 0.000 | 9.4 | 0 |
| scroll catalog | 0.359 | 0.00 | 0.000 | 4.2 | 0 |
| scroll moves | 0.352 | 0.00 | 0.000 | 10.2 | 0 |

BEFORE counters: Home 5.00 DB queries/frame and 30.3 ms UI; Live/drag 1.00
DB query/frame and ~12 ms UI; review hold 51 ms UI dominated by per-ply explorer
scans; review open/scroll 1–2 ms UI.

## What changed

- **DB (`data/`)**: every read model screens touch per frame is served from a
  generation-validated cache; a SQLite trace callback bumps a global generation
  on any mutating statement on any connection, so caches clear across threads.
  Schema v6 adds recent-game/review indexes. Settings reads are cached the same
  way. Navigation only writes `ui.route` when the route actually changes.
- **Explorer & review**: the opening explorer sample is mined once on a
  background thread into a hash index; per-frame lookups are hash hits.
  `ReviewView` precomputes eval series and per-ply FENs, and the move list /
  game list use virtualized rows (`ScrollArea::show_rows`).
- **Catalog**: filtered indices and per-tab counts are computed once per filter
  change; list/grid layout allocates one spacer block and paints only the
  clip-intersecting row range.
- **Engine events**: one router assigns events by owner; info lines are
  coalesced per `(role, id, multipv)` and delivered at most ~15/s; the manager
  drains at most 512 events/frame; bound-score lines are ignored.
- **Live game**: piece slides ease out over 135 ms; the eval bar smooths with a
  120 ms time constant using theme colours; history browse positions are cached;
  bot think delay is a setting (Off/Natural/Slow, capped 1.5 s, ~60 ms for
  obvious recaptures) and a zero-delay `go` is issued in the same frame.
- **Rendering/startup**: piece SVGs are prewarmed for all 12 pieces on the first
  board paint and resized buckets are debounced 120 ms; glass gradient meshes
  are built once per geometry/colour and cached; eframe runs Glow with vsync,
  hardware acceleration preferred and `multisampling: 0` (egui feathers its own
  shapes); release profile uses LTO and one codegen unit.

## Targets

Every measured scenario is well below the 16.7 ms p99 (1080p, 60 fps) target in
the UI-thread harness. Drag pick-up and drops, move display, review opening and
screen switches no longer make blocking DB/engine/explorer calls on the UI
thread; all per-frame DB counts are 0.00 in the fixture run.


## Input to presented latency (brief item 4)

Instrumentation: `src/perf/latency.rs` (D42–D43). Start = input batch reaches
the app (OS/winit queue before this is outside the process). End = end of the
frame reflecting the interaction + present: natively the exit of eframe's
`swap_buffers` span (CPU swap/frame-callback wait, not monitor light-up);
headless the mark after tessellation. `CT_LATENCY_OUT` dumps summaries.
Native run: X11 debug build, 1440×920, XTest input, clean WM_DELETE close.

| Path | Native p50 | Native p95 | Native p99 | Release harness p50 | Release p99 |
|---|---:|---:|---:|---:|---:|
| arrow key to board step | 2.055 | 5.516 | 6.862 | 2.106 | 53.739 |
| press to drag start drawn | 19.099 | 20.967 | 20.967 | 1.043 | 7.257 |
| drop to piece placed | 3.198 | 7.004 | 7.004 | 1.187 | 15.776 |
| click to bot reply drawn (total) | 1221.644 | 1225.154 | 1225.154 | 1212.916 | 1217.031 |
| click to bot reply drawn (draw step) | 4.302 | 7.168 | 7.168 | 0.823 | 1.710 |
| sidebar click to screen drawn | 4.228 | 22.162 | 22.162 | 5.067 | 20.506 |
| window resize to frame drawn | 3.539 | 7.834 | 7.834 | 0.654 | 5.779 |
| `swap_buffers` span | 0.324 | 3.156 | 10.604 (max 12.586) | n/a | n/a |

All UI-driven paths are ≤2 frames at 60 Hz (33.3 ms) on the paced native run;
the bot reply total is Stockfish's ~1.22 s search with ThinkDelay Off, and the
draw step after the engine event arrives is 4.3 ms p50 (terminal engine events
wake the loop via `ctx.request_repaint()`). Headless p99 outliers are unpaced
harness scheduling artefacts; headless debug numbers are in `docs/AUDIT.md`.
Present mode: Glow + `vsync: true`, `multisampling: 0`; X11 `SwapInterval::Wait(1)`,
Wayland `DontWait` + `pre_present_notify`. Honest limits: physical display
presentation and OS input-queue latency are not observable from inside eframe
0.38.

## 10,000-game catalog fixture (brief item 4)

Fixture: `tools/make_catalog_fixture.py` (deterministic; 592 real + 10,000
synthetic games = 10,591 rows, 18 MB). Same fixture, release binary, 300
frames:

| Metric | BEFORE | AFTER |
|---|---:|---:|
| Catalog open | 1632.2 ms, 1 painted frame (frozen) | 170.3 ms, 86 painted frames |
| Peak RSS | 67,380 kB | 54,624 kB |
| `catalog_open` p50/p95/p99 | 1.360 / 5.329 / 6.597 ms | 1.122 / 2.803 / 3.874 ms |
| `scroll_catalog` p50/p95/p99 | 1.086 / 4.935 / 5.988 ms | 1.042 / 2.264 / 3.000 ms |
| `scroll_catalog` UI / DB per frame | 0.685 ms / 0.00 | 0.715 ms / 0.10 |

BEFORE = detached `45cc7f9` worktree with only `catalog_open`/scroll-wait
scenario edits. `CatalogRow` dropped `pgn`, `catalog_rows` is uncached, rows
load on the worker pool, and visible-row PGN replays are one batched DB job
per frame. Open time includes the harness's 1 ms poll sleep per wait
iteration; the painted-frame count and p99 are the responsiveness evidence.

## After design QA rerun

Release binary built after all 20 design-pattern fixes, same harness and
scenario names, 600 frames per scenario. The scratch fixture was rebuilt to
the same shape as the original (schema v6, 5,000 games from
`tools/make_catalog_fixture.py --count 5000` plus one reviewed game id 5001
with a stored 120-ply review, `settings_hash = perf-fixture`).

| Scenario | p50 | p95 | p99 | UI ms | DB/f | Repaints/f | Target p99 |
|---|---:|---:|---:|---:|---:|---:|---:|
| home_idle | 0.342 | 0.571 | 0.854 | 0.151 | 0.00 | 1.0 | <=16.7 |
| live_idle | 0.415 | 0.569 | 0.825 | 0.186 | 0.00 | 1.0 | <=16.7 |
| drag_piece | 0.475 | 0.819 | 1.014 | 0.189 | 0.00 | 2.6 | <=16.7 |
| review_hold_right | 0.606 | 0.633 | 0.946 | 0.295 | 0.69 | 3.1 | <=16.7 |
| review_open | 0.613 | 2.615 | 3.813 | 0.300 | 4.08 | 1.9 | <=16.7 |
| scroll_catalog | 1.133 | 2.433 | 3.236 | 0.417 | 0.28 | 2.3 | <=16.7 |
| scroll_moves | 0.534 | 0.578 | 0.875 | 0.238 | 3.74 | 7.2 | <=16.7 |

Texture uploads/frame are 0.000 in every row (drag_piece 0.020), engine info
is 3/s in drag_piece and 0 elsewhere. Every p99 is at or below 3.813 ms,
comfortably under the 16.7 ms target and with no fluidity regression. Two
p99s rose against the earlier AFTER table on the rebuilt fixture:
`review_open` 1.119 to 3.813 ms and `scroll_catalog` 2.004 to 3.236 ms. Both
remain far below target, and the earlier table is kept as recorded. The
non-zero `db_per_frame` values are not interface-thread queries: the SQLite
trace hook increments one process-global counter, so statements on background
worker connections (the games-list load, explorer sample and batched
visible-row PGN fetch) are included even though per-frame UI reads are served
from the read-model cache.

## Step 9 opening training

Fixture: seeded copy of the demo profile database (evolved to schema V8 on
open), containing one repertoire line. The screen imports the bundled
`assets/openings/lichess_2013-01.sqlite` pack during the harness readiness
wait, and the start position coach evaluation is primed in
`opening_eval_cache` so measured frames read cached evidence. Command:

```sh
XDG_DATA_HOME=/tmp/ct-perf/data CT_PERF_OUT=/tmp/ct-perf/step9.txt \
  CT_LATENCY_OUT=/tmp/ct-perf/step9.latency \
  CT_PERF_SCENARIOS=training_explore,training_drill,latency_training_step \
  target/release/chess-trainer
```

Release binary, 1920x1080, 600 frames for the frame scenarios and 120 arrow
steps for the latency scenario:

| Scenario | Frames | p50 | p95 | p99 | UI ms | DB/f | Textures/f | Repaints/f | Target p99 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| training_explore | 600 | 2.699 | 3.821 | 5.012 | 2.371 | 0.00 | 0.000 | 1.0 | <=16.7 |
| training_drill | 600 | 0.362 | 0.396 | 0.430 | 0.158 | 0.00 | 0.000 | 1.0 | <=16.7 |
| latency_training_step | 239 | 0.409 | 0.475 | 1.384 | 0.155 | 0.00 | 0.000 | 2.5 | <=16.7 |

Input to presented latency, `arrow_step` (training Learn step, 120 samples):
p50 0.430 ms, p95 0.521 ms, p99 0.912 ms, max 1.376 ms. This is well inside
two 60 Hz frames (33.3 ms) in the headless release harness.

All UI-thread work runs on the worker pool or the database worker: the TSV
library parse, pack import, repertoire/tree reads, explorer statistics, eval
cache reads, builder and export jobs. `db_per_frame` stays 0.00 during measured
frames because no interface-thread statement runs. The readiness wait is
excluded from the frame statistics; it imports the pack and seeds the library
once on workers. Starting a session cancels stale background coach searches
before `ucinewgame` so queued evaluations cannot race the next search.

Honest limits: the frame and latency numbers were measured in the headless
release harness only; a paced native X11 run for the Training route was not
repeated. The Training fixture has one repertoire line, so drill and Learn
latency cover one line and do not exercise a large repertoire tree. Background
coach evaluation of many built positions is wired with a progress bar and
persistent cache but was not measured end to end in this perf run.

## Step 10 courses, lesson player, endgames

Fixture: a scratch `XDG_DATA_HOME=/tmp/ct-perf/data` seeded with the demo
profile database (evolved to schema V10 on open), the five 3-piece stems from
`tests/fixtures/syzygy-3/` copied into `data_dir()/syzygy`, and one harness
course (`perf-step10`, a 12-ply Read lesson whose first move carries a green
arrow and a square highlight) imported through `Db::import_course`. The
`endgames_tab` scenario switches Training to Endgames and waits for the first
drill (`kqk`) probe. Command:

```sh
XDG_DATA_HOME=/tmp/ct-perf/data CT_PERF_OUT=/tmp/ct-perf/step10.txt \
  CT_LATENCY_OUT=/tmp/ct-perf/step10.latency \
  CT_PERF_SCENARIOS=learn_home,lesson_player,endgames_tab,latency_lesson_step \
  target/release/chess-trainer
```

Release binary, 1920x1080, 600 frames for the frame scenarios and 120 arrow
steps for the latency scenario:

| Scenario | Frames | p50 | p95 | p99 | UI ms | DB/f | Textures/f | Repaints/f | Target p99 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| learn_home | 600 | 0.294 | 0.838 | 3.191 | 0.189 | 0.00 | 0.000 | 1.0 | <=16.7 |
| lesson_player | 600 | 0.356 | 1.198 | 3.290 | 0.135 | 0.00 | 0.000 | 1.0 | <=16.7 |
| endgames_tab | 600 | 0.317 | 0.746 | 1.739 | 0.137 | 0.00 | 0.000 | 1.0 | <=16.7 |
| latency_lesson_step | 239 | 0.486 | 1.638 | 2.875 | 0.172 | 0.91 | 0.050 | 3.0 | <=16.7 |

Input to presented latency, `arrow_step` (Lesson Player step via Left/Right,
120 samples): p50 0.562 ms, p95 1.651 ms, p99 2.864 ms, max 3.570 ms. This is
well inside two 60 Hz frames (33.3 ms) in the headless release harness.

All file, zip, JSON, PGN replay, database, SHA-256 and tablebase work runs on
the worker pool: the Learn hub loads courses and the bundled curriculum seed on
`db_job`, archive import reads and parses in `io_job` and stores in `db_job`,
the Lesson Player loads and saves on workers, and the Endgames tab opens the
tablebase directory and probes in `io_job`. The `0.91` DB/f in
`latency_lesson_step` is the worker connection saving the resume position
during stepping; the process-global SQLite trace counter includes background
connections, and no interface-thread statement runs in any measured frame.

Honest limits: the frame and latency numbers were measured in the headless
release harness only; a paced native X11 run for these routes was not repeated.
The Endgames scenario uses the committed 3-piece fixture, not the full 3-5
piece set, and probes the KQK drill only; the roughly 1 GB download, resume and
SHA-256 verification flow was exercised against real Lichess tables during
development of `tools/verify_endgames.rs` but is not timed in this perf run.
The Learn fixture has two installed courses and the Lesson Player scenario
measures one 12-ply Read lesson, so large course libraries and Play-it-out
engine exchanges are not covered end to end here.

## Step 11 puzzles and pathway

Fixture: a scratch `XDG_DATA_HOME=/tmp/ct-perf/data` re-seeded from the Step 11
demo profile database (schema V11, three sample puzzle rows, three demo pathway
nodes), with the five 3-piece Syzygy stems still in `data_dir()/syzygy`. The
first run imports the bundled 300,000-row starter pack
(`assets/puzzles/lichess_db_puzzle.sqlite`) on a worker; the harness waits for
that import and for the screen to reload before measuring, so the measured run
has 300,003 puzzle rows in the database. The `pathway_*` scenarios seed 300
nodes over 25 layers (12 per layer, every node kind and state, middlegame
lesson payloads) through `Db::save_pathway_plan` on a worker before the
graph loads, and the `pathway_open_300` scenario fails if fewer than 300 nodes
are loaded. Command:

```sh
XDG_DATA_HOME=/tmp/ct-perf/data CT_PERF_OUT=/tmp/ct-perf/step11.txt \
  CT_LATENCY_OUT=/tmp/ct-perf/step11.latency \
  CT_PERF_SCENARIOS=puzzles_open,pathway_open_300,pathway_pan_zoom,latency_puzzles_action,latency_pathway_command \
  target/release/chess-trainer
```

Release binary, 1920x1080, 600 frames for the frame scenarios and 120 key
actions for the latency scenarios:

| Scenario | Frames | p50 | p95 | p99 | UI ms | DB/f | Textures/f | Repaints/f | Target p99 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| puzzles_open | 600 | 0.437 | 0.850 | 2.331 | 0.198 | 0.70 | 0.000 | 1.1 | <=16.7 |
| pathway_open_300 | 600 | 0.396 | 0.509 | 0.572 | 0.176 | 0.00 | 0.000 | 1.0 | <=16.7 |
| pathway_pan_zoom | 600 | 0.401 | 1.107 | 1.201 | 0.149 | 0.00 | 0.000 | 2.0 | <=16.7 |
| latency_puzzles_action | 239 | 0.491 | 1.200 | 3.425 | 0.216 | 1.64 | 0.000 | 2.5 | <=16.7 |
| latency_pathway_command | 239 | 0.421 | 1.302 | 2.671 | 0.179 | 0.00 | 0.000 | 2.0 | <=16.7 |

Input to presented latency:

| Kind | Samples | p50 | p95 | p99 | Max |
|---|---:|---:|---:|---:|---:|
| puzzle_action (H, S, R, Enter or Space) | 120 | 0.525 | 1.239 | 3.430 | 5.000 |
| pathway_command (arrows, +, -, 0) | 120 | 0.532 | 1.625 | 2.977 | 5.484 |

Both are well inside two 60 Hz frames (33.3 ms) in the headless release
harness. Note the latency scenario frames are not counted in the `Frames`
column as interactions: each of the 120 samples is a key press to the updated
board, feedback, pan or zoom being presented.

All file, JSON, decompression, SQLite and pack work runs on the worker pool:
the pack lookup, metadata read and chunked row copy run on `db_job`, puzzle
selection and result recording on `db_job` and `spawn_db_bg`, the profile and
pathway recompute on `db_job`, and the Pathway Map graph read and pin/skip
writes on `db_job`. The `0.70` and `1.64` DB/f readings are those worker
connections running during the measured frames; the process-global SQLite
trace counter includes background connections, and no interface-thread
statement runs in any measured frame. Opening the Pathway Map with 300 nodes
is measured by `pathway_open_300` (the graph loads before the 600 measured
frames; the load itself runs on a worker and the first frame is not blocked).

Honest limits: the frame and latency numbers come from the headless release
harness only; a paced native X11 run and a visual review of the rendered
Pathway Map and Puzzles screens were not performed (no `design/` reference
image was supplied). The bundled pack is the 300,000-row SAMPLE starter pack,
not the 3.8 million-row full export; the first import took roughly 14 seconds
on this machine and is done once per profile database. The 300-node pathway
fixture is synthetic and exercises layout, culling, pan/zoom and selection,
not the full profile-derived graph of a real account; the middlegame nodes in
it point at shipped pawn-structure lessons. Puzzle
selection is measured here from a 300,003-row bank; a full-pack database has
about 12.7 times as many rows and its candidate query was not timed in this
harness.

## Step 12 screens

Fixture: the same scratch `XDG_DATA_HOME=/tmp/ct-perf/data` release database
(schema V11, 300,003 puzzle rows after the first import, a seeded Today plan
and bundled courses). The `vision_trainer` scenario selects the Training Vision
tab and waits for the score query and Training seeding to settle, then starts a
coordinate round; `puzzles_rush` and `puzzles_daily` wait for the pack and then
switch mode and wait again for the mode to load; `theme_editor` opens the
Theme Editor with a default editor state. Command:

```sh
XDG_DATA_HOME=/tmp/ct-perf/data CT_PERF_OUT=/tmp/ct-perf/step12.txt \
  CT_PERF_SCENARIOS=puzzles_rush,puzzles_daily,vision_trainer,theme_editor,today_idle \
  target/release/chess-trainer
```

Release binary (`0.1.0+79a66c8`), 1920x1080, 600 frames per scenario:

| Scenario | Frames | p50 | p95 | p99 | UI ms | DB/f | Textures/f | Repaints/f | Target p99 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| puzzles_rush | 600 | 0.490 | 0.836 | 3.025 | 0.318 | 1.15 | 0.000 | 2.2 | <=16.7 |
| puzzles_daily | 600 | 0.441 | 0.556 | 2.111 | 0.203 | 0.95 | 0.000 | 1.2 | <=16.7 |
| vision_trainer | 600 | 0.389 | 0.413 | 0.465 | 0.171 | 0.00 | 0.000 | 2.0 | <=16.7 |
| theme_editor | 600 | 0.697 | 0.740 | 0.920 | 0.339 | 0.00 | 0.000 | 1.0 | <=16.7 |
| today_idle | 600 | 0.377 | 0.397 | 0.405 | 0.214 | 0.00 | 0.000 | 1.0 | <=16.7 |

Every new Step 12 screen is far below the 16.7 ms p99 target. The non-zero
`db_per_frame` readings in Rush and Daily are worker-connection statements
(selection, score reads and result writes) counted by the process-global
SQLite trace hook; no interface-thread statement runs in these frames. The
run also re-measured the earlier Step 12 Today scenario `today_idle` on the
release binary.

Honest limits: these are headless release harness measurements on this Linux
machine, not a paced native display or GPU-present run; the Theme Editor
scenario measures a default editor state rather than file import/export jobs;
Rush and Daily are measured while a run is active with no clicks during the
sample; and no `design/` reference images exist, so visual review was limited
to code and headless tests.
