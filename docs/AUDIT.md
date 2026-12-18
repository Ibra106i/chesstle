# Audited QA & performance report: steps 1 to 7 (F1 to F27), Step 8 (F28 to F31) and Step 9 openings (F39 to F50)

Date: 2026-12-15 (updated 2026-12-16 for adversarial suite, hygiene and Step 8
completion; updated 2026-12-17 for Step 9 openings). Scope: the pre-existing
Chesstle workspace (Steps 1 to 7, F1 to F27) audited as hostile QA/performance
engineering, with proven fixes for P0/P1 defects, cheap P2s, and a documented
P3 backlog. Step 8 (F28 to F31) was out of scope for the original audit and was
then implemented and verified under `docs/PLAN.md`; its report is in the Step 8
section below. The Step 9 openings brief (F39, F40, F41, F50) was supplied and
is reported in the Step 9 section below. The puzzle trainer interface (F32,
F33) and Steps 10 to 12 (F42 to F55), whose specification text is missing from
`PROMPT-BUNDLE.txt`, and RAM/CPU/thread/hash tuning remain out of scope and
unchanged.

Authoritative inputs found in the workspace: `PROMPT-BUNDLE.txt` and
`CHECKLIST-STEPS-1-5.md` (plus its Step 7 and 8 addenda). `AGENTS.md`,
`docs/SPEC.md`, `docs/STEPS.md` and `design/` did not exist; visual references
are the screenshots in `artifacts/`.

Feature tags follow the bundle: F2, F4–F27 are labelled in the bundle; F1
(foundation shell/theme/database) and F3 (chess core + board) are the unlabelled
Step 1 and Step 2 A/B features, mapped by position.

## How the audit was run

- Baseline was committed untouched as `82b6de9`, then every fix is a separate
  commit on `master`; no existing test was deleted, skipped or weakened.
- Baseline and final: `cargo test --bin chess-trainer` (binary-only crate),
  `cargo build --release`, `cargo clippy --all-targets -- -D warnings` (now
  clean; see Phase 8).
- Performance: headless release harness driving the production `App::draw`
  at 1920×1080 with 600 frames/scenario; results and method caveats are in
  `docs/PERF.md`. F3/`CT_PERF_OVERLAY=1` renders the live overlay.
- Classification: 34 fixture positions in
  `tests/fixtures/classification/cases.json` (18 original + 16 added), unit
  rules tests, and the real-Stockfish harness
  `review::pipeline::tests::live_review_dump` (runs when Stockfish is installed,
  skips otherwise) against the recovered 592-game audit database plus
  Byrne–Fischer 1956 and the Morphy Opera Game.
- Adversarial suite: 15 scripted failure tests in `tests/adversarial/mod.rs`
  mounted into the binary crate (Phase 7).
- Decisions taken during the audit are recorded as D1–D58 in
  `docs/DECISIONS.md` (D33 superseded by D54; D51 unused).

## Feature audit F1–F27

Status is AFTER the fixes. "Before" severity is the worst finding proved on the
baseline tree (P0 crash/data loss, P1 broken spec requirement, P2 real defect
with workaround/low blast radius, P3 hygiene/backlog).

| Feature | Baseline status / finding (severity) | Fix commits | After status and evidence |
|---|---|---|---|
| F1 Foundation shell, glass system, SQLite, profiles/profiles isolation (Step 1) | **PARTIAL**: bot-builder input drew its own `TextEdit` border; profile rename/theme editor/calibration used bare egui `TextEdit`/`selectable_label`; several painter literals bypassed theme tokens; `stub.rs` still advertised implemented routes; ~175 pre-existing clippy lints (P2/P3); language control stored `ui.language` with one English option (now UK/US spelling, D59). | `1fa1c6d`, `464f74d`, `8b4ffdd`, `09bf4cf` | **DONE** (P3 fixes `727eca6`, `0b6e280`, `c7d44f5`). Shared `widgets::text_field`, `text_field_sized_limited`, `text_area`, `text_button`; bot builder routed through it (`09bf4cf`); stubs only for Insights/Puzzles/Training; tests `themed_text_controls_allocate_their_full_box`, `limited_text_field_enforces_its_character_limit`, `stub_specs_only_describe_routes_still_waiting_on_a_step`. Profile isolation suite unchanged and green. |
| F2 Stockfish 19 UCI integration (Step 2C) | **DONE with defects**: engine info bursts were forwarded raw each frame; bound (`lowerbound`/`upperbound`) lines could become shown scores; no bot think delay / same-frame `go` (P1 for responsiveness/spec drift). | `4f336f9`, `ee742b7`, `cf5dd50` | **DONE**. One event router, per-role buffers capped at 128, coalescer at ~15 updates/s flushing before terminal events, bounded drain 512/frame, bound lines ignored; ThinkDelay setting (Off/Natural/Slow, default Natural, cap 1.5 s, 60 ms obvious recapture) and same-frame `go`. Tests `obvious_recaptures_and_forced_moves_are_recognised`, `a_due_zero_delay_go_is_scheduled_in_the_same_frame`, `engine_plays_a_legal_game_that_saves_and_reopens`. |
| F3 Chess core and board (Step 2A/B) | **PARTIAL**: classification indicators were small glyph text over the board with no destination full-fill / from-fill; last-move gold could mask a class mark; no vector badge geometry; some board paint paths unwrapped assumptions only by convention (P1 visual spec). | `770e21f` | **DONE**. `src/ui/badges.rs`: full destination fill ≈55% alpha, from-square ≈30%, class colour overrides gold last move, vector icons in a disc at top-right with clamp(0.40×square, 22, 44 px), 2 px dark outline, 0.14×square inset clamped inside bounds, 120 ms 0.6 to 1.0 pop-in disabled with reduced motion. Tests `badge_diameter_scales_with_square_and_clamps`, `badge_colours_match_the_spec_palette`, `every_class_paints_vector_shapes_with_an_outlined_coloured_disc`. Board rules/FEN/SAN/PGN round-trip tests remain green. |
| F4 Performance foundation (Step 1G) | **PARTIAL**: no p99 target measurement or F3 overlay; 30 ms/frame Home with 5 DB queries/frame, 12–15 ms Live/drag, 51–62 ms hold-Right in Review, catalog table scans; per-frame DB reads across screens; glass gradients rebuilt each repaint; piece SVGs rasterised lazily; no vsync/MSAA review (P1). | `7ac02d5`, `7aedd03`, `26db67e`, `ece8c36`, `ee742b7`, `cf5dd50`, `10a4357`, `45dcd91`, `4def1c7` | **PARTIAL to measured pass, one documented gap**. F3 overlay and `CT_PERF_*` harness; all 7 scenarios p99 ≤3.08 ms vs 16.7 ms target (UI-thread incl. layout/paint/tessellation; GPU present excluded, documented in `docs/PERF.md`); 0 DB queries/frame and 0 texture uploads/frame in fixture scenarios. Remaining P2/P3: a few user-initiated imports/exports and PGN parses still run synchronously on the UI thread (see backlog), and displayed FPS was not measured on a GPU/display. |
| F5 Multi-profile support (Step 1F) | **DONE**. Read models were re-queried every frame after fix needed; profile scoping of personal queries tested. Internal review helpers select by game/review id after callers verify `game_pgn(profile, id)` ownership (P3 defense-in-depth note). | `7aedd03`, `10a4357`, `45dcd91` | **DONE**. Cached settings/profiles/etc. invalidate on any SQLite mutation; tests `queue_and_catalog_reads_are_revalidated_when_data_changes`, `cached_settings_see_writes_immediately`; existing isolation tests green. |
| F6 Bot ladder (Step 3A) | **DONE**, but ladder/bot/avatar reads hit SQLite per frame (P2 perf). | `10a4357` | **DONE**: cached `ladder`, `ladder_for`, `bot`, `bot_avatar`; tested through the cache revalidation test. No missing rating equivalents (existing test). |
| F7 Dynamic engine strength (Step 3B) | **DONE** on rules; no think-delay control (part of F10/F4 fluidity); RAM/CPU/thread/hash tuning out of scope by brief. | `cf5dd50` | **DONE**. UCI_Elo range discovery, calibrated/beginner/max bands, nine-part weakening layer, stronger-beats-weaker test green; ThinkDelay added without changing strength rules. |
| F8 Calibration tool (Step 3D) | **DONE**, but calibration reads per frame; export/import map does file I/O synchronously (P3). | `10a4357` | **DONE**: cached calibration runs/played bots/anchor; map import/export validate before writing; sync file I/O documented P3. |
| F9 Custom bot builder (Step 4A) | **DONE**, bespoke `TextEdit` with own border instead of glass widget; avatar upload decode/export/import JSON run file/image work on UI thread (P2/P3, explicit user actions). | `1fa1c6d`, `09bf4cf` | **DONE**: shared themed field with char limit; export/import validation tests green; sync file/image work documented P2/P3. |
| F10 Gameplay controls (Step 4C) | **DONE with crash paths**: promotion/live-card/players/board-card/reopen paths had reachable `expect`s; no shortcut coverage for takeback/new/flip/browse; bot move had artificial/zero delay handling gap (P1). | `1fa1c6d`, `e88db82`, `cf5dd50` | **DONE**. `Option` guards/fallbacks replace reachable `expect`s; keyboard single table covers N new, Ctrl+Z takeback, F flip, Left/Right read-only browse, End snap-back, Esc cancel; ThinkDelay honoured; tests `a_takeback_restores_the_position_and_the_turn_mark`, `browsing_history_is_read_only_and_returns_to_live`, `keyboard_navigation_works_in_live_history_without_clicking_the_board`. |
| F11 Live evaluation (Step 5A) | **DONE**, eval bar jumped instantly with hard-coded dark RGB; info bursts unthrottled; browse step replayed position each frame (P1/P2). | `ee742b7`, `cf5dd50` | **DONE**: coalesced ≤~15 updates/s, eval bar exponential smoothing τ 0.12 s with theme colours (`eval_bar_colours`), cached browse snapshot, toggle persisted. Tests `eval_smoothing_interpolates_and_snaps_on_reset`, `browsing_precomputes_the_position_once_per_ply`. |
| F12 Per-move classification (Step 5B) | **BROKEN**: win% loss direction could be wrong/ambiguous around mover side in `Judgement` usage; played move not searched with same budget when absent from MultiPV; `is_sacrifice` was a shallow static offer check (marked defended pieces false, accepted plain trades as sacrifices, ignored PV material); Brilliant had no winning-position ceiling/after-floor, allowed recapture/capture-of-lesser/book; Great had no single-legal-move exclusion or recapture rule; Great gap threshold 0.10 vs spec 15%; Miss had no opponent-error context (P1 accuracy). | `60b4b8c`, `4f336f9` | **DONE**. Rules in `review_config.toml` parsed to `review::Rules`; shared `Judgement`; same-budget `searchmoves` search; sacrifice is mover's peak PV material deficit ≥3 pawns for ≥3 consecutive plies (PV ≤16 plies, extended past checks/captures until quiet) or deficit ≥3 at any ply with forced mate for mover, recaptures/equal-or-lesser captures excluded; Brilliant/Great/Miss rules per spec; 34 SAN-replayed fixtures covering trades/traps/forced moves/recaptures/book/mate/real sacrifices; tests `classification_fixtures_cover_the_spec_rules`, `sacrifice_detection_extends_past_checks_and_captures_until_quiet`, `sacrifice_trace_catches_byrne_be6_and_opera_qb8`, `a_bound_info_line_cannot_replace_a_complete_pv`. Real-engine results and distribution in the Phase 2 section. |
| F13 Coach explanations (Step 5C) | **DONE**: 17 themes detected; notes state move/theme/engine move/swing/consequence; recommendation stored optional and derived from real best line (P3 note if parse fails). | `60b4b8c`, `4f336f9` | **DONE**; commentary tests `every_theme_has_a_distinct_label`, `a_note_states_move_theme_engine_swing_and_consequence`, `a_lost_position_is_described_from_the_movers_side`; classification failure paths fixed so every critical move has a note and best SAN when parseable. |
| F14 Coach strictness (Step 5D) | **DONE**; persisted, applied live. | `cf5dd50`, `e88db82` | **DONE**; test coverage in coach/settings suite. |
| F15 Game Review (Step 6E) | **PARTIAL/BROKEN**: per-ply position replay + explorer scan each frame (50–60 ms p99 on held Right); move list rebuilt all rows; panic path in `draw` (`take().unwrap`); free board default used `expect`; bare move-list controls; no keyboard key moments/autoplay/retry/analysis keys (P1). | `1fa1c6d`, `770e21f`, `e88db82`, `26db67e`, `cf5dd50` | **DONE**. Precomputed `series`/`game_at(ply)`, virtualized move list, explorer index mined once off-thread, vector badges shared with move list/eval graph dots/key moments; keyboard single table adds Shift+Left/Right key moments, Space autoplay, H hint, B best line, R retry, A analysis board, Up/Down variation, Delete variation; panic paths hardened; tests `stored_pass_rebuilds_every_number_without_an_engine`, `key_moments_point_at_the_problems_only`, `shift_arrows_step_between_key_moments_and_r_retries_the_nearest_problem`, `a_retry_of_the_engine_move_grades_best_and_a_blunder_grades_blunder`. |
| F16 Opening recognition and explorer (Step 6F) | **PARTIAL**: explorer sampled/mined profile PGNs synchronously on each frame (dominant 51 ms cost); opening labels present (P1 perf). | `26db67e` | **DONE in scope**: local opening identification and explorer available offline; sample mined once on a background thread into `ExplorerIndex` with hash lookups. Tests in `learn::options` and opening explorer flow green. |
| F17 Free analysis board (Step 6G) | **DONE with gaps**: PGN import/FEN handling existed; PGN round-trip variations tested via `pgn_tree`; free-board default/import could panic; variations/keys needed shortcut coverage; FEN/PGN paste via clipboard shortcuts missing (P1). | `1fa1c6d`, `e88db82`, `26db67e` | **DONE**. Hardened `FreeBoard::default`; single shortcut table adds Ctrl+C FEN, Ctrl+Shift+C PGN, Ctrl+V paste FEN/PGN, Up/Down variation, Delete remove, A open board, F flip; PGN variation round-trip tests `pgn_tree` `parse_annotated`/`to_pgn` green and `paste_event_loads_a_fen_and_a_pgn_into_the_analysis_board`. Tablebase remains optional local path. |
| F18 Chess.com importer (Step 7B) | **DONE** (live verified in prior checklist); no regression in this session. | - | **DONE**. Offline suite covers unknown user, empty archive, abandoned/variant, missing fields, 429, 5xx, network failure; live run recorded in `CHECKLIST-STEPS-1-5.md`. |
| F19 Lichess importer (Step 7C) | **DONE** (live verified); streamed NDJSON/PGN into parser+DB; token local (P3 note: confirm not logged by tracing; no credential logging found). | - | **DONE**. Live streaming evidence in prior checklist; filter/sync tests green. |
| F20 Linked accounts (Step 7A) | **DONE**; linked-account/sync-run reads hit SQLite per frame (P2). | `10a4357` | **DONE**: cached `linked_accounts`, `sync_runs`, `latest_ratings`; one account per platform per profile migration v5 preserved data. |
| F21 Incremental sync (Step 7D) | **DONE**; unique `(profile_id,url)` index + cursor; unchanged. | - | **DONE**. Repeat sync produces duplicates=0 (live evidence); cache revalidation covers imported writes via SQLite trace. |
| F22 Import and review filters (Step 7E) | **DONE**; shared `ImportFilters::matches` used by both importers and queue; unchanged. | - | **DONE**. Tests and live 33/33 queued evidence in prior checklist. |
| F23 Offline storage (Step 7F/7K) | **DONE**: local SQLite WAL, atomic writes, stale run reset; unchanged. | - | **DONE**. Import/review/analysis screens read local DB; no network calls on review path. |
| F24 Background review queue (Step 7G) | **DONE**, but queue/queue-item read models hit SQLite per frame (P2). | `10a4357` | **DONE**: cached `queue`, `queue_item`, `queue_counts`, `queue_failures`; queue survives restart, failed-game reporting, pause/resume/cancel tested. |
| F25 Low-CPU review mode (Step 7H) | **DONE** (live CPU evidence: 0 ticks after pause within ~400 ms); tuning out of scope. | - | **DONE**. One thread/depth cap/pause/resume/current-game priority per prior live queue test; unchanged. |
| F26 Review caching (Step 7I) | **DONE**; cache identity uses game id+engine version+NNUE+settings hash+depth/budget; unchanged. | `4f336f9` | **DONE**. Test `the_identity_changes_with_the_budget_and_not_with_the_thresholds`, `a_pass_persists_and_reopens_without_recalculation`; cache key rejects same game with changed settings and avoids re-analysis. |
| F27 Consistent grading (Step 7J) | **DONE**; all grading local Stockfish; live coach and review share `Judgement`. | `60b4b8c` | **DONE**. Test `every_move_is_graded_from_the_two_evaluations_around_it`, real-engine harness stored `Stockfish 19`; no platform evaluations used. |

