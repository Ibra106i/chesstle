# Requirement checklist — Steps 1–5 of 12

Everything the bundle asked for from the global instructions through the end of
Step 5, audited against the code on disk rather than against intention.

Legend: **met** — implemented and tested; **partial** — implemented with a named
limitation; **shell** — route and honest empty state exist, subsystem arrives in a
later step; **not done** — absent.

Audit date: 2026-12-14. Build: warning-free. Tests: 163 passed, 0 failed, 1 ignored.

---

## Global instructions

| # | Requirement | Status | Evidence / limitation |
|---|---|---|---|
| G1 | Rust, egui/eframe, glow, shakmaty, pgn-reader, Stockfish 19 UCI, rusqlite bundled, serde, ureq, resvg/usvg/tiny-skia, rodio, rfd, directories, zstd, tracing, shakmaty-syzygy | partial | All present in `Cargo.toml`. `shakmaty-syzygy` is declared but not imported; tablebases reach the engine only as a `SyzygyPath` option. |
| G2 | No Electron, webview, web frontend or cloud backend | met | Native eframe binary only. |
| G3 | Modular layout: app, ui, engine, chess_core, review, import, learn, data, assets, theme | partial | `app`, `ui`, `engine`, `chess_core`, `review`, `data`, `assets`, `theme` exist, plus `perf`, `session`, `sound`. `import` and `learn` do not exist yet (Steps 7 and 9). |
| G4 | Royal Black tokens exactly as specified | met | `theme/mod.rs`, verified against the screenshots. |
| G5 | Wood tokens exactly as specified | met | Sampled from a rendered frame: board `#8A5A33`, panel `#362417`. |
| G6 | No light theme | met | Both `Theme::Dark` and `Theme::Light` egui slots are set to the active preset. |
| G7 | Inter for UI, JetBrains Mono for eval/clocks/moves | met | `assets/fonts`, `fonts::prose`/`fonts::mono`. |
| G8 | Liquid-glass treatment on every control, painter layers not blur | partial | Cards, buttons, chips, tabs, toggles, segmented, sliders and progress all drawn this way. Text fields are inconsistent: the bot builder draws its own border, while profile rename, theme editor and calibration use a bare `TextEdit`. |
| G9 | Persistent sidebar | met | Sixteen routes, grouped, with a profile switcher. |
| G10 | Persistent footer with RAM, CPU, Stockfish version, Low-end status | met | Live values from `sysinfo`; footer reads `RAM 7842 MB / 15.5 GB · CPU 94% · Stockfish 19 · Elo 1320–3190 (bundled)`. |
| G11 | 12 supplied screens plus 6 additional interfaces | shell | All 18 routes exist. Game Review, Accounts & Import, Insights, Puzzles, Opening & Endgame Training and Pathway Map / Course Creator / Lesson Player / Review Queue render reference headers, real stored counts and an honest "arrives in Step N" notice. |
| G12 | Never fake ratings, reviews, statistics, engine results or progress | met | The rating sparkline plots stored game ratings or says "Import games to build a rating trend"; the puzzle card says "Puzzle bank not installed"; every engine number comes from a real search. |
| G13 | Loading, error, empty, success and cancellation states | met | Toasts, engine status panel, empty states per card, cancel/stop on a running search. |
| G14 | Profile isolation for all personal data | met | Every personal query is scoped by `profile_id`; tested. |
| G15 | Engine, network and database work off the UI thread | met | Worker threads plus one polled event channel. |
| G16 | Preserve working code across steps | met | No module was rewritten for convenience. |
| G17 | No TODOs, dummy implementations or permanently disabled features | met | `rg 'todo!|unimplemented!|TODO|FIXME'` returns nothing. |
| G18 | Tests written alongside functionality | met | 163 tests. |
| G19 | Compile and run tests after every step | met | Every step ended on a clean build and a full pass. |
| G20 | GPL-3 compatibility and asset licences | met | `LICENSE` is GPL-3.0; `THIRD-PARTY.md` records the engine, fonts and piece set. |

---

## Step 1 — foundation, shell, database

