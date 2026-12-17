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
| 9 | Puzzles (F32, F33) and Openings: library/explorer (F39), line trainer (F40), repertoire builder (F41), offline opening tree pack (F50), shared SM-2 SRS | Openings complete; puzzle trainer blocked | `docs/AUDIT.md` Step 9 Openings section, D87 to D93, 496 tests |
| 10 | Training and courses (F34 to F47) | Not started | Specification text for Steps 9 to 12 is absent from `PROMPT-BUNDLE.txt` |
| 11 | Pathway map and personalised mistake puzzles (F51 to F55) | Not started | Same blocker; F54 consumes `MistakePracticeRequest` from Step 8 |
| 12 | Remaining puzzles and training features (F43 and others named by the route shells) | Not started | Same blocker |

## Inputs missing for Steps 9 to 12

`PROMPT-BUNDLE.txt` ends at the Step 8 acceptance criteria, and no file in the
workspace carries the remaining Steps 9 to 12 text: there is no `docs/SPEC.md`,
no `design/` reference directory, and `artifacts/` has no reference
screenshots for Puzzles, Training, Pathway Map, Course Creator or Lesson
Player. The Step 9 openings specification was supplied separately in the
working brief and is delivered; the puzzle trainer interface text (F32, F33)
and the feature text for Steps 10 to 12 (F42 to F55) are still absent.

Until that text arrives, Phase 3 work is limited to what the brief, the
existing schema and the route copy fix: the tables created in V1 (`puzzles`,
`puzzle_attempts`, `puzzle_stats`, `courses`, `lessons`, `lesson_progress`,
`repertoires`, `repertoire_lines`, `pathway_nodes`, `pathway_edges`), the
Step 9 openings rules, and the `MistakePracticeRequest` contract from Step 8.
No behavior, scoring rule or screen layout for the missing features is
inferred.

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

## Phase 3 rules

The eight Phase 3 rules supplied with the Phase 3 brief are recorded as D86 and
apply to every new work package: threading, responsiveness, UI tokens,
shortcuts, migrations with profile isolation, content licensing, quality gates,
and per-step reporting.
