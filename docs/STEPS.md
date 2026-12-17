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
| 9 | Puzzles: bank, solving, ratings, streaks (F32, F33) | In progress | Bank storage and attempt records landed (D87); trainer interface blocked on missing specification text |
| 10 | Training and courses (F34 to F47) | Not started | Specification text for Steps 9 to 12 is absent from `PROMPT-BUNDLE.txt` |
| 11 | Pathway map and personalised mistake puzzles (F51 to F55) | Not started | Same blocker; F54 consumes `MistakePracticeRequest` from Step 8 |
| 12 | Remaining puzzles and training features (F43 and others named by the route shells) | Not started | Same blocker |

## Inputs missing for Steps 9 to 12

`PROMPT-BUNDLE.txt` ends with the marker shown below, and no other file in the
workspace carries the Step 9 to 12 text: there is no `docs/SPEC.md`, no
`docs/STEPS.md` beyond this ledger, and `artifacts/` has no reference
screenshots for Puzzles, Training, Pathway Map, Course Creator or Lesson
Player.

The final lines of `PROMPT-BUNDLE.txt` say, in effect, that the supplied text
ended there and that Steps 9 to 12 (Phase 3) were not included in the paste and
must be appended above that marker when provided. The file is 1345 lines long
and the last Step 8 acceptance bullet is the Phase 2 exit condition.

Until that text arrives, Phase 3 work is limited to the parts the existing
schema and route copy already fix: the tables created in V1 (`puzzles`,
`puzzle_attempts`, `puzzle_stats`, `courses`, `lessons`, `lesson_progress`,
`repertoires`, `repertoire_lines`, `pathway_nodes`, `pathway_edges`) and the
`MistakePracticeRequest` contract from Step 8. No feature behavior, scoring
rule or screen layout for F32 to F55 is inferred.

## Phase 3 rules

The eight Phase 3 rules supplied with the Phase 3 brief are recorded as D86 and
apply to every new work package: threading, responsiveness, UI tokens,
shortcuts, migrations with profile isolation, content licensing, quality gates,
and per-step reporting.