| # | Requirement | Status | Evidence / limitation |
|---|---|---|---|
| 1A1 | Cargo project with eframe/egui, glow, platform deps, dev/release profiles, asset layout, metadata, cross-platform paths, tracing | met | `Cargo.toml`, `assets/`, `directories`-based `data_dir()`. |
| 1A2 | Not one enormous `main.rs` | met | `main.rs` is a launcher. |
| 1B1 | Startup, shutdown, window sizing and resizing | met | |
| 1B2 | Persistent sidebar, navigation state | met | Route persisted under `ui.route`. |
| 1B3 | Bottom system-monitor strip | met | |
| 1B4 | Consistent panel and widget components | met | `ui/widgets.rs`. |
| 1B5 | Loading and error presentation | met | |
| 1B6 | Keyboard focus management | partial | One `request_focus(Id::NULL)` on route change. No explicit tab order, no focus trap in the profile dialogs. |
| 1B7 | Responsive at reasonable desktop sizes | met | Panels use available width; checked at 1440×920. |
| 1C1 | All twelve screen routes created immediately | met | `Route::SUPPLIED`. |
| 1C2 | Correct layout structure and component placement per design | shell | Five supplied screens (Review, Accounts, Insights, Puzzles, Training) render structure plus honest empty state, not the finished layout. |
| 1C3 | Home as initial route with greeting, Play a Bot hero, Daily Puzzle, Review Last Game, Resume Training, rating sparkline, recent games | met | All seven sections present; the data-driven ones show honest empty states. |
| 1D1 | Design-token system, Royal Black, Wood, custom structure, live application | met | `theme/mod.rs`, 44 tokens. |
| 1D2 | Glass surfaces, buttons, inputs, tabs, chips, toggles, segmented, sliders | partial | Inputs as G8. |
| 1D3 | Consistent focus, hover and pressed states | met | `widgets::button` has all three. |
| 1E1 | rusqlite with bundled SQLite, migrations, central access layer | met | `data/mod.rs`, `SCHEMA_VERSION = 2`. |
| 1E2 | Full schema, all 23 named tables | met | 26 tables: the 23 plus `blob_settings`, `calibration_anchors`, `settings`. Keys, foreign keys, indexes and cascade deletes present. |
| 1E3 | Profile isolation on every personal table | met | Tested. |
| 1F1 | Create, select, edit, avatar, switch, persist active profile, separate settings and records | met | Tested. |
| 1F2 | Switching never exposes another profile's data | met | Tested across games, bots, calibration and settings. |
| 1G1 | Perf model: threads, hash, depth/node budgets, RAM limits, low-end preset, animation control, repaint-on-demand | met | `perf`, Settings → Analysis budgets. |
| 1G2 | Footer reports real system information | met | |

---

## Step 2 — chess core, board, Stockfish

| # | Requirement | Status | Evidence / limitation |
|---|---|---|---|
| 2A1 | Board state, legal moves, validation, SAN, FEN, history, check/mate | met | shakmaty; tested. |
| 2A2 | Castling, en passant, promotion, draws, repetition | met | Tested, including threefold and fifty-move. |
| 2A3 | Zobrist position hashing | met | `Zobrist64` via shakmaty; transposition test. |
| 2A4 | pgn-reader for PGN parsing | met | `chess_core` visitor. |
| 2A5 | No hand-rolled rules where the library provides them | met | |
| 2B1 | 8×8, correct alternating squares, SVG pieces, texture cache | met | Cburnett set, rendered once per size bucket. |
| 2B2 | Drag-and-drop and click-to-select/click-to-move | met | Both paths; drag state kept in `BoardState`. |
| 2B3 | Legal move indicators, selection highlight, last-move highlight, check indicator | met | |
| 2B4 | Board flipping, move history, FEN and SAN integration | met | |
| 2C1 | Bundle Stockfish 19 and NNUE assets | met | `assets/engine/linux-x86-64/stockfish`; discovery prefers it. |
| 2C2 | UCI layer: process, handshake, identification, options, position, go, bestmove, info | met | |
| 2C3 | Termination, clean shutdown, crash detection, automatic recovery | met | `Recovery` with a failure budget per window. |
| 2C4 | Never run synchronous engine communication on the UI thread | met | |
| 2D1 | Opponent role: one thread, 32–64 MB, MultiPV 1, strength by bot, optional Syzygy | met | |
| 2D2 | Coach role: one thread (two when appropriate), 64–128 MB, MultiPV 1–3, full strength, no weakening | met | `EngineOptions::coach` clamps hash to 64–128 and never sets `limit_strength`. |
| 2D3 | Single-engine mode for low-end machines | met | `EngineMode::Single`; tested. |
| 2D4 | Manager prevents conflicting UCI jobs | met | One outstanding search, keyed by request id. |
| 2E1 | Select, legal move, Stockfish reply, history, reset, position, PGN export | met | |
| 2E2 | A genuine Stockfish result for every opponent move | met | Book moves are separately marked; no move is invented. |
| 2F1 | Screen 3 connected; Screen 11 connected; one implementation, difference only from theme | met | |