## Acceptance criteria (Steps 1–7)

| Step | Criterion | Status | Evidence / limitation |
|---|---|---|---|
| 1 | Native app launches; builds without browser | DONE | eframe/glow native binary; release build and headless production `App::draw` harness run. |
| 1 | All 12 supplied screens have routes and reference-aligned layouts | PARTIAL (intentional) | Routes all exist; Insights, Puzzles and Training remain honest post-Step-8 stubs (out of F1–F27 scope); Review/Accounts/Catalog/Learn surfaces are implemented. |
| 1 | Shared navigation and footer work | DONE | Sidebar + footer; keyboard Ctrl+1..8 route keys; footer sysinfo sampled on a background thread (not UI thread). |
| 1 | Themes can be switched | DONE | Royal Black/Wood/custom via `theme`; theme-editor controls now themed; pop-in respects reduced motion. |
| 1 | Profiles can be created and switched; isolation tested | DONE | Profile suite green; personal data queries scope `profile_id` (internal review helpers rely on caller ownership check, P3). |
| 1 | SQLite migrations run successfully | DONE | Schema v6 migration ready; indexes added in `7aedd03`. |
| 2 | UCI handshake; Stockfish plays legal moves; rules correct | DONE | Handshake + playable session tests; chess_core suite incl. castling/EP/promotion/draws/repetition/FEN/SAN/Zobrist. |
| 2 | Engine crashes recoverable; UI responsive; single-engine mode | DONE | `EngineManager` recovery + bounded drain/coalescing; Single mode test; measured live idle/drag p99 < 1.6 ms. |
| 2 | Games can be saved and reopened; board is real state | DONE | `engine_plays_a_legal_game_that_saves_and_reopens`, `a_reopened_archive_keeps_its_players_when_it_is_saved_again`. |
| 3 | Every bot shows three ratings; strength bands correct; UCI_Elo discovered dynamically | DONE | Ladder/strength suites green (prior checklist); cached ladder does not change data. |
| 3 | Beginner weakening layer; stronger beats weaker demonstration | DONE | Nine-factor weakening; existing repeated-games advantage test green; out-of-scope tuning untouched. |
| 3 | Calibration runs persist; mappings update; export/import | DONE | Calibration/rating map tests green; sync map I/O noted P3. |
| 4 | Custom bots save/import/export; parameters influence play | DONE | Bot builder tests green; import validation; parameters reach `StrengthPlan`. |
| 4 | All game controls; time controls/increments; clocks real | DONE | Controls suite; hardened crash paths; takeback/clock tests green. |
| 4 | Settings persist; screens 2/3/8/10/11 connected; Wood uses real tokens | DONE | Settings cached + persisted; Wood token test; language preference persists and applies UK/US English spelling (D59). |
| 5 | Evaluation produced by Stockfish; feedback updates during play | DONE | Real engine in live; 700 ms budget + coalescing ≤~15 updates/s; eval smoothing. |
| 5 | Classification consistent with review logic | DONE | Shared `Judgement`/`Rules`; fixtures + unit tests; live audit distribution reported below. |
| 5 | Explanations for critical mistakes; strictness immediate | DONE | Commentary tests; strictness read live when drawing; no restart. |
| 5 | Background analysis never freezes the interface | DONE | No synchronous engine calls on UI thread; live scenarios p99 ≤2.37 ms; engine events coalesced. |
| 6 | Any stored game can be reviewed; reopening does not recalculate | DONE | Stored pass read path + `a_pass_persists_and_reopens_without_recalculation`. |
| 6 | Accuracy from stored engine results; classifications traceable | DONE | Stored rows carry cp before/after/win-loss/accuracy/best move/comment; `a_stored_pass_rebuilds_every_number_without_an_engine`. |
| 6 | Evaluation graph navigates; PGN round-tripping preserves variations; FEN correct | DONE | Graph click/keyboard navigation tests; `pgn_tree` round-trip tests; FEN tests. |
| 7 | Both importers function; large accounts streamed without loading into RAM | DONE | Streamed implementations + offline suite + prior live runs (CHECKLIST Step 7/8). |
| 7 | Sync no duplicates; filtering works | DONE | Unique URL index + cursor; shared filter tests + live 33/33. |
| 7 | Queue survives restarts; pause releases CPU; all review local engine | DONE | Prior live queue/CPU evidence; stale-run reset; local Stockfish identity stored. |

## Phase 1 hostile findings and fixes

### Reachable panics (`unwrap`/`expect`)
- `shortcuts::paste_clipboard` could `expect` on a malformed FEN/PGN
  clipboard payload; now reports a toast error without panicking and validates
  before mutating state (`invalid_paste_reports_an_error_without_panicking`).
- `game_review::draw` took the view with `unwrap`; now `take().unwrap_or_default()`
  with an explicit empty state.
- `FreeBoard::default` and PGN import constructed trees through an `expect`;
  now build `AnalysisTree` directly/guard errors.
- `live_game` promotion/card/players/game-card/board-card/browse view had
  reachable `expect`s; replaced with `Option` guards and fallbacks.
- Remaining `expect`s are documented invariants (standard start position,
  parsing a just-pushed legal move, enum index in `theme_editor`) or test code;
  no `todo!`/`unimplemented!`/`TODO`/`FIXME` remains in `src/`.

### Default/bare egui widgets and theme drift
- Replaced bare `TextEdit`/`selectable_label` in theme editor rename, export,
  import, hex field, calibration anchors, review move list, free-board path
  tokens, tablebase/FEN fields and PGN area with shared glass controls
  (`widgets::text_area`, `widgets::text_button`; `1fa1c6d`).
- Moved bot-builder text fields onto `widgets::text_field_sized_limited`
  (`09bf4cf`).
- Removed hard-coded colours in glass button hover, text-field ink, board
  hover, catalog hover overlay, primary-button ink (`Theme::on_accent()`),
  catalog labels and eval-bar colours (`4def1c7`, `8b4ffdd`, `cf5dd50`).
  The only literal colours left are the specification's classification badge
  palette and the perf-overlay debug palette (intentional).
- ComboBox popup entries in the catalog and calibration bot picker use the
  themed `widgets::selectable_row` control rather than egui's
  `selectable_label`/`selectable_value` (`0b6e280`); the duplicate
  `class_colour` helpers in live game/review now call `badges::colour`
  (`727eca6`).

### Stub / route drift
- `stub.rs` still listed specs and a `queue()` helper for Game Review, Bot
  Builder, Calibration, Review Queue and Ladder after those screens existed;
  dead specs/arms removed and the router no longer sends Game Review/Review
  Queue to stubs (`464f74d`). Only Insights, Puzzles and Training remain
  pending future steps, tested by
  `stub_specs_only_describe_routes_still_waiting_on_a_step`.

### Database scoping
- Every personal read model is scoped by `profile_id`; per-frame screens now
  read through the generation-validated cache (`DB_MUTATIONS` from SQLite
  trace across connections).
- Fixed in `c3b640b` (D54, adversarial test 14): `latest_review`,
  `review_moves`, `review_id_for`, `reviewed_at`, `latest_ratings` and
  `record_ratings` take the owning `profile_id` and scope their SQL by joining
  `games`/`linked_accounts`; cache keys include the profile and
  `record_ratings` refuses an account owned by another profile. This overturns
  D33's earlier P3 deferral.
- Schema v6 adds indexes for the hot recent-game/review queries.

### UI-thread work / performance
- Fixed by the perf commits: all per-frame DB reads cached (0 queries/frame in
  the harness), explorer mined off-thread, review series/FENs precomputed,
  move list and catalog virtualized, engine events coalesced/bounded, piece
  SVGs prewarmed with debounced resize buckets, glass gradient meshes cached,
  eval bar smoothed, live browse cached, repaint-on-demand policy verified,
  vsync/hardware acceleration/MSAA configured. See `docs/PERF.md`.
- **UI-thread work fixed in Phase 3 (item 3, `45cc7f9`)**: the file/PNG/JSON
  import-export, PGN parse/write, avatar image and navigation persistence
  paths that were synchronous in Phase 1 were moved to worker channels behind
  loading states and proved by the debug UI-thread guard (see Phase 3). No
  per-frame DB queries or texture uploads remain in the measured scenarios.

### Build and lint (final, item 6a/6b)
- `cargo test --bin chess-trainer` final: **410 passed, 0 failed, 0 ignored**
  (~97 s with Stockfish installed: the real-engine classification dump and
  ordering check run by default and skip with a named message when the binary
  or env-named scratch database is absent).
- `cargo clippy --all-targets -- -D warnings` final: **clean, 0 warnings**
  (down from 223 baseline diagnostics). No blanket `#![allow]` remains; each
  surviving `#[allow]` is a targeted `too_many_arguments` or `dead_code` with a
  one-line justification at its site (D56). `Cargo.toml` keeps
  `[lints.cargo] unused_dependencies = "allow"` for the existing binary.
- `cargo build --release` final: **0 warnings** (`pending_len` was made
  test-only earlier).
- No `#[ignore]` tests remain (D57): the five former ignored live/engine
  harnesses now skip themselves with a printed reason when Stockfish or their
  `CT_LIVE_DB`/`CT_NEW_DB`/`CT_DUMP_DB` scratch database is absent, and run
  when present.

### Language / product P3s: all resolved
- Settings › Language now offers **English (UK)** and **English (US)**,
  persisted per profile under `ui.language` (`en-GB`/`en-US`; legacy `"en"`
  maps to UK) and applied at startup and profile switch. The chosen locale
  changes user-visible spelling across Home, Settings, Appearance, Accounts,
  game setup, ladder footnote, shortcuts, live coach/analysis, queue, review,
  catalog, bot builder and opening-style blurbs (`c7d44f5`, D59).
- Duplicate `class_colour` helpers in `live_game.rs` and `game_review.rs`
  now call `badges::colour` (`727eca6`).
- `review_moves`/`latest_review` profile scoping fixed in D54.
- Catalog/calibration ComboBox popups now use themed
  `widgets::selectable_row` rows (`0b6e280`).

## Phase 2: classification evidence

### Rule defects proved on baseline and fixed

Fixture input is `tests/fixtures/classification/cases.json` (34 positions,
serde-loaded by `classification_fixtures_cover_the_spec_rules`). Each fixture
replays its `moves` SAN list through shakmaty and asserts the resulting FEN and
the SAN of the move under test, so an illegal replay invalidates the fixture.
BEFORE was re-derived by running the baseline `82b6de9`
`Judgement::classification_with` and its static `is_sacrifice` over the same
fixture inputs; AFTER is the current engine-free rules and the fixture's
asserted expectation.

| Fixture / move | BEFORE | AFTER | Defect fixed |
|---|---|---|---|
| `bishop_for_pawn_recaptured_is_not_brilliant` (c4d5) | Brilliant | Best | Recapture/capture of lesser piece was not excluded; true-sacrifice PV shows recapture returns the piece. |
| `queen_trade_is_not_a_sacrifice` (d2d8) | Brilliant | Best | Equal trade marked as a sacrifice by the static "attacked & undefended" test; now PV material settles equal. |
| `forced_single_legal_move_is_never_great` (e2e4) | Great | Best | Great fired on the only legal move; now requires `legal_moves > 1`. |
| `sacrifice_where_mover_already_won_is_not_brilliant` (f3e5) | Brilliant | Best | No win-before ≤75% ceiling; mover was already >75% winning. |
| `sacrifice_in_lost_position_is_not_brilliant` (f3e5) | Excellent | Great | Played best/near-best was not promoted when the second line was ≥15% worse; also no after-win floor. |
| `recapture_gap_below_swing_is_not_great` (e2e4) | Great | Best | A simple recapture with <20% second-line gap is no longer Great. |
| `miss_after_opponents_error_and_missed_tactic` (a2a3) | Mistake | Miss | Miss never fired because the opponent-error context and 20% tactic-gain test were absent. |
| other 11 original + 16 added fixtures | same or deliberate new expectations | same | Regressions guarding trades, real sacrifices, blunder thresholds, book, and the PV-quiet-endpoint rule, plus 16 SAN-replayed fixtures added for the follow-up sacrifice rule: ≥8 true sacrifices (Byrne Be6, Opera Qb8+, Legall Nxe5/Qxe5+/Qxf2+, castling-into-knight sacrifice, Immortal Qf6+/Qxh7) and ≥8 non-sacrifices (trades, plain recaptures, short temporary deficits, book, low-value exchanges). |

Additional rule/label bugs verified by unit tests and fixes (not all change a
fixture label): played move absent from MultiPV-3 is searched separately with
the same budget and `searchmoves`; bound (`lowerbound`/`upperbound`) info lines
cannot become a stub PV; win% loss is always measured from the mover's side.

**Follow-up sacrifice rule (brief item 1c, commit `536afae`).** A sacrifice is
the mover's peak material deficit along the played move's PV (up to 16 plies,
extended past checks and captures until quiet) being ≥3 pawns for ≥3
consecutive plies, **or** a deficit ≥3 at any ply with the PV ending in forced
mate for the mover. Material that returns within two plies is a trade, not a
sacrifice, and a plain recapture is never a sacrifice. All constants live in
`review_config.toml` (`sacrifice_min_pawns = 3`,
`sacrifice_min_consecutive_plies = 3`, `sacrifice_max_plies = 16`). The naive
minimax behind the extension had an exponential worst case (11+ minute hang on
the Byrne position); it was replaced by alpha-beta with capture ordering and a
`(zobrist, remaining depth)` transposition cache (`quiescence_ab`), which
brought the review test binary back to ~2 s for the suite.

### Real Stockfish 19 verification

Command (fresh run at HEAD including `536afae` and the alpha-beta fix,
`review::pipeline::tests::live_review_dump`, 700 ms movetime, MultiPV 3, real
bundled Stockfish 19; total 283 s):