---

## Step 3 — ladder, strength, calibration

| # | Requirement | Status | Evidence / limitation |
|---|---|---|---|
| 3A1 | Ladder screen with Beginner, Intermediate, Advanced, Master, Superhuman | met | `data/ladder.rs`. |
| 3A2 | ~400 through Max | met | |
| 3A3 | Every bot shows Stockfish, Chess.com and FIDE ratings, none missing | met | Tested: no bot can appear with a gap. |
| 3A4 | One internal Stockfish Elo as the reference | met | |
| 3B1 | Read UCI_Elo min and max from the engine at startup, never hard-code | met | `EngineInfo::elo_range()`; the footer shows the discovered 1320–3190. |
| 3B2 | Calibrated band uses UCI_LimitStrength plus UCI_Elo | met | |
| 3B3 | Beginner weakening: MultiPV candidates, evaluation loss, softmax, randomness, blunder probability, complexity, time pressure, one-move threat oversight, thinking-time variation | met | All nine in `strength.rs`; the oversight path only blinds moves that lose to mate in one. |
| 3B4 | Not simply random legal moves | met | Selection is weighted by measured loss. |
| 3B5 | Max band: full strength, larger hash, more time, labelled Max not an invented Elo | met | |
| 3C1 | rating_map table, interpolation, lookup, update, export, import | met | |
| 3C2 | Seed mapping distinguishable from calibrated values | met | Separate columns plus an applied-report record. |
| 3D1 | Calibration tool: gauntlets, reference points, game counts, results, gaps, recalculation, history, before/after | met | Real engine games in a background thread. |
| 3D2 | User anchoring with Chess.com and FIDE entry | met | `calibration_anchors`. |
| 3E1 | Stronger bot must demonstrate an advantage over a markedly weaker one | met | Test `a_stronger_bot_outperforms_a_weaker_one_over_repeated_games`. |
| 3E2 | Configurable confidence, not exact ratings from small samples | met | Wilson-style interval reported with every run. |

---

## Step 4 — bot builder, controls, polish

| # | Requirement | Status | Evidence / limitation |
|---|---|---|---|
| 4A1 | Name, avatar upload and crop, tagline, Stockfish Elo, Chess.com and FIDE equivalents | met | |
| 4A2 | Opening style, book selection, aggression, blunder rate, thinking speed, trade preference, endgame skill, signature trait | met | |
| 4A3 | Live preview | met | Board and three ratings update with the sliders. |
| 4A4 | Test play, save, edit, duplicate, export JSON, import JSON, validate imports | met | |
| 4A5 | Saved parameters actually influence play | met | They reach `StrengthPlan` and the book. |
| 4B1 | e4 attacker, gambit lover, solid d4, hypermodern | met | |
| 4B2 | Signature traits including opening preferences | met | |
| 4B3 | No Chess.com bot names, personalities or branding | met | Neutral personalities throughout. |
| 4C1 | Time controls, increments, clock display, resignation, draw offers | met | |
| 4C2 | Premoves | met | Queued as squares, validated when executed, discarded with a toast if illegal. |
| 4C3 | Takebacks restore board, clock and history | met | |
| 4C4 | Handicap starts, piece removal, no-queen starts | met | Castling rights adjusted; tested. |
| 4C5 | Board flipping | met | |
| 4C6 | All controls work against every bot | met | Same path for ladder, custom and full-strength. |
| 4C7 | Clocks measure real elapsed time | met | |
| 4D1 | Ladder selection → profile → colour → time control → creation → custom bot → gameplay | met | |
| 4E1 | Settings: engine, performance, board appearance, piece selection, sounds, account | met | |
| 4E2 | Language preferences | met | English (UK/US) persisted under `ui.language`, applied at startup and profile switch; visible spelling changes across screens (D59). |
| 4E3 | Settings persist between restarts | met | |
| 4F1 | Wood screen uses real Wood tokens, not an imitation | met | Verified by pixel sampling. |

---

## Step 5 — live coach and classification