```bash
CT_DUMP_DB=.../chess-trainer.sqlite CT_DUMP_GAMES=1,592 \
  cargo test --release --bin chess-trainer \
  review::pipeline::tests::live_review_dump -- --ignored --nocapture
```

Famous-game checks from that run (`/tmp/ct-perf/phase2-new.log`):

| Position | BEFORE (baseline rules) | AFTER (live dump) | Numbers |
|---|---|---|---|
| Byrne–Fischer 1956, 17...Be6 (ply 33) | Great | **Great**, sacrifice=false | cp_before 314, win_before 0.761, win_after 0.754, loss 0.0068, 2nd-line gap 0.359. Trace deficits along the real 700 ms PV: 0,3,0,9,0,3,0,0,0,0,0,0,0,0,0,0; there are ≥3 at plies 2/4/6 but never 3 consecutive, and no forced mate, so `is_true_sacrifice` is false. Even if it were true, Brilliant is blocked because win_before 0.761 > 0.75 ceiling. Great is kept by the 0.359 ≥ 0.15 second-line gap and 0.0068 ≤ 0.02 loss. |
| Byrne–Fischer 1956, 5...d5 (ply 9) | Best | **Best**, sacrifice=false | cp_before −12, loss 0.0000, gap2 0.006 (guarded against the intermediate capture-extension regression). |
| Morphy Opera Game 1858, 16.Qb8+ (ply 30) | Brilliant under baseline static check | **Best**, sacrifice=true | cp_before 9980, win_before 0.999, win_after 0.999, loss 0.0000, gap2 0.146. Trace: `b3b8` deficit 0, `d7b8` deficit 9, `d1d8` deficit 9, mate=true: a true sacrifice via the mate-for-mover branch. Best because gap2 0.146 < 0.15 Great threshold (an independent earlier run measured gap 0.173 to Great); Brilliant is blocked by win_before 0.999 > 0.75. |

The Byrne fixture's stored PV is captures-first (`g4e6 c5b6 e6c4 f1g1 c3e2 ...`)
and yields a true sacrifice (expected Brilliant), while the engine's 700 ms PV
alternates gains/losses and does not meet the 3-consecutive-ply rule. Per the
brief the measured outcome is reported rather than forced, and the blocked
conditions are given with numbers above.

Distribution from the full audit run over **325 moves across 4 games** (the
two database games 1 and 592 plus Byrne–Fischer and the Opera Game), printed
per 1000 moves:

| Class | Count | Per 1000 | Per 100 moves |
|---|---:|---:|---:|
| Brilliant | 1 | 3.1 | 0.31 |
| Great | 21 | 64.6 | 6.46 |
| Best | 111 | 341.5 | 34.15 |
| Excellent | 86 | 264.6 | 26.46 |
| Good | 26 | 80.0 | 8.00 |
| Book | 10 | 30.8 | 3.08 |
| Inaccuracy | 23 | 70.8 | 7.08 |
| Mistake | 16 | 49.2 | 4.92 |
| Miss | 18 | 55.4 | 5.54 |
| Blunder | 13 | 40.0 | 4.00 |

The brief's targets on this sample: Brilliant >0 and <1/100 is met at 0.31 per
100; Blunder 4.00 per 100; Miss 5.54 per 100; Great 6.46 per 100 is above the
<4/100 heuristic target and is reported as measured (not tuned). The sample is
dominated by two tactical masterpieces and two ordinary games, so the Great
and Miss rates are biased upward and not representative of the 592-game
corpus.

**592-game coverage limitation.** The audit DB holds 592 games (~38,612 plies)
but only **2 stored review passes** (game 1, 89 moves; game 592, 121 moves).
A full live re-review at 700 ms/move costs 90–120 s per game (~16–20 h for
592 games), which is not feasible in this session; the measured distribution
is therefore the 4-game sample above, not all 592 games. The DB has zero rows
in the review queue and its `reviews` schema predates the `complete` column,
so the stored reviews are from an earlier schema version.

**The one Brilliant found (cannot produce 10 random examples).** The brief
asked for 10 random Brilliant moves from the 592-game DB; only 2 stored
reviews exist and the 4-game sample produces exactly **one** Brilliant, so no
10-move sample exists. It is:

- Game 592, ply 26, **Rh2**, FEN
  `r2qk2r/pbpnbppp/4p3/1P2P3/Q2p1P1P/2P1P1P1/8/RNB1KB1R w KQkq - 0 14`
  (White to move), cp_before −11, cp_after −31, win_before 0.490, win_after
  0.471, loss 0.018, gap2 0.085. Material-deficit trace along the PV:
  `0,0,-1,-1,-1,-1,-1,4,1,4,4,4,1,1,1,1` (balance values; deficit = max(0,
  -balance) for the mover). Plies 10, 11 and 12 are three consecutive
  deficit-4 plies, so it is a true sacrifice. No other Brilliant occurred in
  the 325 reviewed moves.

**Engine variance note.** With a fixed 700 ms movetime search, scores near a
threshold move between runs. `17...Be6` measured Great here (loss 0.0068,
gap2 0.359) and Best in an earlier run (loss 0.0233, just over the 2% bound);
`16.Qb8+` alternated Best/Great as gap2 crossed 0.15 (0.146 vs 0.173). Both
were sacrifice=false in the earlier run; here Qb8+ is sacrifice=true under the
new mate rule. The labels are reported as measured; no rule was tuned to a
rate or to force a famous move to Brilliant.

### Old vs new classifier on every stored review (brief item 2a)

The OLD classifier was run from a detached worktree of `82b6de9` (the commit
before Fix A) via `old_classifier_over_stored_reviews`; the NEW classifier was
run with `new_classifier_over_stored_reviews` at HEAD. Both read every stored
`reviews` row in `/home/ibrahim106/.freecode/native/data/chesstrainer/chess-trainer.sqlite`
(2 reviews: game 1 with 89 moves, game 592 with 121 moves; 210 reviewed moves
total). OLD produced 4 Brilliant moves (matching the stored labels) and OLD
vs stored mismatches were 0 on those labels. Every OLD-Brilliant move is
listed below; all 4 became non-Brilliant under NEW:

| Game id | Ply | SAN | OLD class | NEW class | NEW sacrifice | NEW reason string (from `commentary::note`, `new_classifier_over_stored_reviews`) |
|---:|---:|---|---|---|---|---|
| 1 | 49 | Nxc8 | Brilliant (stored Brilliant) | Best | false | "Black played Nxc8. Black's knight on c8 is attacked by the queen on a8 and has no defender.  Stockfish's choice was Nxc8 itself, the move played (-8.04 for Black).  The evaluation went from -8.04 for Black to -8.02 for Black for Black, a loss of 0% of the expected score.  Nothing better exists in this position." |
| 592 | 17 | Nxe5 | Brilliant (stored Brilliant) | Best | false | "Black played Nxe5. Black's knight on e5 is attacked by the pawn on d4 and has no defender.  Stockfish's choice was Nxe5 itself, the move played (-0.24 for Black).  The evaluation went from -0.24 for Black to -0.28 for Black for Black, a loss of 0% of the expected score.  Nothing better exists in this position." |
| 592 | 31 | Qxd4 | Brilliant (stored Brilliant) | Best | false | "Black played Qxd4. Black's queen on d4 is attacked by the pawn on e3 and has no defender.  Stockfish's choice was Qxd4 itself, the move played (+0.17 for Black).  The evaluation went from +0.17 for Black to +0.21 for Black for Black, a loss of 0% of the expected score.  Nothing better exists in this position." |
| 592 | 51 | Nxe3 | Brilliant (stored Brilliant) | Best | false | "Black played Nxe3. Black's knight on e3 is attacked by the king on f2 and has no defender.  Stockfish's choice was Nxe3 itself, the move played (+4.60 for Black).  The evaluation went from +4.60 for Black to +4.83 for Black for Black, a loss of 0% of the expected score.  Nothing better exists in this position." |

The NEW-over-stored helper used only the stored best move as a one-ply
`played_pv`, with quiescence extension; the full live review of games 1 and
592 gives the same non-Brilliant outcome for all four (game 1 ply 49 Best;
game 592 ply 17 Best, ply 31 Best, ply 51 Great), explained by engine/PV
variance at 700 ms. No stored review contains a move that is NEW-Brilliant while
OLD-Brilliant did not fire.

BEFORE OLD-Brilliant raw rows (`/tmp/ct-perf/old-classifier.log`):
`game=1 ply=49 Nxc8 old=brilliant stored=brilliant sacrifice=true cp_before=-804 cp_after=802 best=e7c8 loss=0.0000`;
`game=592 ply=17 Nxe5 ... cp_before=-24 cp_after=28 best=d7e5 loss=0.0037`;
`game=592 ply=31 Qxd4 ... cp_before=17 cp_after=-21 best=d8d4 loss=0.0000`;
`game=592 ply=51 Nxe3 ... cp_before=460 cp_after=-483 best=c2e3 loss=0.0000`.

## Phase 5: BEFORE/AFTER performance

Full method, caveats, scenario table and counters are in `docs/PERF.md`.
Summary (release, 1920×1080, 600 frames, UI-thread frame cost incl. layout,
paint and tessellation; GPU upload/present excluded):

| Scenario | BEFORE p50 | BEFORE p99 | AFTER p50 | AFTER p99 | Target p99 |
|---|---:|---:|---:|---:|---:|
| idle Home | 30.051 | 32.229 | 0.415 | 3.078 | ≤16.7 |
| idle Live game | 12.691 | 14.523 | 0.423 | 2.373 | ≤16.7 |
| drag piece | 12.693 | 15.889 | 0.424 | 1.564 | ≤16.7 |
| hold Right 3 s (Review) | 51.675 | 62.323 | 0.872 | 1.469 | ≤16.7 |
| open 60-move review | 2.418 | 2.879 | 0.852 | 1.119 | ≤16.7 |
| scroll 5,000-game catalog | 1.081 | 2.226 | 0.827 | 2.004 | ≤16.7 |
| scroll 120-ply move list* | 2.301 | 52.428* | 0.724 | 1.026 | ≤16.7 |

\*BEFORE contaminated by the harness's unreleased ArrowRight key; documented in
`docs/PERF.md`. BEFORE Home issued 5.00 DB queries/frame; AFTER is 0.00
queries/frame and 0.000 texture uploads/frame in every scenario.

## Phase 3: UI-thread I/O removed (brief item 3)

The follow-up brief required every remaining file, PGN, JSON, avatar, image
and database operation on the interface thread to move to worker threads,
with visible loading states, and proved by a debug guard.

- **Worker layer.** `src/jobs.rs` adds a lazy fixed `WorkerPool` (`ct-io-N`,
  1–4 threads), a single-thread ordered pool used for settings writes and as
  the queue I/O executor, and `Job<T>` with a typed mpsc result channel polled
  without blocking. `App::db_job`/`io_job`/`queue_db_job` open their own `Db`
  connection on the worker for file-backed databases; `:memory:` (used by
  unit tests) falls back synchronously under `suspend_ui_thread()`.
- **Conversions.** Live game (save, reopen, export, coach/ladder payloads,
  recent saved-games list, clipboard PGN paste), game review (stored-review
  open and PGN parse, pending start, free-board PGN/FEN import, explorer
  refresh, saved `ReviewConfig`), review queue (filters read/parse and every
  command: start, start-one, stop, enqueue, clear finished, remove; stale
  commands discarded by epoch), calibration (start run, report apply, anchor
  write/clear, history read + report JSON parse, map export/import), bot
  builder (load, import, upload, export, save; avatar decode/crop/resize/PNG
  encode on workers with coalesced generation-tagged rebakes), accounts
  (profile switch preparation/create/rename/delete), settings piece-set
  import/reset, theme-editor JSON import/export, navigation route persistence,
  audio synthesis/playback (`ct-sound`), piece SVG rasterisation
  (`ct-pieces`). Every converted path renders a loading chip or line and
  disables the triggering button while in flight.
- **UI-thread guard.** `src/ui_thread.rs` marks the interface thread during
  `App::draw`; `ui_thread_guard!` is called from `Db::open`/`migrate`, the
  SQLite trace hook, PGN/JSON parsers, resvg, settings/theme/piece/bot file
  I/O, audio/engine discovery, image decode/encode and network GET. Debug
  builds log a backtrace on the first trip per frame and (with
  `CT_UI_GUARD_PANIC=1`) panic at frame end. Exemptions and deliberate
  `suspend_ui_thread()` sites (in-memory `Db::cached` misses, bootstrap
  profile lookup, test/screenshot harness) are recorded in D39.
- **Evidence.**
  - `cargo test --bin chess-trainer`: 386 passed, 0 failed, 5 ignored
    (3.91 s), after every screen conversion.
  - `cargo build`: 0 warnings.
  - Full unfiltered debug screen sweep with `CT_UI_GUARD_PANIC=1` against a
    copy of the 592-game audit DB: exit 0, 22 screenshots, 0 guard trips.
  - D32 is superseded by D38–D41; the README now documents
    `cargo run --release` and the debug guard workflow.

## Phase 6: input to presented latency and 10,000-game catalog (brief item 4)

**Latency probe.** `src/perf/latency.rs` timestamps each interaction from the
input batch reaching the app (`App::raw_input_hook` natively; `capture_input`
in the headless harness) to the end of the frame that reflects it and its
present. Headless "present" is marked after tessellation; natively it is the
exit of eframe's `swap_buffers` profiling span, captured by `SwapLayer`. OS
input-queue time before winit delivers the event is outside the process and
not measurable here; native swap spans measure the CPU swap/frame-callback
wait, not physical monitor light-up (D42–D43).

**Native X11 run** (debug build, `env -u WAYLAND_DISPLAY DISPLAY=:0`, 1440×920
window, XTest synthetic input through `/tmp/xlat.py`: sidebar navigation,
cancelled drags, 1.e4 + bot reply, arrow browsing, reset+1.e4 ×4, 12 sidebar
clicks, 12 window resizes, clean `WM_DELETE_WINDOW` close; ThinkDelay Off;
`/tmp/ct-native.txt`):

| Path | Samples | p50 ms | p95 ms | p99 ms | ≤2 frames @60 Hz (33.3 ms) |
|---|---:|---:|---:|---:|---|
| arrow key to board step | 20 | 2.055 | 5.516 | 6.862 | pass |
| mouse press to drag start drawn | 12 | 19.099 | 20.967 | 20.967 | pass (p95) |
| drop to piece placed | 6 | 3.198 | 7.004 | 7.004 | pass |
| click to bot reply drawn (total) | 6 | 1221.644 | 1225.154 | 1225.154 | engine-bound |
| click to bot reply drawn (draw step) | 6 | 4.302 | 7.168 | 7.168 | pass |
| sidebar click to screen drawn | 13 | 4.228 | 22.162 | 22.162 | pass |
| window resize to frame drawn | 12 | 3.539 | 7.834 | 7.834 | pass |
| `swap_buffers` span | 600 | 0.324 | 3.156 | 10.604 | max 12.586 ms |

**Headless release harness** (`CT_PERF_SCENARIOS=latency_*`,
`CT_PERF_LATENCY_SAMPLES=30`, `CT_PERF_BOT_SAMPLES=5`; `/tmp/ct-lat-rel.txt`):

| Path | Samples | p50 ms | p95 ms | p99 ms |
|---|---:|---:|---:|---:|
| arrow_step | 30 | 2.106 | 20.044 | 53.739 |
| drag_start | 30 | 1.043 | 7.105 | 7.257 |
| drop_placed | 30 | 1.187 | 10.951 | 15.776 |
| click_bot_reply | 5 | 1212.916 | 1217.031 | 1217.031 |
| bot_reply_draw | 5 | 0.823 | 1.710 | 1.710 |
| sidebar_click | 30 | 5.067 | 13.069 | 20.506 |
| window_resize | 30 | 0.654 | 3.742 | 5.779 |