| # | Requirement | Status | Evidence / limitation |
|---|---|---|---|
| 5A1 | Evaluation bar, current evaluation, optional best-move arrow | met | |
| 5A2 | MultiPV lines | met | Applied as a real `setoption name MultiPV` before each search; a test asserts lines 1, 2 and 3 come back. |
| 5A3 | Toggleable evaluation and arrow | met | Persisted per profile, applied every frame. |
| 5A4 | Evaluation updates after each move | met | One outstanding search per ply, keyed by request id. |
| 5A5 | Normally updates within one second at default settings | partial | Bounded structurally: 700 ms per position plus one frame. No timing test proves it end to end. |
| 5A6 | Full-strength coach engine | met | `EngineOptions::coach` never limits strength. |
| 5B1 | Analyse the position before and after the move | met | Two real searches per graded move. |
| 5B2 | Convert evaluations to win percentages | met | Lichess curve, documented once in `review/mod.rs`. |
| 5B3 | Calculate the difference attributable to the player's move | met | `Judgement::loss`. |
| 5B4 | Store the classification and corresponding engine data | met | Written to `reviews`/`review_moves` on save, keyed by engine and budget; re-saving replaces the pass. |
| 5B5 | Classification indicators on destination squares | met | |
| 5B6 | Every classified move in the live move report | met | Symbol beside the SAN, with a hover tooltip carrying both scores and the cost. |
| 5B7 | Ten categories | met | |
| 5B8 | Exact specification colours | met | `Classification::colour`. |
| 5B9 | Small badges so royal gold stays dominant | met | |
| 5C1 | Rule-based detectors covering the 17 named themes | met | All 17 present and reachable. |
| 5C2 | Each explanation references what happened, the theme, the engine's preferred move, the evaluation swing and the consequence | met | `Note` carries all five. |
| 5C3 | Understandable language, not raw UCI | met | SAN and prose; no engine tokens in the text. |
| 5C4 | Every Inaccuracy, Mistake, Miss and Blunder has an explanation and a recommended engine move | partial | A note is always produced (the classification itself needs the loss the note needs), but the recommendation is stored as an `Option` and could be absent if the best line fails to parse. |
| 5D1 | Silent, Blunders only, Full feedback | met | |
| 5D2 | Applies during an active game without restart | met | Read from state when the note list is drawn; persisted per profile. |
| 5E1 | Screen 3: Moves, Coach, Lines tabs; eval bar; hint arrow; classifications; player and opponent cards; action buttons | met | |
| 5E2 | Screen 11 in Wood | met | |
| 5A-C1 | Evaluation produced by Stockfish | met | Real engine; the frame shows `+0.31`, depth 16. |
| 5A-C2 | Coach feedback updates during play | met | `2 graded` after 1.e4 e5. |
| 5A-C3 | Classification consistent with the review logic | met | Both read `review::mod`; the coach only keeps bookkeeping. |
| 5A-C4 | Explanations available for critical mistakes | met | Real-engine blunder fixture asserts category, note, recommendation and swing. |
| 5A-C5 | Strictness changes take effect immediately | met | |
| 5A-C6 | Background analysis never freezes the interface | partial | Observed across a 21-frame pass with no stall, but no frame-time measurement proves it. |

---

## Count

- met: 115
- partial: 9
- shell: 2
- not done: 0

The `shell` rows count once each as a row, but cover nine routes between them:
five supplied screens and four additional interfaces.

---

## Step 7 — linked accounts, importers, sync and review queue

Added after the Steps 1–5 count above. Verified against the real Chess.com and
Lichess APIs and the bundled Stockfish 19 on a scratch database
(`/tmp/ct-live`), never the app's own library.

| # | Requirement | Status | Evidence / limitation |
|---|---|---|---|
| 7A | F20 linked accounts: several Chess.com/Lichess usernames, identification, removal, sync history, last-sync, platform tagging, per-account games | met | Accounts screen + `linked_accounts`, `sync_runs`, `account_ratings`. Removing keeps the games (they lose the account link, keep the platform). |
| 7B | F18 Chess.com importer: username validation, archive list, oldest→newest serial requests, User-Agent, rate-limit detection, backoff/retry, rating history, errors, dedupe, no redistribution | met | Live: `chesscom` 24 seen → 21 added, 3 variant filtered, 0 malformed, rating `blitz 1920`; re-read 0 added / 21 duplicates. Offline suite covers unknown user, empty archive, abandoned/variant, missing fields, 429, 5xx, network failure. |
| 7C | F19 Lichess importer: export, streamed PGN/NDJSON, filters, optional token kept local and unlogged, streamed into parser + DB | met | Live: `thibault` NDJSON since 2026-12-01 max 6 → 6 added, 0 malformed; PGN max 12 → 6 added / 6 duplicates. |
| 7D | F21 incremental sync by last sync + platform id/URL, no duplicates | met | Unique partial index `games(profile_id, url)`; cursor advances only when a run completes; failed/cancelled runs re-read and dedupe. |
| 7E | F22 filters applied to both import selection and queue creation | met | One `GameFacts` trait + `ImportFilters::matches` used by both importers and `enqueue_matching`. Live: 21 + 6 + 6 = 33 stored, 33 queued. |
| 7F | F23 offline storage | met | SQLite schema V4; screen renders from the DB with no network. |
| 7G | F24 review queue manager: one game, date range, all unreviewed, persistence, progress, completion, failed games, pause/resume/cancel | met | Review Queue screen; queue `running` row returns to `pending` on the next boot (verified on the scratch DB). |
| 7H | F25 low-CPU mode: one thread, depth cap, pause/resume, per-game progress, current game priority; pause releases CPU within ~1 s | met | Live queue test: 34 Stockfish CPU ticks in ~400 ms while searching, 0 ticks in the 400 ms after pause, resumed and finished. |
| 7I | F26 cache by game id + engine version + network file + settings hash + depth/nodes | met | Second request for the same game marked done with “Already reviewed with these settings.”, same review id, no search issued. |
| 7J | F27 all grading on local Stockfish | met | Live review stored `Stockfish 19`, depth 8, engine version `19…`. |
| 7K | Atomic writes, interruption recovery, progress persistence, retry, clean interrupted sync | met | SQLite transactions (WAL); stale sync runs closed and running queue rows reset at boot; `Transport`/retry suite. |