Headless debug numbers (`/tmp/ct-lat.txt`): arrow 30 p50 6.129/p99 64.876,
drag 30 p50 1.882/p99 5.485, drop 30 p50 3.493/p99 21.083, bot draw 5 p50
1.296/p95 7.223, sidebar 30 p50 9.871/p99 161.637, resize 30 p50 1.248/p99
6.214. The headless p99 outliers are poll/tick scheduling artefacts of the
unpaced harness (it feeds frames as fast as possible); the native paced run is
the reference. Every UI-driven path is inside 2 frames at 60 Hz on the native
run; the bot reply is dominated by Stockfish's ~1.22 s search (ThinkDelay Off),
and its draw step is 4.3 ms p50 once the event arrives (the engine wake
callback makes the event draw on the next frame).

**Fast-drag fix.** Board drag start now resolves the pressed square from
`press_origin()` with fallback to the pointer (D45); a fast drag that crosses
egui's threshold after leaving the square starts from the pressed piece.

**Vsync / present / repaint ordering findings.** `main.rs` already runs Glow
with `vsync: true` and `multisampling: 0`; X11 uses `SwapInterval::Wait(1)`,
Wayland uses `DontWait` + `pre_present_notify` frame callbacks. Repaint
scheduling: input events wake the loop directly; engine terminal events now
call `ctx.request_repaint()`; `Info` lines stay frame-paced (`poll_bounded`);
idle screens stay at the periodic timer (idle Home paint cost p50 0.4 ms). A
quiet `RUST_LOG=warn,chess_trainer=info` disables eframe's INFO `swap_buffers`
span, so native latency runs keep the default filter.

**10,000-game fixture.** `tools/make_catalog_fixture.py` produced a
deterministic 10,591-row DB (592 real + 10,000 synthetic games, 18 MB, ids
593..10592). Same-fixture release measurements (`catalog_open`,
`scroll_catalog`, 300 frames, `/usr/bin/time -v`):

| Metric | BEFORE (`45cc7f9` + scenario) | AFTER |
|---|---:|---:|
| Catalog open (wait loop) | 1632.2 ms | 170.3 ms |
| Painted frames during open | 1 (frozen) | 86 |
| Peak RSS | 67,380 kB | 54,624 kB |
| `catalog_open` frame p50 / p95 / p99 | 1.360 / 5.329 / 6.597 ms | 1.122 / 2.803 / 3.874 ms |
| `catalog_open` UI ms / DB queries per frame | 1.196 / 0.00 | 0.393 / 0.29 |
| `scroll_catalog` frame p50 / p95 / p99 | 1.086 / 4.935 / 5.988 ms | 1.042 / 2.264 / 3.000 ms |
| `scroll_catalog` UI ms / DB queries per frame | 0.685 / 0.00 | 0.715 / 0.10 |

The open figure includes the harness's 1 ms poll sleep per wait iteration;
the 86 painted frames and the lower p99 are the responsiveness evidence.
`CatalogRow` no longer holds PGN text, rows load on the worker pool behind a
spinner, and visible-row PGN replays are fetched in one batched DB job per
frame (D46–D47).

## Phase 7: adversarial suite (item 5)

Fifteen scripted failure tests in `tests/adversarial/mod.rs`, mounted via
`#[cfg(test)] #[path = "../tests/adversarial/mod.rs"] mod adversarial;` in
`src/main.rs` (D48). Command: `cargo test --bin chess-trainer adversarial --
--test-threads=1` to **15 passed, 0 failed**.

Six failed on the baseline tree and each drove a separate fix commit; one
exposed a measurement problem rather than a product bug; eight passed on the
baseline and are retained as regression guards.

| # | Test | Baseline result | Cause if failed | Fix |
|---:|---|---|---|---|
| 1 | `premove_survives_the_opponents_reply_and_runs_on_the_players_turn` | FAIL | `BoardState::note_move` cleared the queued premove while applying the opponent's bestmove, so it never ran on the player's turn. | `5bc1413` (D49): `note_opponent_move` records the highlight without touching the premove. |
| 2 | `premove_lifecycle_discards_with_feedback_and_takeback_clears_it` | FAIL | An illegal queued premove was discarded silently (no toast); takeback guards also needed verification. | `5bc1413` (D49): `resolve_premove` reports "Premove discarded …" via toast; takeback still clears. |
| 3 | `stale_engine_events_after_reset_are_ignored_and_repeated_resets_stay_clean` | pass | - (regression guard for reset epoch/request id handling). | - |
| 4 | `a_killed_engine_is_detected_recovered_and_serves_the_next_search` | pass | - (regression guard for crash detection/restart). | - |
| 5 | `new_game_followed_immediately_by_analyze_waits_for_readyok` | FAIL | `ucinewgame` + `isready` were sent and `position`/`go` immediately followed, so a slow engine could search before acknowledging the reset. | `ae9afd9` (D50): `worker::apply_new_game` blocks on `readyok` (10 s deadline to `Crashed`). |
| 6 | `bestmove_none_is_not_an_unusable_move` | pass | - (regression guard; `bestmove (none)` settles without corrupting state). | - |
| 7 | `illegal_engine_moves_do_not_corrupt_the_game_and_the_cap_is_reported` | pass | - (regression guard for illegal bestmove handling and failure cap). | - |
| 8 | `mate_scores_convert_to_exact_one_and_zero_and_stalemate_is_settled_by_rules` | FAIL | `Score::Mate(n)` mapped to `10_000 - n*10`, so a proven mate gave ~0.0003/0.9997 instead of exactly 1/0; `Mate(0)` rendered `M0` instead of `#`. | `c56c3dd` (D52): saturate mate to ±10,000; `expectation` exact 1.0/0.0 at sentinels; `score_text(Mate(0)) == "#"`; commentary "is checkmated". |
| 9 | `lichess_stream_cut_midway_keeps_stored_games_and_marks_the_run_failed` | pass | - (regression guard for partial stream failure). | - |
| 10 | `cancelled_sync_keeps_stored_games_and_does_not_advance_the_cursor` | pass | - (regression guard). | - |
| 11 | `rate_limit_backoff_is_bounded_and_cancellable` | pass | - (regression guard). | - |
| 12 | `chesscom_truncated_month_is_not_marked_done_and_keeps_the_good_game` | FAIL | `ArrayReader::next_element` counted a parse error as `malformed`, stopped the inner loop, and returned `Ok`, marking the run done and advancing the cursor past unread games. | `c8c35d2` (D53): return `ImportError::Parse("the month was truncated: …")`; run marked failed, cursor not advanced, stored games kept. |
| 13 | `a_corrupt_queued_game_fails_and_the_batch_still_reviews_the_next_one` | pass | - (regression guard). | - |
| 14 | `profiles_cannot_read_each_others_reviews_ratings_or_queue` | FAIL | Review/rating read helpers selected by id without a profile predicate, so a caller knowing another profile's game/review/account id could read its rows. | `c3b640b` (D54): profile-scoped reads/record, SQL joins, profile in cache keys, ownership refusal. |
| 15 | `ten_thousand_streamed_games_import_with_flat_memory` | FAIL (measurement) | Same-process RSS delta after earlier engine tests measured 26–44 MB due to glibc heap retention, not body buffering; in a clean process growth was ~2.6 MB for a 40 MB body. | `f57545e` (D55): test re-executes itself in a fresh child process (`CHESSTLE_ADV_10K_MEASURE=1`) with the same <24 MB budget; product streaming unchanged. |

## Phase 8: hygiene (item 6)

- **6a Clippy/allowances.** `cargo clippy --all-targets -- -D warnings` clean;
  `cargo clippy --fix` removed mechanical lints (collapsible `if`, let-unit,
  manual `is_multiple_of`, etc.), then hand fixes covered boxed errors
  (`CoreError::Shakmaty(Box<PlayError>)`), `Default`-then-assign test setups,
  `to_json` by value, `goto_end`/`goto_start` renames, `from_rgba`/`from_rgb`,
  type aliases for complex types, boxed large enum variants, and `?`/`let-else`
  simplifications. Remaining allowances are listed in D56 with one-line reasons
  at each site; no `#![allow]` exists. Commit `4954cae`.
- **6b Ignored tests.** All five former `#[ignore]` tests now run or skip by
  prerequisite (D57, commit `e00538f`):
  - `review::pipeline::tests::live_review_dump`: needs Stockfish (skips if
    absent); `CT_DUMP_DB` optionally adds stored games.
  - `review::queue::tests::live_queue_pauses_releases_cpu_resumes_and_finishes`
    (Linux only); needs Stockfish + `CT_LIVE_DB` scratch DB from `live_import`.
  - `import::sync::tests::live_import_chesscom_and_lichess`: needs network +
    `CT_LIVE_DB` scratch DB.
  - `review::tests::new_classifier_over_stored_reviews`: needs `CT_NEW_DB`
    pointing at the audit DB.
  - `engine::calibration::tests::a_stronger_bot_outperforms_a_weaker_one_over_repeated_games`
    (Unix only); needs Stockfish (skips if absent).
- **6c HiDPI.** `CT_SHOT_PPP=1.25|1.5|2.0` pins the screenshot pass scale
  (`set_zoom_factor(ppp/native)`) and enlarges the physical window by the same
  factor so the logical layout stays 1440×920 (D58, commit `642dabd`). Review
  and Live Game captures at all three scales are in `docs/media/hidpi/`
  (`review-1.25x.png`, `review-1.5x.png`, `review-2.0x.png`,
  `live-game-1.25x.png`, `live-game-1.5x.png`, `live-game-2.0x.png`; actual
  pixel sizes 1800×1150, 2160×1380, 2880×1840). Captured under Xephyr
  (3200×2200) because the bare X screen clamped the larger windows. Inspection
  found no clipped text, mis-sized or clipped badges, and crisp pieces: piece
  textures are rasterised into 8-px physical-pixel buckets per scale and
  badges are vector shapes, so no further fix was required.
- **6d CI platforms.** No `.github/` workflows or git remote exist in this
  workspace, so Windows/Linux/macOS CI build/test status is **NOT VERIFIED**.
  The suite is written to run engine tests where Stockfish exists and skip
  them with a reason where it does not.
- **6e Docs/decisions.** `docs/AUDIT.md` (this file) and `docs/DECISIONS.md`
  D1–D59 are committed (D51 unused); D33 is marked superseded by D54, D34
  records the measured 4-game distribution and its coverage limit, D56–D58
  record hygiene, D59 records the locale preference.

## P3 backlog / remaining broken or unverified

1. **Resolved in Phase 3 (item 3)**: file/PNG/JSON/PGN and DB work has been
   moved off the interface thread; the debug guard sweep is clean. Remaining
   guard exemptions are deliberate and listed in D39.
2. **Resolved**: the P3 leftovers are fixed: persisted English UK/US locale
   (`c7d44f5`, D59), shared `badges::colour` (`727eca6`), themed ComboBox
   option rows (`0b6e280`). Clippy `-D warnings` cleanup and profile-scoped
   review/rating reads are also DONE (Phase 8 / D54).
3. **Unverified / coverage limits**:
   - **592-game Brilliant/classification distribution NOT VERIFIED**: only 2
     stored review passes exist; the measured sample is 4 games / 325 moves,
     and one Brilliant (game 592 ply 26 Rh2); a full live run at 700 ms/move
     would take ~16–20 h. No 10-random-Brilliant sample exists from current
     data.
   - **CI on Windows/Linux/macOS NOT VERIFIED**: no workflow or remote in this
     workspace; Linux build/tests run locally only.
   - Display-presented FPS/latency on a real GPU with vsync NOT VERIFIED
     (headless harness excludes present; native swap spans measure CPU swap
     wait, not physical light-up; D43). HiDPI was inspected from harness
     screenshots at 1.25/1.5/2.0, not on a physical multi-monitor desk setup.
   - Native dialog behaviour on Windows/macOS not exercised; tablebase lookups
     require a user-supplied Syzygy path (engine-only support).
4. **Honest partial**: Step 1's "all 12 screens reference-aligned" was
   incomplete at the F1–F27 audit for Insights, Puzzles and Training. Step 8
   has since delivered the Insights screen and the Puzzles shell now shows the
   prepared mistake session; Learn, Pathway Map, Course Creator, Lesson Player
   and the remaining Puzzles and Training content stay honest shells pending
   Steps 9 to 12.
5. **Out of scope**: Learn F32–F55 (spec text not supplied), engine
   threads/hash/RAM/CPU limit tuning, and new product features beyond the
   written steps.


## Step 8 audit: Insights, weakness report and player statistics (F28–F31)

Date: 2026-12-16. Scope: Screen 6 and F28 to F31, built from the Step 8 text in
`PROMPT-BUNDLE.txt` and the reference direction in `artifacts/`. The
consolidated plan is `docs/PLAN.md`; decisions D81 to D85 are in
`docs/DECISIONS.md`.

| Feature | Status | Evidence |
|---|---|---|
| F28 Insights dashboard and stat cards | DONE | `src/ui/screens/insights.rs` renders overview totals, reviewed count, average accuracy, White/Black summaries, rating history, accuracy trend, time-control table and opening table. `src/data/analytics.rs` computes every figure from stored games, reviews, rating samples and PGN replays. |
| Platform toggle and date range | DONE | `PlatformFilter::{Combined, ChessCom, Lichess, InApp}` and inclusive `DateRange` filter the loaded rows; all-time, last 30 days, last 90 days, last year and custom inclusive dates. Screen test switches platform and custom range on persisted rows. |
| Profile scoping and no fabricated data | DONE | All queries scope `profile_id`. Empty states name missing data; ratings, accuracy and weakness rows omit absent series rather than padding them. Demo seeding stays behind the screenshot harness flag. |
| Rating history never mixes platforms | DONE | Series are kept per platform/account/category and labelled; combined view lists separate labelled series and text tables. Unit tests cover the separation. |
| F29 phase accuracy | DONE | Opening, middlegame and endgame split per section 2.3 of the plan, computed from stored player moves, stored per-move accuracy and PGN replay. Sample counts are shown; unreviewed values say not available. |
| F29 weakness report and source links | DONE | Six buckets (mistake classes, tactical themes, endgame types, time trouble, phase accuracy, positional themes), each with stored `(game_id, ply)` sources. Source buttons call `ReviewScreen::open_at` and land on the exact ply, clamped to the last ply. |
| F30 White and Black repertoire | DONE | Grouped by recognised opening per colour with games, score, accuracy, first theory exit and first evaluation fall, plus source deep links. |
| F31 Practice My Mistakes entry | DONE | `MistakePracticeRequest` holds up to 30 player problem moves ordered by expected score lost; the button stores it on `App` and navigates to `Route::Puzzles`. The Puzzles shell shows the move count, source games, theme counts and a no-theme note, with a disabled Start action that names the Step 11 F54 dependency. |
| Design gate and accessibility | DONE | Charts are flat painter drawings with theme tokens, accessible labels and adjacent text tables; controls are focusable egui buttons. `python3 scripts/design_lint.py` exits 0 with total failures 0. Curated stills in `docs/media/insights.png` and `docs/media/puzzles.png` were refreshed from a deterministic release demo run. |
| Verification | DONE | `cargo test --bin chess-trainer`: 441 passed, 0 failed, 0 ignored. `cargo clippy --all-targets -- -D warnings`: clean. `cargo build --release`: succeeded. `python3 scripts/design_lint.py`: exit 0, total failures 0. |

Commits by work package: WP0 `57e5508` (schema V7 themes and local game
metadata, D81), WP1 `5c3faee` (read-only analytics engine, D82), WP2 `b2406bd`
(review deep link, D83), WP3 `e093d85` (Insights screen and mistake handoff,
D84), WP4 this docs and evidence commit (D85).

Honest limits:

- The active owner database has 614 games and 0 stored reviews, so the live
  Insights screen starts in its empty and no-data states; populated behaviour
  is covered by persisted-row fixtures and the labelled demo profile.
- Existing reviews saved before schema V7 have no theme tags; the weakness
  report counts them as missing theme data until a game is reviewed again, and
  the Practice My Mistakes card says so.
- Time-trouble reporting uses stored timeout terminations and stored
  `TimeTrouble` themes only; per-move clock pressure is not inferred when the
  data is absent.
- Solving the prepared mistake session is deliberately not implemented here;
  it is Step 11 F54 and blocked on the missing Steps 9 to 12 specification.
- Headless tests verify state, query results and draw-does-not-panic, not
  pixel judgement. The refreshed stills show the first viewport of Insights and
  Puzzles; content below the fold was not inspected as stills.
- Steps 9 to 12 (F32 to F55) were not included in `PROMPT-BUNDLE.txt` and were
  not implemented or guessed.

## Step 9 Openings: F39, F40, F41, F50 and shared SM-2 SRS

Delivered under the Phase 3 rules (D86) on `Route::Training`, replacing the
old Opening & Endgame Training shell. Decisions are D88 to D93. Feature commits:
`3e4ec8d` (F50 pack format, builder and sample pack), `9ba2fb1` (F39 library,
explorer storage and shared SM-2 scheduler), `a6e6bca` (F41 repertoire builder),
`6b1a5c5` (F40 line trainer and Openings workspace screen), and this docs commit
(D93). The pre-existing rustfmt-only changes to untouched modules landed
separately as `e232857`.

| Feature | Status | Evidence |
|---|---|---|
| F50 offline opening tree pack tool | DONE | `src/learn/opening_pack.rs` and `tools/build_opening_pack.rs` stream a Lichess `.pgn.zst` through `pgn_reader` without loading games, keep standard rated games with real results, count per-Zobrist positions and moves over the first 24 plies in bands under 1400, 1400 to 1900 and above 1900, and prune below minimum count 30. Pack format version 1 stores source, build date, games seen/included, max plies, min count and pruned count. Shipped sample `assets/openings/lichess_2013-01.sqlite`: 121,332 of 121,332 games included, 1,703 positions, 3,301 moves, 1,860,587 moves pruned. Five pack tests cover bands, streaming rated/standard filtering, pruning, versioned output and the 24-ply limit. Rebuild command is in `THIRD-PARTY.md`. |
| F39 opening library and explorer | DONE | CC0 `assets/openings/{a..e}.tsv` compiled in with `include_str!`; `src/learn/library.rs` replays SAN to UCI and Zobrist hashes and answers exact prefix and transposition lookups (4 tests including a sub-50 ms lookup test). `Db::import_opening_library` replaces rows in a transaction; `Db::import_opening_pack` attaches the pack read-only, checks version 1 before replacing data, copies in one transaction and detaches on every path (tests for missing file, wrong version and tampered file preserve the existing pack). Explorer queries use the pack primary key for a band or sum all bands, and the eval cache persists coach PV JSON with malformed JSON read as an empty PV. The Explore workspace on `Route::Training` has virtualized family and move lists, band filter, real W-D-L bar, ECO/name by position, cached coach evaluation at depth 14, offline operation, and a single-action import empty state when no pack exists. Worker seeding regression test `file_backed_seeding_keeps_worker_jobs_until_they_finish` covers the file-backed job chain. |
| F41 repertoire builder | DONE | `src/learn/repertoire.rs` implements the specified rules as a pure builder: own move is the most popular within 8 win percentage points, opponent replies cover at least 90% with at most four per position, default depth 14, nearest band from profile rating (mid when absent), gaps flagged instead of guessed, and suggestions for reviewed book exits losing more than 10 win percentage points. The Build workspace supports colour, family search, band, depth, build on a worker, save per profile, background coach evaluation at depth 10 with progress and persistent cache, and worker file export of PGN plus a `.course` JSON manifest stub. Eight repertoire tests cover the margins, coverage cap, depth, determinism, gaps, band selection, suggestions and exports. |
| Shared SM-2 SRS | DONE | `src/learn/srs.rs` is a pure scheduler: ease starts at 2.5 with floor 1.3; intervals 1 day, 6 days then interval times ease; recall Wrong/Hesitant/Correct/Easy maps to quality 0/3/4/5; failure resets interval, lowers ease by 0.2 and sets due now. Due dates are absolute Unix UTC seconds; overdue reschedules from actual review time and a backwards clock never pulls a due date earlier; stored values clamp and unknown states read as new. Schema V8 adds the SRS columns to `lesson_progress` and `repertoire_lines`, with profile isolation tests for both. Nine SRS tests include leap day and clock reversal. |
| F40 line trainer | DONE | `src/learn/trainer.rs` runs Learn, Drill and Test over one line list: Learn steps through with no grading until the 1 to 5 rating; Drill asks the player's moves, auto-plays replies and lowers recall quality when a hint is used; Test mixes lines deterministically, disables hints and offers an optional 30 to 180 second timer. Deviations are graded from coach searches at depth 12 with thresholds Playable at or below 5 win percentage points, Inaccurate at or below 10, Refuted above 10 or with a tactic/mate and PV. Refuted records Wrong and makes the line due now; Playable and Inaccurate clear the deviation and continue. The Train workspace has the left repertoire tree, centre board, right due counter and line card, retry and give-up controls, PV in SAN, and failed-line rescheduling. Ten trainer tests cover modes, hints, mixing, wrong answers, thresholds, a SAN-replayed verdict fixture, timer expiry and Playable continuation; screen tests cover draw stability and PV display. |
| Screen shell, shortcuts and rules | DONE | `Route::Training` uses a left tree, centre board, right evidence/line card layout in `src/ui/screens/training.rs`; the Endgames tab is a labelled Step 10 shell. Space, Left/Right, Enter, H, R, 1 to 5 and Esc are registered in `shortcuts.rs`, the `?` sheet and Settings > Keyboard. The screen uses the shared glass kit and theme tokens only, virtualizes family, tree and move rows, and moves database, file, parsing, pack import and export work to worker jobs. `App` routes coach engine events to the Training screen only while it is shown and releases the coach and session state on leave or profile switch. |
| Verification | DONE | `cargo test --bin chess-trainer`: 496 passed, 0 failed, 0 ignored. `cargo clippy --all-targets -- -D warnings`: clean. `python3 scripts/design_lint.py`: exit 0, 0 failures, 56 pre-existing en-dash warnings. `cargo build --release`: succeeded. Perf harness release run on a seeded schema V8 fixture with one repertoire line and the bundled pack imported: `training_explore` p50/p95/p99 2.699/3.821/5.012 ms (UI 2.371), `training_drill` 0.362/0.396/0.430 ms (UI 0.158), `latency_training_step` p99 1.384 ms, training arrow-step input-to-presented n=120 p50/p95/p99 0.430/0.521/0.912 ms (max 1.376), all against the 16.7 ms p99 target and within two frames. `docs/PERF.md` records the command and method. |

Honest limits and NOT VERIFIED items:

- The shipped pack covers one month (Lichess standard rated 2013-01) and labels
  its source file and build date. The counts are real for that month and are
  not a full-history tree or a claim about all Lichess games. A full-month
  `.pgn.zst` rebuild was not re-run in this final verification; the committed
  pack metadata and its builder tests are the evidence for the sample.
- The perf fixture has one repertoire line. Training drill and Learn latency
  cover that line and do not measure a large repertoire tree or many concurrent
  background coach evaluations with a live engine.
- Training latency numbers are from the headless release harness; a paced
  native X11 input-to-presented run for the Training route was not repeated
  (the native measurement method and earlier route results remain in
  `docs/PERF.md`).
- The background coach evaluation queue and live deviation searches depend on
  Stockfish. Tests cover thresholds, verdict construction and state
  transitions with deterministic fixtures; the live multi-position engine sweep
  and its cache progress were not exhaustively timed.
- The Endgames tab is a labelled shell for Step 10 and does nothing beyond its
  empty state. The `.course` export is a manifest stub, not the full course
  archive format.
- No reference image exists at `design/screens/09-openings-endgames.png` (the
  `design/` directory is absent), so no curated Training still was added.
  Headless draw tests verify state and no-panic rendering, not pixel judgement.
- Visual accessibility of the new screen was checked through shared themed
  widgets, focusable controls and the design lint; a manual screen-reader pass
  was not run.
- The puzzle trainer interface (F32, F33) and Steps 10 to 12 (F42 to F55)
  remain blocked on missing specification text and were not implemented or
  guessed.

## Phase 3 status: Steps 9 to 12 (F32–F55)

Started 2026-12-17 under the Phase 3 rules recorded as D86. The feature text for
Steps 9 to 12 is not present anywhere in the workspace, so no F32 to F55
behavior, scoring rule or screen layout has been implemented or inferred.
`docs/STEPS.md` records the missing-input marker and the per-step ledger.

| Package | Status | Evidence |
|---|---|---|
| WP5 puzzle bank and attempt storage | DONE | `src/data/puzzles.rs`, 7 unit tests, D87 |
| WP7 openings training (F39, F40, F41, F50) | DONE | Step 9 Openings section above, D88 to D93, commits `3e4ec8d`, `9ba2fb1`, `a6e6bca`, `6b1a5c5` |
| WP6 puzzle trainer (F32, F33) and WP8 to WP9 courses, pathway | NOT STARTED | Blocked on the missing specification text |

WP5 added the first Phase 3 code: parsing the published puzzle CSV, writing the
existing `puzzles` table in bounded transactions, reading puzzles back through
the rating and theme indexes, and recording per-profile attempts and theme
totals with isolation tests. WP7 followed once the Step 9 openings brief was
supplied, adding the offline pack, library/explorer, repertoire builder, line
trainer, shared SM-2 SRS and the Openings screen under schema V8. The puzzle
trainer and the Step 10 to 12 packages remain blocked on missing text.

## Fix commits (baseline `82b6de9` to HEAD)

| Commit | Change |
|---|---|
| `60b4b8c`, `4f336f9` | Fix A: spec classification rules in `review_config.toml`, true-sacrifice PV/quiet endpoint, same-budget played-move search, 18 fixtures, bound-info filtering. |
| `770e21f` | Fix B: vector badges, destination/from square fills, class fill overrides last-move gold, pop-in scaling, shared across review/coach/graph/key moments. |
| `e88db82` | Fix C: single `shortcuts.rs` table, held repeat ~30/s, live history browse, free-board variation keys, `?` sheet and Settings render same table. |
| `7ac02d5` | Fix D/F3: frame-time overlay, DB/texture/repaint counters, trace spans, scripted perf harness. |
| `7aedd03`, `26db67e`, `ece8c36`, `ee742b7`, `cf5dd50`, `10a4357`, `45dcd91`, `4def1c7` | Fix D: generation-validated read caches and schema v6 indexes, off-thread explorer index, precomputed review series/FENs, virtualized lists, catalog row culling, engine event router/coalescer/bounded drain, piece slide, eval smoothing, think delay, browse cache, glass mesh cache, piece prewarm + resize debounce, Glow/LTO options. |
| `1fa1c6d`, `464f74d`, `8b4ffdd`, `09bf4cf` | Phase 1 hardening: panic paths, shared themed text/button controls, dead stub specs, remaining hard-coded colours, bot-builder fields. |
| `589386a` + this docs commit | `docs/PERF.md`, `docs/AUDIT.md`, decisions D1–D34. |
| `536afae`, `f171504` | Item 1: peak-deficit sacrifice rule, alpha-beta quiescence fix, 34 fixtures, evidence in AUDIT/DECISIONS (D36–D37). |
| `45cc7f9` | Item 3: remaining UI-thread I/O moved to workers behind the debug UI-thread guard (D38–D41). |
| `f85b8ae` | Item 4: input to presented latency probe, 10k catalog fixture, lazy catalog rows/batched PGN replays (D42–D47). |
| `5bc1413`, `ae9afd9`, `c56c3dd`, `c8c35d2`, `c3b640b` | Item 5 fixes: premove survival/discard feedback, UCI new-game readyok ordering, exact mate 100%/0% + `#`, truncated chess.com month failure, profile-scoped review/rating reads (D49–D54). |
| `f57545e` | Item 5: 15 adversarial tests mounted in the binary crate, child-process 10k memory measurement (D48, D55). |
| `4954cae` | Item 6a: clippy clean across all targets with justified targeted allowances (D56). |
| `e00538f` | Item 6b: ignored engine/live tests converted to prerequisite skips (D57). |
| `642dabd` | Item 6c: HiDPI screenshot override and captures in `docs/media/hidpi/` (D58). |
| `727eca6`, `0b6e280`, `c7d44f5` | P3 cleanup: shared `badges::colour`, themed ComboBox option rows, persisted English (UK/US) locale preference (D59). |
| `57e5508` | Step 8 WP0: schema V7 review themes and local game time class/player colour (D81). |
| `5c3faee` | Step 8 WP1: read-only analytics engine for Insights, weakness report, repertoire and mistake request (D82). |
| `b2406bd` | Step 8 WP2: open a stored review at a target ply with clamping and pending-jump handling (D83). |
| `e093d85` | Step 8 WP3: Insights screen, charts, filters, deep links, mistake handoff and Puzzles shell summary (D84). |
| this docs commit | Step 8 WP4: verification, refreshed curated stills, plan and audit updates (D85). |

## Verification commands

```bash
cargo test --bin chess-trainer --quiet
cargo build --release
python3 scripts/design_lint.py
XDG_DATA_HOME=/tmp/ct-perf/data CT_PERF_OUT=/tmp/ct-perf/after.txt \
  target/release/chess-trainer
# real-engine classification audit (runs when Stockfish is installed; the DB
# is optional and adds stored games):
CT_DUMP_DB=/path/to/chess-trainer.sqlite \
  cargo test --release --bin chess-trainer \
  review::pipeline::tests::live_review_dump -- --nocapture
cargo clippy --all-targets -- -D warnings
```

## Step 10 audit: courses, lesson player, auto-commentary and endgames (F34, F42, F45, F46, F47)

Date: 2026-12-17. Scope: the Step 10 brief supplied separately (F42 course
format and engine, F47 course creator, F42/F47 lesson player, F46
auto-commentary, F45/F34 Syzygy endgame drills, Learn hub) replacing the
Learn, Lesson Player and Course Creator shells and the Endgames shell in
Training. Decisions D94 to D99 are in `docs/DECISIONS.md`.