Live commands used (both ignored by default):

```text
CT_LIVE_DB=/tmp/ct-live/chesstrainer/chess-trainer.sqlite cargo test import::sync::tests::live_import -- --ignored --nocapture
CT_LIVE_DB=/tmp/ct-live/chesstrainer/chess-trainer.sqlite cargo test review::queue::tests::live_queue -- --ignored --nocapture
```

Screenshots: `artifacts/step7-accounts.png`, `artifacts/step7-queue.png`.

---

## Step 8 — Game Catalog and one account per platform

Added after the Step 7 section. Verified on the scratch library
(`/tmp/ct-live`, 33 games: 21 Chess.com / 12 Lichess), the empty database
(`/tmp/ct-empty`), and a copy of the real library (`/tmp/ct-realcopy`, 591
Chess.com games) — the app's own database was not modified by the checks.

| # | Requirement | Status | Evidence / limitation |
|---|---|---|---|
| 8A | Separate Game Catalog tab (Library › Game Catalog), placed after Accounts & Import | met | Route `GameCatalog`, sidebar entry, saved prompt remains in the project. |
| 8B | Reference list layout: filter tabs, search, platform/count/sort/view toggle, per-row final-position board, clock + time control, both players with square/avatar/name/rating/result marker/rating change, centre result badge, Review button, date, heart, Select checkbox, opening + move count + termination | met | Built in `ui/screens/catalog.rs`; no Chess.com logo, flag pseudo-raising or copied wood texture. |
| 8C | Final board comes from the stored game, not from platform artwork | met | Final position replayed once from stored PGN with shakmaty and cached per game id. |
| 8D | Search, tabs (All / Favorites / Bullet / Blitz / Rapid / Classical / Daily), platform filter, sort (Latest First / Oldest First), grid view toggle | met | Counts recomputed from the current filters; Daily maps to correspondence. |
| 8E | Favourites persist per profile | met | Stored in `settings` under `catalog.favourites`; survives leaving and re-entering the screen. |
| 8F | Review opens from storage; no recalculation on open | met | A completed pass is read back; otherwise the catalog starts the normal review flow. Verified on the scratch library's stored 83.3% review. |
| 8G | Select games and queue them for review | met | `Queue selected (n)` calls `Db::enqueue_games`; already-queued games report “already in the review queue” and the row shows a `queued` chip. | 
| 8H | Empty state, no-match state, error banner with retry | met | Empty state links to Accounts & Import; no-match state offers Clear filters. |
| 8I | One Chess.com account and one Lichess account per profile (two total) | met | Schema V5 migration: duplicate platform accounts are folded and a unique index on `(profile_id, platform)` enforces it. `Db::link_account` returns the existing id for the same username and refuses a different username with an explanation. |
| 8J | Accounts UI explains the limit and how to switch usernames | met | Linked platform hides the field and shows “remove it above to switch usernames; imported games are kept”. |
| 8K | No fake data; profile isolation; data preserved across the migration | met | Every field comes from the DB or the stored PGN; migration keeps all games (they are re-pointed to the surviving account, never deleted). |

Build: zero warnings. Tests: 328 passed, 0 failed, 3 ignored.
Screenshot: `artifacts/step8-catalog.png`.