| Feature | Status | Evidence |
|---|---|---|
| F42 `.course` format and engine | DONE | `src/learn/course.rs` reads and writes a zip with `manifest.json` (id, title, author, version, language, licence, created, description, content hash), `lessons/*.pgn` with comments, NAGs, `[%cal]` arrows and `[%csl]` highlights, `quizzes/*.json` and optional assets. Validation rejects bad manifests, hash mismatches, path traversal, duplicate names, symlinks, oversized entries and illegal SAN lines. Content hash is SHA-256 over sorted `path\0sha256(bytes)\n`. Import replays every mainline with shakmaty; export reverses it. Tests cover zip round trip, malformed and malicious archives, and version upgrade keeping progress by lesson key. |
| F42 storage, schema V9/V10 | DONE | `src/data/courses.rs` store: `import_course` on a worker in one transaction, `course_lessons`, `course_lesson`, `delete_course`, `continue_lesson`, `due_lessons`, `save_course_draft`, `save_lesson_position`. V9 adds course metadata, `lessons.lesson_key` with `idx_lessons_course_key` and `course_drafts`; V10 adds `lesson_progress.resume_step`. Version upgrade matches by `(profile_id, slug)`, keeps lesson ids for unchanged keys so `lesson_progress` survives, removes dropped keys and merges duplicate course rows. Every read is profile-scoped. The v4 migration fixture in `src/data/library.rs` rolls back the new objects cleanly. |
| Lesson Player (F42/F47) | DONE | `src/learn/player.rs` pure `Session` state machine for Read, Watch the line, Find the move, Play it out and Quiz, 8 unit tests. `src/ui/screens/lesson.rs` loads off the UI thread, draws the shared board for every kind, accepts any listed answer for Find the move with hint then explanation, plays Play it out against coach engine replies from the given start and stated goal, grades Quiz, records completion through SM-2 `srs::review` and `save_lesson_progress`, and resumes at the saved step. Left/Right step, Enter advances, H hints and Escape returns to Learn; all registered in `shortcuts.rs`, the `?` sheet and Settings > Keyboard. |
| F47 Course Creator | DONE | `src/ui/screens/creator.rs` records lines on the board, edits comments, arrows, square highlights and Find-the-move quizzes with multiple accepted moves, hint and explanation, reorders lessons, previews in the Lesson Player session, validates, exports `.course`, and auto-saves drafts on worker jobs. Engine-generated notes are inserted as editable comments. "Send line to trainer" adds the selected lesson line to a repertoire for the line trainer. Test `three_lesson_course_export_delete_reimport_and_play` builds a Read, FindMove and Quiz course, exports it, deletes, re-imports and plays all three through `Session`. |
| F46 auto-commentary | DONE | `src/review/commentary.rs` extends the Step 5 detectors with 20 themes including pawn structure, king safety and piece activity. `generated_comment(before, mv, judgement, class)` returns a short plain note naming the idea and the engine-preferred move only when the eval swing exceeds 15 win percentage points (`NOTE_WIN_CHANGE = 0.15`), with no filler. 11 unit tests include SAN-replayed fixtures. The Course Creator inserts generated notes into empty comments or appends them for editing. |
| F45 Syzygy manager | DONE | `src/learn/syzygy.rs` parses the published list, sha256 and download metadata, builds a plan limited to 5 pieces or fewer (290 files, 983,957,920 bytes), rewrites paths for a configurable base URL, downloads sequentially with `.part` Range resume, verifies size and SHA-256 per file, writes `.verified.json`, supports pause and delete, and labels unverified content `NOT VERIFIED`. Settings > Endgames has the status, base URL, reload, progress, verify and delete confirm UI. All work runs on worker jobs. Tests cover plan parsing, status labels, probe cache and the missing-table install prompt. |
| F45/F34 probing and drills | DONE | `Prober::open` rejects missing or empty directories with an install prompt naming Settings > Endgames and never falls back silently; probes run through `shakmaty-syzygy` on `io_job` with a cache. `src/learn/endgames.rs` has 11 definitions covering KQK, KRK, KBBK, KBNK, king and pawn opposition, Lucena, Philidor, Vancura, rook against pawn, bishop and pawn, and queen against a pawn on the seventh, with Convert the win and Defend the draw modes. A WDL bucket drop is a Mistake; wins also report extra moves lost against the best DTZ. `src/ui/screens/training.rs` Endgames tab plays the learner against tablebase defence with install prompt, outcome, grade and note. Tests probe known 3-piece positions from `tests/fixtures/syzygy-3` and verify the Lucena drawing-throwing move is a mistake. |
| Verification tool | DONE | `tools/verify_endgames.rs` (binary `verify_endgames`) replays all definitions against a tablebase directory and exits non-zero on any mismatch. `--self-test` feeds a deliberately wrong definition and requires rejection. The test suite and tool agree on all 11 definitions against real tables. |
| Bundled curriculum | DONE | `src/learn/curriculum.rs` seeds `chesstle-endgames` (intro Read lesson plus one PlayItOut per drill) into each profile once; `ensure_curriculum` runs before Learn loads and import keeps progress. Three unit tests. |
| Learn hub | DONE | `src/ui/screens/learn.rs` lists installed courses with progress, a featured continue item, today's due reviews, expandable lessons, import `.course` and create entry points, and an async delete with confirmation and reload. It seeds the bundled curriculum, uses worker jobs for all archive and database work, and keeps `not_yet` for the remaining stub route tests. |
| Perf harness and ledger | DONE | `src/perf/harness.rs` adds `learn_home`, `lesson_player`, `endgames_tab` and `latency_lesson_step`. `docs/PERF.md` records p99 3.191, 3.290, 1.739 and 2.875 ms, and arrow-step input to presented p99 2.864 ms, all under 16.7 ms. |
| Quality gates and docs | DONE | `cargo test --bin chess-trainer` reports 538 passed, 0 failed, 0 ignored; `cargo clippy --all-targets -- -D warnings` is clean; `cargo fmt --check` is clean; `cargo build --release` succeeds; `python3 scripts/design_lint.py` exits 0. `THIRD-PARTY.md` records the Syzygy tables and fixture script; `docs/STEPS.md`, `docs/PLAN.md` and `docs/DECISIONS.md` are updated. |

Honest limits: the 3-5 piece download and SHA verification flow was exercised
against the real Lichess list and real tables while building the verification
tool, but the perf run uses the five committed 3-piece stems and probes only
the KQK drill. The Lesson Player perf scenario covers one 12-ply Read lesson;
Play-it-out engine exchanges are covered by unit and screen tests but not
timed. Endgames thesis positions are 11 curated definitions, all verified
against real tablebase WDL and DTZ, but this is not an exhaustive curriculum.
Steps 11 to 12 and the puzzle trainer (F32, F33) remain unspecified and were
not built.

## Step 11 audit: puzzles, tactics curriculum, player profile and Pathway Map (F32, F43, F51, F52, F53, F54, F55)

Date: 2026-12-17. Scope: the Step 11 brief supplied separately (puzzle pack
builder and F32 Standard-mode puzzle engine, F43 tactics curriculum, F54
personalised mistake puzzles consuming the Step 8 `MistakePracticeRequest`,
F51 player profile, F52 pathway generator, F53 Pathway Map, F55 re-profile
and adapt) replacing the Puzzles and Pathway Map route shells. Decisions D100
to D109 are in `docs/DECISIONS.md`. F33 Rush and Daily are Step 12 text and
were not built.

| Feature | Status | Evidence |
|---|---|---|
| Puzzle pack builder and cap | DONE | `tools/build_puzzle_pack.rs` streams the Lichess puzzle CSV as `.zst` or plain text, filters `Popularity >= 80`, `NbPlays >= 100`, `RatingDeviation <= 90`, balances by primary theme and 400-point rating band, supports `--limit N` (default 300,000) and `--full`, and writes a standalone SQLite pack with `puzzles`, the rating, theme and opening indexes, and `puzzle_pack_meta`. A partial pack is always labelled `SAMPLE <filename>`; only a `--full` export from a file named `lichess_db_puzzle.csv[.zst]` drops the prefix. `assets/puzzles/lichess_db_puzzle.sqlite` (88 MB) holds 300,000 of 3,834,400 matched rows, ratings 400 to 2997, label `SAMPLE lichess_db_puzzle.csv.zst`, built 2026-12-17. 5 builder unit tests, including the label rules and a fixture export read back from the pack. |
| Pack import and schema V11 | DONE | `src/data/puzzles.rs` `find_bundled_pack`, `read_pack_meta`, `import_pack_into` (500-row batches through `Db::import_puzzles`, skipped when the bank already holds the pack's rows, guarded against the interface thread). `App::ensure_puzzle_pack` runs once per database on `db_job`, records the label and SAMPLE flag, and the Puzzles screen shows the label with the counts. Schema V11 adds the pack columns, `puzzle_profile`, `puzzle_band_mastery`, `mistake_puzzles`, `pathway_nodes` keys and layers, `review_moves.alternatives`, `player_profile` counters and the supporting indexes. The V4 rollback test now drops the V11 objects before migrating forward again. `puzzle_pack_import_rejects_hostile_files_and_scopes_attempts` covers corrupt and hostile pack files and profile-scoped attempts. |
| F32 puzzle engine (Standard mode) | DONE | `src/learn/puzzles.rs`: Lichess move order (FEN before the opponent's setup move, `Moves[0]` is the opponent's move, solver moves alternate), stored-move matching plus any move that checkmates, Elo rating from 1500 with K 32 falling to 16 after 30 attempts, selection within 100 rating points with 2x weight for themes below 60% accuracy and a 30-day no-repeat window, band definitions. `Db::select_puzzle` runs the candidate query (theme, opening tag, rating range, 30-day exclusion, LIMIT 800) and picks the best score; `Db::record_puzzle_result` writes `puzzle_attempts`, folds theme accuracy and `puzzle_stats`, updates `puzzle_profile` and band mastery (80% over the last 20 attempts, configurable) and unlocks the next band. 11 engine tests and 14 data tests cover move order, mate-in-N alternatives, Elo, selector weighting, repeat exclusion, mastery unlock and profile isolation. |
| Puzzles screen (F32/F54) | DONE | `src/ui/screens/puzzles.rs`: Standard mode only, board on the shared glass kit, theme/rating/opening filters, rating and streak, hint (next solver move, arrowed on the board), solution, retry, next, pack label with SAMPLE marker, loading/error/empty states. All bank loads, puzzle selection and result writes run on worker jobs. Shortcuts H, S, R and Enter/Space are in `shortcuts.rs`, the `?` sheet and Settings > Keyboard. 4 screen tests. |
| F43 tactics curriculum | DONE | 21 original markdown lessons in `content/tactics/`, one per Lichess puzzle theme, each under 150 words with band focus notes; `src/learn/tactics.rs` parses them, maps other Lichess names by prefix, expands them to four bands (`Under 1200`, `1200 to 1600`, `1600 to 2000`, `2000 plus`) as 84 Read lessons with keys `tactic-<slug>-band-<n>` in the bundled course `chesstle-tactics`, and seeds the course once per profile on a worker. 5 tactic tests (word limit, parse, band keys, course shape, seeding). Theme accuracy and band state are shown in Insights. |
| F54 mistake puzzles | DONE | `src/learn/mistakes.rs` builds drafts from `review_moves` where the user's move lost at least 20 win percentage points, uses the position before the mistake, accepts the engine best move plus every MultiPV 3 alternative within 3 win percentage points, and skips decided positions (under 10 or over 90 win% before the move), single-legal-move positions, duplicates by position hash and missing solutions. `src/data/mistakes.rs` persists `mistake_puzzles` per profile, keeps SRS state on conflict, schedules with the shared SM-2 module and returns the source game, ply, move number and date. The Puzzles screen starts a mistake session from the Insights handoff, a Pathway Mistake node or the mistake list; the banner shows the source game with Open in Review and Exit session. The review pipeline stores the best-move MultiPV alternatives in `review_moves.alternatives`. 3 builder tests, 2 data tests, and the adversarial upsert test (SRS state kept, no cross-profile rows). |
| F51 player profile | DONE | `src/learn/pathway.rs` `build_player_profile` aggregates reviewed games into openings by colour with score and accuracy, first move out of theory, first big evaluation drop, accuracy by phase, missed tactic themes mapped to Lichess theme names, endgame types and conversion, time-trouble behaviour and rating band. `src/data/pathway.rs` persists it in `player_profile` with reviewed-game and recompute counters on `db_job`. Insights adds the profile card, per-theme puzzle accuracy table and a Re-profile button. 6 pathway tests and 4 data pathway tests. |
| F52 pathway generator | DONE | `plan_pathway` produces Opening, Tactic, Mistake, Endgame and Middlegame nodes with `weakness_score = frequency x average win% lost x recency weight` (90-day half-life), keeps the top 12 by default, links prerequisite edges (lesson before puzzles, line before test), uses F43 bands for Tactic nodes, F54 themes for Mistake nodes, only occurred endgame types, Step 9 repertoire openings for Opening nodes, and flags Middlegame pawn-structure nodes as placeholders with a reason. Stable `source_key` strings; `save_pathway_plan` upserts in a transaction and removes stale unpinned/unskipped nodes. The adversarial pathway test checks deterministic recompute, the exact mistake puzzle (FEN before the blunder, accepted moves within 3 win%), the Tactic lesson-to-puzzles edge and profile isolation. |
| F53 Pathway Map | DONE | `src/ui/screens/pathway.rs`: layered layout with a custom painter, only visible nodes and edges painted, drag and wheel pan/zoom plus arrow keys, `+`/`-`, `0` and Enter, all registered in `shortcuts.rs`, the `?` sheet and Settings > Keyboard. Five node states, pinned and skipped markers, next recommended step card, details card with Open step / Pin / Unpin / Skip / Unskip, and click-to-trainer dispatch for lesson, puzzle band, mistake session, endgame, opening line/test and the middlegame placeholder notice. Graph reads and pin/skip writes run on `db_job`. 4 screen tests plus the 300-node perf scenarios. |
| F55 re-profile and adapt | DONE | Recompute after each sync, every 10 newly reviewed games, and on demand from Insights or the Pathway Map. Mastered nodes stay mastered unless weakness climbs back above 0.35 (needs work); new weaknesses add nodes, old strengths fade through the recency weight; pinned and skipped nodes survive regeneration by `source_key` and stale unpinned/unskipped nodes are removed. Covered by the pathway data tests, the adversarial pin test and the app triggers. |
| Perf harness and ledger | DONE | `src/perf/harness.rs` adds `puzzles_open`, `pathway_open_300`, `pathway_pan_zoom`, `latency_puzzles_action` and `latency_pathway_command`; `src/perf/latency.rs` adds the puzzle action and pathway command kinds. `docs/PERF.md` records `puzzles_open` p99 2.331 ms, `pathway_open_300` p99 0.572 ms, `pathway_pan_zoom` p99 1.201 ms, `latency_puzzles_action` p99 3.425 ms with input to presented p99 3.430 ms, and `latency_pathway_command` p99 2.671 ms with input to presented p99 2.977 ms, all under 16.7 ms. |
| Quality gates and docs | DONE | `cargo test` reports 585 passed in the main binary including the 3 new adversarial tests, plus 6 opening-pack, 5 puzzle-pack and 7 endgame-verifier tool tests (603 total), 0 failed, 0 ignored; `cargo clippy --all-targets -- -D warnings` is clean; `cargo fmt --check` is clean; `cargo build --release` succeeds; `python3 scripts/design_lint.py` exits 0 with 0 failures. `THIRD-PARTY.md` records the bundled CC0 Lichess starter pack, its filters, SAMPLE label and rebuild commands, and the authored tactics curriculum. `docs/STEPS.md`, `docs/PLAN.md` and `docs/DECISIONS.md` are updated. |

Done-when walkthrough against tests: an import creates reviewed games and
`review_with_blunder` stores the review; `recompute_profile_and_pathway` then
builds the profile, the mistake puzzle and the pathway (tactic lesson locked
before puzzles, mistake node present), the pathway screen tests prove a Tactic
node opens the right band filter in Puzzles and a Mistake node starts the
mistake session, and `practice_my_mistakes_hands_the_request_to_puzzles` proves
the Insights handoff. The full live flow with a real synced account and a
Stockfish review was not replayed by hand for this audit; it is covered by the
unit, screen and adversarial tests above.

Honest limits: the bundled pack is the 300,000-row SAMPLE starter pack; the
3.8 million-row full export can be built with `--full` and was not imported in
the perf run, so selection latency from a full-pack database is unmeasured.
The perf numbers are from the headless release harness only, and the 300-node
pathway fixture is synthetic rather than a real account's graph. No `design/`
reference image or `docs/SPEC.md` was supplied for Puzzles or the Pathway Map,
so the screens were reviewed through headless tests and the code, not a visual
design review. Middlegame pawn-structure lessons do not exist yet, so those
nodes are flagged placeholders with a notice. The first-time pack import on a
fresh profile database took roughly 14 seconds in the release binary on this
machine; it is a one-time worker job. F33 Rush and Daily are not built because
their text belongs to Step 12.

## Step 12 audit: Rush and Daily puzzles (F33)

Date: 2026-12-18. Rush and Daily extend the Step 11 Standard-mode Puzzles
screen with two timed modes built on the same offline bank and rating record.
The pure rules are in `src/learn/puzzles.rs`, persistence is in
`src/data/puzzles.rs` (schema V11 tables `puzzle_rush_scores` and
`puzzle_daily_results`), and the mode switch and run UI are in
`src/ui/screens/puzzles.rs`.

| Feature | Status | Evidence |
|---|---|---|
| F33 Rush and Daily | DONE | `RushState` runs 3 or 5 minute sessions (`RUSH_SECONDS = [180, 300]`), starts at the user rating minus 300 (`RUSH_START_OFFSET`), climbs 25 rating points per solve (`RUSH_RAMP_PER_SOLVE`), counts a strike per wrong move and ends on the third strike (`RUSH_STRIKES = 3`) or at zero (`tick`, `answer`, `target_rating`). `Db::select_rush_puzzle` picks the nearest puzzle to the target rating excluding ids already used in the run; `Db::save_rush_score` and `Db::rush_high_scores` store and rank scores per profile and time control. Daily derives a deterministic FNV-1a seed from date and band (`daily_seed`, `daily_index`), `Db::select_daily_puzzle` orders candidates by id so the same date and band give every profile the same position, and `Db::save_daily_result` / `Db::daily_result` keep one result per profile and day. The Puzzles screen adds a Standard / Rush / Daily mode switch, the Rush timer, strikes, score, saved best scores for 3 and 5 minutes, and the Daily position with its saved result and completion duration. Tests: `rush_ramps_from_minus_three_hundred_and_ends_on_three_strikes_or_time`, `daily_seed_is_stable_for_date_and_band`, `rush_scores_are_ranked_per_profile_and_time_control`, `daily_selection_is_identical_for_same_date_and_band_across_profiles`; perf scenarios `puzzles_rush` and `puzzles_daily` (see `docs/PERF.md`). |

Limits: no `design/` reference image exists for the Puzzles screen, so the
mode switch and run panels were checked through code and headless tests only.

## Step 12 audit: Vision trainer and blindfold (F35)

Date: 2026-12-18. The Vision trainer lives in the Training route as its own
tab and the Live Game gains a blindfold toggle that reuses the same board
input paths.

| Feature | Status | Evidence |
|---|---|---|
| F35 Vision and blindfold | DONE | `src/learn/vision.rs` provides Coordinate, Square colour and Knight path drills with deterministic prompts (`prompt_for`, `next_seed`), legal shortest knight paths (`knight_path`, `is_knight_step`) and square names and colours. `src/data/vision.rs` saves and ranks best scores per profile and drill (`save_vision_score`, `vision_scores`). `src/ui/screens/vision.rs` draws the Vision tab under Training with a timed round, click and typed square input, drill and colour controls, keyboard shortcuts registered in `shortcuts.rs`, and saved scores. Live Game toggles `LiveGameState::blindfold`; `BoardOverlay.blindfold` hides all pieces while keeping click and typed SAN/UCI moves working (`src/ui/board.rs`, `src/ui/screens/live_game.rs`). Tests: `squares_names_and_colours_follow_chessboard_rules`, `knight_paths_are_legal_and_shortest`, `prompts_are_deterministic_and_knight_targets_have_a_short_path`, `vision_scores_are_ranked_and_profile_scoped`, `vision_state_defaults_to_coordinate_and_starts_saved`; perf scenario `vision_trainer`. |

Limits: the perf scenario measures the coordinate grid round; blindfold play
with a live engine was exercised through tests, not a perf scenario, and no
`design/` reference image exists for the Vision tab.

## Step 12 audit: Theme Editor (F36)

Date: 2026-12-18. The Theme Editor route edits the live theme tokens and board
skin with shipped presets, editable custom slots, button state previews and
JSON import/export.

| Feature | Status | Evidence |
|---|---|---|
| F36 Theme Editor | DONE | `src/theme/mod.rs` ships Royal Black and Wood plus two editable slots (`custom_1`, `custom_2`), `reset_slot`, JSON round trip and validation that refuses near-white backgrounds and radii off the 0/2/4/6/8 scale; `ThemeStore::apply` disables egui animations. `src/ui/screens/theme_editor.rs` has the preset segmented list, New, Duplicate, Rename, Reset, token and board skin edits, live preview, Export JSON / Import JSON through worker file jobs, and a preview panel that shows Normal / Hover / Pressed button states through `widgets::ButtonVisualState`, `button_preview` and `button_frame_state`, a real board preview and the piece textures. Tests: `every_preset_passes_validation_and_design_limits`, `white_background_and_off_scale_radius_are_refused`, `theme_json_round_trips_and_slots_reset`, `theme_apply_disables_egui_animations`, `cards_and_buttons_paint_flat_fills_without_meshes`; perf scenario `theme_editor`. |

Limits: the editor has no dedicated screen-level unit tests beyond the theme
and widget tests above and the `theme_editor` perf scenario; no `design/`
reference image exists for the Theme Editor, so layout was checked through
code and headless drawing.

## Step 12 audit: shortcuts and usability (F37)

Date: 2026-12-18. F37 completes the keyboard audit so every sidebar route is
reachable and operable without a mouse. The `?` sheet, Settings > Keyboard and
`SHORTCUTS` in `src/shortcuts.rs` share one table; `HANDLED_SHORTCUTS` mirrors
the handlers and `shortcut_table_matches_the_handler_registry` fails on any
drift.

| Feature | Status | Evidence |
|---|---|---|
| F37 shortcut and usability completion | DONE | Per-screen key enums and `handle_shortcut` entry points were added for Vision (`StartStop`, `Drill`, `Light`, `Dark`, typed square), Training (typed Endgames moves, Alt+1/2/3 tab switch, tab-aware flip/cancel/FEN), Lesson Player (quiz 1 to 9, typed Find-the-move/Play-it-out moves), Review Queue (Enter/P/X), Course Creator (M, Enter, Left/Right, C, V, E), Game Catalog (/, Enter, Space, Q, C), Calibration (Enter/X), Accounts (S), Learn (Enter/P/C), Home (G/S) and Insights (R/M/T). `FreeBoard` and Live Game accept typed SAN/UCI moves with Enter for mouse-free play and review. The shortcut table gained sections for every new screen and the general typed-move and Tab rows; 14 shortcut tests plus the new table-vs-handler, screen-routing and free-board typed-move tests pass. |

Limits: the visual check is limited to code and headless tests because the
`design/` reference images are not present in the workspace.

## Step 12 audit: Stockfish version and updates (F38)

Date: 2026-12-18. The engine identity is read from the UCI handshake and shown
in Settings > Engine as `id name <engine id>`. Updates are opt-in only: no
network request happens on launch or while the screen is idle.

| Feature | Status | Evidence |
|---|---|---|
| F38 engine version display and opt-in update | DONE | `src/engine/update.rs` parses the official GitHub release JSON, selects the archive for the current platform, requires the release `sha256` digest, streams the download, checks SHA-256, extracts the binary (`.tar.gz` with flate2 or `.zip`), stages it and atomically installs under `data_dir()/engine`. The current binary and metadata move to `engine/previous`, so Roll back swaps them back and can be reversed. `engine::discover()` prefers the installed update. Settings > Engine shows `id name`, running version, latest release status, asset size/digest, progress, Check for updates, Download and install, and Roll back. Any network failure or digest mismatch is labelled NOT VERIFIED and leaves the installed engine untouched. Stored reviews keep `reviews.engine_name`/`engine_version` and `StoredReview::engine_label()` is still displayed in Game Review. 7 updater tests cover release parsing, digest rejection, version comparison, checksum mismatch/unavailable status, rollback, and tar/zip extraction. |

Live check: the official endpoint returned tag `sf_19` with asset digest
`sha256:9defc0d4e55d49c65a6d042f3e571a39fcea499ade6dbe741b53b8c65e03611f`;
the downloaded archive matched that hash and its layout matched the extractor.

## Step 12 audit: middle-game curriculum (F44)

Date: 2026-12-18. The bundled `chesstle-middlegame` course ships 15 original
lessons: nine on pawn structures (isolated queen's pawn, Carlsbad, Maroczy
bind, hedgehog, French chain, Caro-Kann structure, Sicilian structures,
King's Indian structures, Stonewall) and six on plans, piece activity, king
safety and prophylaxis, plus a pawn-structure primer. Lesson bodies live in
`content/middlegame/` and are compiled into the course.

| Feature | Status | Evidence |
|---|---|---|
| F44 middle-game curriculum | DONE | `src/learn/middlegame.rs` builds and validates the course in the Step 10 `.course` format (CC-BY-4.0, lessons under 200 words, ASCII, model lines replayed to legal SAN). Read lessons carry annotated model continuations; Find the plan lessons give a position from a verified line prefix, at least two plan choices with an accepted answer and explanation, replay the model continuation on selection, and ask the coach engine (400 ms, depth 14) to score the resulting position before marking the lesson complete. `LessonKind::FindPlan` is supported in the course format, PGN `PuzzleTheme`/`Opening` tags, JSON payload, creator editor and preview, lesson player, and validation. Each lesson links to a matching puzzle theme and opening; the Lesson Player shows Practise puzzles and Opening buttons that open the theme in Puzzles or prefill the Training opening search. Learn seeds the course once per profile and Pathway Map middlegame nodes now map to real lesson keys instead of placeholders. 6 middlegame tests cover course shape, word limit, legal FEN/model lines, mapping, export/import round trip and seeding; `learn::player::tests::find_plan_scores_the_choice_and_completes_after_engine_score` covers the plan state machine. `cargo test --bin chess-trainer` reports 614 passed, 0 failed, 0 ignored; clippy `-D warnings`, `cargo fmt --check` and `python3 scripts/design_lint.py` are clean. |

Limits: no `design/` reference image exists for the Lesson Player, so the new
plan panel was checked through code and headless tests rather than a visual
review. The model lines are short teaching continuations, not full annotated
master games, and the engine score is a short fixed-depth review rather than a
deep analysis.

## Step 12 audit: Today daily plan (F48)

Date: 2026-12-18. The Home dashboard now opens with a Today panel that builds
a daily session from capped due SRS items, the next pathway nodes, a puzzle
set on the weakest theme and one unreviewed game. The pure builder lives in
`src/learn/today.rs`; persistence, sync and the SRS updates live in
`src/data/today.rs`; the panel and action routing live in
`src/ui/screens/home.rs`.

| Feature | Status | Evidence |
|---|---|---|
| F48 Today daily plan | DONE | `TimeBox` offers 10, 20 and 40 minutes with caps reviews/pathway/puzzles/game of 2/1/3/1, 4/2/6/1 and 8/3/10/1; `build_plan` fills due lessons, repertoire lines and mistake puzzles under one shared review cap (in that order), non-locked non-skipped pathway nodes, a puzzle set keyed `puzzles:{weakest\|mixed}` (up to 10 steps) and one unreviewed game. Changing the time box carries completed items by key. The plan snapshot is stored per profile in setting `today.plan` tagged with its day (stale days are ignored), `today_days` and `today_progress` hold the streak and per-module aggregates, and `today_streak` counts consecutive days with at least one completed item (ending yesterday when today is untouched). Finishing an item is idempotent and advances the affected lesson, repertoire line or mistake SRS schedule through the shared SM-2 module; `sync_today_plan` completes items already finished elsewhere (lesson completed, repertoire/mistake not due, puzzle attempts today, reviewed game). Home renders the Today card first with the streak chip, time-box buttons, progress bar, module rows and item rows (Start, Start set, Mark done), and each action routes to its real screen (Lesson Player, Training line drill, mistake session, theme puzzle set, Endgames, opening search, Puzzles or Game Review). The old hero band and quick-action row were removed. 12 unit tests cover time-box caps, carry-over, weakest theme, puzzle steps, empty plan, persistence, profile isolation, streak chains and the SRS sync; 5 Home tests cover loading, empty-plan drawing, stale marking on return, action routing and time-box persistence. `cargo test --bin chess-trainer` reports 631 passed, 0 failed, 0 ignored; clippy `-D warnings`, `cargo fmt --check` and `python3 scripts/design_lint.py` are clean. |

Limits: no `design/` reference image exists for the Home screen, so the layout
was checked through code and headless tests rather than a visual review. The
Today panel uses an in-memory database in the screen tests; the file-backed
worker path is covered by the shared worker-job tests and the `today_idle`
perf scenario. Streaks are stored in UTC day strings from `format_date`.

## Step 12 audit: starter content pack (F49)

Date: 2026-12-18. A fresh install starts learning offline with no downloads.
`src/learn/starter.rs` records the starter components and their licences,
installs the bundled courses into a profile and verifies the bundled files;
`content/README.md` lists every component, source, licence, shipped file and
rebuild command, and is linked from `README.md` and `THIRD-PARTY.md`.

| Feature | Status | Evidence |
|---|---|---|
| F49 starter content pack | DONE | Opening tree pack and named lines: `assets/openings/lichess_2013-01.sqlite` (121,332 Lichess 2013-01 games, 1,703 positions, 3,301 moves) and the five CC0 `chess-openings` TSVs (3,000+ lines) import once per database on a worker through `learn::opening_pack::find_bundled_pack` and `learn::library`. Starter puzzle pack: `assets/puzzles/lichess_db_puzzle.sqlite` holds 300,000 SAMPLE rows across ratings 400 to 2997 and imports once on a worker from Home. Tactics lessons: 21 themes in `content/tactics/` expanded to 84 lessons in `chesstle-tactics`. Endgame course: intro plus 11 Play-it-out drills in `chesstle-endgames` with positions checked by `tools/verify_endgames.rs`. Middle-game course: 15 lessons in `content/middlegame/` compiled into `chesstle-middlegame`. `install_starter_courses` seeds all three courses from Home, Learn and Pathway through one call. `content/README.md` and `THIRD-PARTY.md` list every source and licence. 3 starter tests verify the manifest, the bundled files (opening library parses with 0 skipped, opening pack and puzzle pack non-empty and readable) and a fresh profile receiving all 3 courses with formulas matching drills, theme bands and lessons; each component also has its own unit tests. `cargo test --bin chess-trainer` is run with the final regression; clippy and fmt are clean. |

Limits: the starter puzzle pack is the 300,000-row SAMPLE, not the 3.8 million
row full export, and the opening tree covers one month of Lichess rated games.
The fresh-install test uses an in-memory database and checks the bundled files
from the source tree; the release installer packaging is verified separately in
the release artefact check.

## Step 12 audit: release pipeline and artefacts

Date: 2026-12-18. The release pipeline adds a build-time version stamp, a
generated third-party notices file and per-platform packaging scripts and CI.
`build.rs` emits `CHESSTLE_VERSION_STAMP` as `<Cargo version>+<git short sha7>`
unless `CHESSTLE_VERSION_STAMP` is set, and watches both `.git/HEAD` and the
resolved branch ref so a new commit refreshes the stamp. `src/version.rs`
exposes `STAMP` and `display()`; `--version` and `-V` print
`Chesstle <stamp>` and Settings > About shows the same line.
`scripts/make_notices.py` renders `THIRD-PARTY-NOTICES.txt` at package time from
`THIRD-PARTY.md`, `content/README.md`, `LICENSE`, the OFL text, Stockfish
`AUTHORS` and `Copying.txt`, and every package in `Cargo.lock`.
`scripts/fetch_stockfish.py` resolves and checksum-verifies official Stockfish
19 for Windows and macOS; the Linux engine is the bundled
`assets/engine/linux-x86-64/stockfish`. `scripts/package.py` stages the binary,
engine, starter packs, fonts, pieces, icons, `VERSION`, `content/README.md`,
`THIRD-PARTY.md`, `LICENSE` and the generated notices, then builds portable
tar.gz/zip, deb, AppImage, Windows installer (Inno Setup) and macOS app/dmg.
`.github/workflows/release.yml` runs Linux, Windows and macOS jobs on `v*` tags
or manual dispatch and a publish job that attaches all artefacts and their
`SHA256SUMS-<platform>.txt` files to a GitHub release.

| Artefact | Platform | Status | Evidence |
|---|---|---|---|
| `Chesstle-<stamp>-linux-amd64.tar.gz` | Linux x86_64 | VERIFIED | built locally with `scripts/package.py`, extracted; binary `--version`, `VERSION`, `THIRD-PARTY-NOTICES.txt`, bundled Stockfish `AUTHORS`/`Copying.txt`/`stockfish`, opening pack and 300,000-row puzzle pack present |
| `chesstle_0.1.0_amd64.deb` | Linux x86_64 | VERIFIED | built locally; `dpkg-deb -I` shows `Version: 0.1.0`, `Architecture: amd64` and dependency list; extracted binary `--version`; `/usr/bin/chesstle` symlink, desktop entry and 256 px icon present |
| `Chesstle-<stamp>-linux-x86_64.AppImage` | Linux x86_64 | VERIFIED | built locally with appimagetool; `--appimage-extract` succeeds; `AppRun --version`, `VERSION`, bundled engine and assets present |
| Windows setup exe and portable zip | Windows x86_64 | NOT VERIFIED | built only by the `windows` job in `.github/workflows/release.yml` with Inno Setup and `fetch_stockfish.py`; no Windows host or wine/ISCC on this machine |
| macOS dmg and app bundle | macOS universal | NOT VERIFIED | built only by the `macos` job in `.github/workflows/release.yml` with `hdiutil` and `fetch_stockfish.py`; no macOS host (`iconutil`, `sips`, `hdiutil` absent) on this machine |

Local Linux verification used the binary built from commit `79a66c8` with
stamp `0.1.0+79a66c8`, packaged with
`python3 scripts/package.py --platform linux --binary target/release/chess-trainer --engine-dir assets/engine/linux-x86-64 --out dist --formats portable,deb,appimage --appimagetool /tmp/opencode/appimagetool-x86_64.AppImage --stamp 0.1.0+79a66c8`.
The generated notices file is 130,676 bytes and lists 515 Cargo.lock entries
(514 crates plus the workspace crate). `SHA256SUMS-linux-x86_64.txt` in
`dist/linux/` records the three checksums:

| Artefact | Bytes | SHA-256 |
|---|---:|---|
| `Chesstle-0.1.0+79a66c8-linux-amd64.tar.gz` | 126,338,612 | `c3d99b33804e4a07ff4731e496d41d466eb35c1eaa0a80a7ad03d9938e134cdd` |
| `chesstle_0.1.0_amd64.deb` | 112,625,820 | `d87953d21ea7320c30927ca1f047b67dff3f0796d28ac2493b793ad9ba6906bc` |
| `Chesstle-0.1.0+79a66c8-linux-x86_64.AppImage` | 122,464,760 | `cfb461cb9e01dbe119caf3967360dc06a0dca5354e2c7dc533cab061fb472fb1` |

The release code commit is `79a66c8` (docs follow in a separate commit), and
the binary, `VERSION` and artefacts all carry `0.1.0+79a66c8`. The artefacts live in `dist/` which is
ignored by git; the workflow rebuilds them per platform. Honest limits: the CI
workflow itself has not run on GitHub from this workspace, and the Windows and
macOS artefacts are therefore NOT VERIFIED.

## Final regression and F1 to F55 compliance

Date: 2026-12-18. Final checks on the release code: `cargo test --bin
chess-trainer` (including `tests/adversarial/mod.rs`) reports 635 passed, 0
failed, 0 ignored; the tool test targets add 6 opening-pack, 5 puzzle-pack and
7 endgame-verifier tests (653 total across all targets, 0 failed, 0 ignored);
`cargo clippy --all-targets -- -D warnings` is clean; `cargo fmt --check` is
clean; `python3 scripts/design_lint.py` exits 0 with 0 failures; the release
build succeeds and `--version` prints the stamped version. Earlier Step 12
rows in this file cite the test counts at the commit that delivered them (614
for F44, 631 for F48, 635 for the full binary); this final run is the release
gate. Perf evidence for every new Step 12 screen is in `docs/PERF.md`.

| Feature | Final status | Proving file and test / evidence |
|---|---|---|
| F1 Foundation shell, glass system, SQLite, profiles | DONE | `src/ui/widgets.rs` shared themed controls; `themed_text_controls_allocate_their_full_box`, `limited_text_field_enforces_its_character_limit`, `stub_specs_only_describe_routes_still_waiting_on_a_step`; schema V11 migration tests |
| F2 Stockfish 19 UCI integration | DONE | `src/engine/` event router, coalescer and think delay; `obvious_recaptures_and_forced_moves_are_recognised`, `a_due_zero_delay_go_is_scheduled_in_the_same_frame`; real Stockfish 19 verification above |
| F3 Chess core and board | DONE | `src/ui/badges.rs`, `src/ui/board.rs`; `badge_diameter_scales_with_square_and_clamps`, `badge_colors_follow_class_and_override_last_move`; blindfold overlay tests |
| F4 Performance foundation | PARTIAL | `src/perf/harness.rs`, F3 overlay and `docs/PERF.md`; all measured p99 at or below 16.7 ms; documented gap: GPU present/paced display FPS not measured and a few user-initiated file actions remain synchronous (P3 backlog) |
| F5 Multi-profile support | DONE | `src/data/` profile scoping; `queue_and_catalog_reads_are_revalidated_when_data_changes`, `cached_settings_see_writes_immediately`, adversarial isolation tests |
| F6 Bot ladder | DONE | `src/data/` read-model cache; cache revalidation tests; ladder screen tests |
| F7 Dynamic engine strength | DONE | `src/engine/` UCI_Elo bands and weakening layer; `stronger_beats_weaker` |
| F8 Calibration tool | DONE | `src/learn/calibration.rs`; calibration run/report tests; cached calibration reads |
| F9 Custom bot builder | DONE | `src/ui/screens/bot_builder.rs`; `limited_text_field_enforces_its_character_limit`; export/import validation tests |
| F10 Gameplay controls | DONE | `src/ui/screens/live_game.rs`; `a_takeback_restores_the_position_and_the_turn_mark`, `browsing_history_is_read_only_and_returns_to_live`, `keyboard_navigation_works_in_live_history_without_clicking_the_board` |
| F11 Live evaluation | DONE | `src/ui/` eval bar; `eval_smoothing_interpolates_and_snaps_on_reset`, `browsing_precomputes_the_position_once_per_ply` |
| F12 Per-move classification | DONE | `review_config.toml`, `src/review/`; 34 classification fixtures and real Stockfish 19 verification above |
| F13 Coach explanations | DONE | `src/review/commentary.rs`; `every_theme_has_a_distinct_label`, `a_note_states_move_theme_engine_swing_and_consequence`, `a_lost_position_is_described_from_the_movers_side` |
| F14 Coach strictness | DONE | `src/data/settings.rs` and coach UI; coach and settings suite |
| F15 Game Review | DONE | `src/ui/screens/game_review.rs` precomputed series, virtualized moves, vector badges and keyboard table; review screen tests; `review_open` perf |
| F16 Opening recognition and explorer | DONE | `src/learn/options.rs`, explorer index; opening explorer tests |
| F17 Free analysis board | DONE | `src/ui/screens/free_board.rs`, PGN tree; PGN variation round-trip tests, `paste_event_loads_a_fen_and_a_pgn_into_the_analysis_board` |
| F18 Chess.com importer | DONE | `src/data/import_chesscom.rs`; offline suites and live run in `CHECKLIST-STEPS-1-5.md` |
| F19 Lichess importer | DONE | `src/data/import_lichess.rs`; streaming and filter tests, live run in `CHECKLIST-STEPS-1-5.md` |
| F20 Linked accounts | DONE | `src/ui/screens/accounts.rs`, schema V5 migration; account tests and cache revalidation |
| F21 Incremental sync | DONE | `src/data/sync.rs` unique URL index and cursor; repeat-sync duplicate test |
| F22 Import and review filters | DONE | `ImportFilters::matches` shared by both importers and queue; filter tests |
| F23 Offline storage | DONE | `src/data/mod.rs` SQLite WAL and migrations; migration and reopen tests |
| F24 Background review queue | DONE | `src/data/queue.rs`, queue screen; queue persistence, failure, pause/resume/cancel tests |
| F25 Low-CPU review mode | DONE | `src/review/queue.rs` thread/depth cap and pause; live queue CPU evidence in prior audit |
| F26 Review caching | DONE | `the_identity_changes_with_the_budget_and_not_with_the_thresholds`, `a_pass_persists_and_reopens_without_recalculation` |
| F27 Consistent grading | DONE | `every_move_is_graded_from_the_two_evaluations_around_it`; real-engine harness stored `Stockfish 19` |
| F28 Insights dashboard and stat cards | DONE | `src/ui/screens/insights.rs`, `src/data/analytics.rs`; Step 8 tests |
| F29 Phase accuracy and weakness report | DONE | `src/data/analytics.rs`; bucket source deep links clamped to last ply |
| F30 White and Black repertoire | DONE | `src/data/analytics.rs`; opening summary and source tests |
| F31 Practice My Mistakes entry | DONE | `MistakePracticeRequest` handoff; `practice_my_mistakes_hands_the_request_to_puzzles` |
| F32 Puzzle engine and Standard mode | DONE | `src/learn/puzzles.rs`, `src/data/puzzles.rs`; 11 engine and 14 data tests; `puzzles_open` p99 2.331 ms |
| F33 Rush and Daily puzzles | DONE | `src/learn/puzzles.rs`, `src/data/puzzles.rs`, `src/ui/screens/puzzles.rs`; `rush_ramps_from_minus_three_hundred_and_ends_on_three_strikes_or_time`, `daily_seed_is_stable_for_date_and_band`, `rush_scores_are_ranked_per_profile_and_time_control`, `daily_selection_is_identical_for_same_date_and_band_across_profiles` |
| F34 Endgame drills and curriculum | DONE | `src/learn/endgames.rs`, `src/learn/curriculum.rs`; verified drills and `tools/verify_endgames.rs --self-test` |
| F35 Vision and blindfold | DONE | `src/learn/vision.rs`, `src/data/vision.rs`, `src/ui/screens/vision.rs`, `src/ui/board.rs`; vision tests and `vision_trainer` perf |
| F36 Theme Editor | DONE | `src/theme/mod.rs`, `src/ui/screens/theme_editor.rs`, `src/ui/widgets.rs`; theme validation, JSON round trip and animation tests; `theme_editor` perf |
| F37 Shortcut and usability completion | DONE | `src/shortcuts.rs`; `shortcut_table_matches_the_handler_registry` and route tests; D110 |
| F38 Stockfish version and opt-in updates | DONE | `src/engine/update.rs`; 7 updater tests; live `sf_19` digest check above; D111 |
| F39 Opening library and explorer | DONE | `src/learn/library.rs`, `src/data/openings.rs`; library and explorer tests; D88 to D93 |
| F40 Line trainer | DONE | `src/learn/trainer.rs`, `src/ui/screens/training.rs`; trainer tests; `training_explore`/`training_drill` perf |
| F41 Repertoire builder | DONE | `src/learn/repertoire.rs`; repertoire rule tests |
| F42 Course format, storage and Lesson Player | DONE | `src/learn/course.rs`, `src/data/courses.rs`, `src/learn/player.rs`, `src/ui/screens/lesson.rs`; course and player tests |
| F43 Tactics curriculum | DONE | `content/tactics/`, `src/learn/tactics.rs`; 5 tactics tests; mastery unlock tests |
| F44 Middle-game curriculum | DONE | `content/middlegame/`, `src/learn/middlegame.rs`; 6 middlegame tests; `find_plan_scores_the_choice_and_completes_after_engine_score` |
| F45 Syzygy manager and prober | DONE | `src/learn/syzygy.rs`, Settings > Endgames, `tools/verify_endgames.rs`; plan, verification, cache and prompt tests |
| F46 Auto-commentary | DONE | `src/review/commentary.rs`; 20 themes and `generated_comment` tests in creator and review |
| F47 Course Creator | DONE | `src/ui/screens/creator.rs`; `three_lesson_course_export_delete_reimport_and_play` |
| F48 Today daily plan | DONE | `src/learn/today.rs`, `src/data/today.rs`, `src/ui/screens/home.rs`; 12 builder/data tests and 5 Home tests; `today_idle` perf |
| F49 Starter content pack | DONE | `src/learn/starter.rs`, `content/README.md`, `THIRD-PARTY.md`; 3 starter tests and per-component tests |
| F50 Offline opening tree pack tool | DONE | `src/learn/opening_pack.rs`, `tools/build_opening_pack.rs`; builder tests and pack metadata |
| F51 Player profile | DONE | `src/learn/pathway.rs`, `src/data/pathway.rs`; profile snapshot and recompute tests |
| F52 Pathway generator | DONE | `plan_pathway`, `save_pathway_plan`; ranking, edge, pin/skip and deterministic recompute tests |
| F53 Pathway Map | DONE | `src/ui/screens/pathway.rs`; 4 screen tests; `pathway_open_300` p99 0.572 ms |
| F54 Mistake puzzles | DONE | `src/learn/mistakes.rs`, `src/data/mistakes.rs`, Puzzles mistake session; builder/data tests and adversarial upsert test |
| F55 Re-profile and adapt | DONE | Recompute triggers, mastered/failed/new/faded behaviour, pin/skip survival; data and adversarial pin tests |

No feature is MISSING. F4 is PARTIAL only for the documented, non-functional
gaps (GPU present/FPS not measured on a display; a few user-initiated file
operations stay synchronous); every Step 12 screen meets the p99 target in the
headless release harness. Visual review was limited to code and headless tests
because `design/` reference images are absent from the workspace.
