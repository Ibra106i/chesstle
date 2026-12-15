# Decisions log — QA / performance hardening

This session audited the existing Chesstle implementation (spec F1–F27) as a
hostile senior QA + performance engineer and fixed proven P0/P1 defects plus
cheap P2s. No new product features were added; Step 8, Learn, and engine
RAM/CPU/thread/hash tuning are out of scope.

## Environment findings

- `AGENTS.md`, `docs/SPEC.md`, `docs/STEPS.md`, and `design/` did not exist in
  the workspace. The authoritative specification was `PROMPT-BUNDLE.txt`
  (sections 4, 5, 6, 7.1–7.5, 11 and F1–F27) plus `CHECKLIST-STEPS-1-5.md`.
  Reference screenshots live in `artifacts/`.
- The repository had no git history at session start. The pre-existing tree was
  committed as `chore: baseline import of existing Chesstle workspace` so every
  later fix is an independent, reviewable commit.
- Baseline toolchain: Linux x86_64, 4 cores, ~15 GB RAM, rustc/cargo 1.100.1,
  edition 2024.

## Decisions

| # | Decision | Reason |
|---|----------|--------|
| D1 | Classification constants live in `review_config.toml` and are parsed into `review::Rules`; `Thresholds` remains the per-profile override stored in SQLite. | Spec requires constants in `review_config.toml`. Keeping `Thresholds` avoids breaking existing stored passes/settings. |
| D2 | Brilliant/great/miss rules are implemented in `review::Judgement`, shared by the pipeline and live coach. | The spec requires live coach and review to agree; one arithmetic module prevents drift. |
| D3 | A true sacrifice requires material at the end of the played move's PV (extended to at least 6 plies and to a quiet position) to be ≥2 pawns below the mover's material before the move. Trades that return material inside the PV are not sacrifices. | Spec's true-sacrifice definition; fixes false "Brilliant" on plain trades. |
| D4 | When the played move is absent from the MultiPV-3 result, the engine searches it separately with the same budget and `searchmoves`. | Spec requires the played move to be evaluated under the same budget. |
| D5 | `shortcuts.rs` is the single source of truth for key bindings; the `?` sheet and Settings › Keyboard both render that table. | Spec requires one table used everywhere. |
| D6 | Badges use vector shapes drawn per class; no font glyphs. Square fills are painted between squares and pieces. | Spec requires vector icons, full destination fill ~55% alpha, from-square ~30%, and class colour overriding gold last-move highlight. |
| D7 | Performance harness: F3 toggles an in-app overlay with a 600-frame ring buffer; a headless `CT_PERF_*` mode drives scripted scenarios and writes metrics. | Spec requires measured BEFORE/AFTER numbers; no GPU display is assumed. |
| D8 | Unit error logging fallback: if no display is available, scripted tests still exercise logic under `cargo test`; perf numbers are captured when a window can be created, otherwise the limitation is stated honestly. | Never fabricate measurements. |
| D9 | P3 findings are recorded in `docs/AUDIT.md` backlog rather than implemented. | Time-boxed to P0/P1 and cheap P2 per brief. |
| D10 | Keyboard shortcuts are matched with `Modifiers::COMMAND` so Ctrl on Linux/Windows and Cmd on macOS behave identically; `Ctrl+Shift+C` is tested before `Ctrl+C` because egui's logical modifier match ignores an extra Shift. | Cross-platform shortcut consistency and correct PGN-vs-FEN precedence. |
| D11 | Held navigation uses our own `RepeatState` (initial press acts, then one step every 1/30 s, repaint every 16 ms while held) instead of the OS key-repeat stream. | Spec requires ~30 steps/s repeat regardless of OS key-repeat delay/cadence. |
| D12 | Plain copy arrives from egui-winit as `Event::Copy`; plain paste as `Event::Paste(text)`. `Ctrl+C` key handling is kept as a fallback for platforms that send a raw key event. Keyboard handling is skipped entirely while `ctx.text_edit_focused()`. | Works without clicking the board while never stealing keys from text fields. |
| D13 | Live-game history browsing is a `browse_ply: Option<usize>` view overlay on `LiveGameState`; it never edits the game, clears on any new move/takeback/reopen/End, and disables board interaction while active. | Read-only history browsing with a clear banner and snap-back. |
| D14 | `R` retries the active retry, else the nearest problem move at or before the current ply (falling back to the first problem ahead). `A` opens the analysis board at the current position and jumps to the end of its line. Free-board `↑/↓` step sibling variations and `Delete` removes the current variation. | Matches the spec's review/analysis keyboard contract. |
| D15 | F2 is the Live Game route shortcut and F3 toggles the frame-time overlay. | The brief requires a debug overlay on F3; moving Live Game to F2 keeps a direct route key for every supplied screen. The overlay is opt-in (`show_perf_overlay` / `CT_PERF_OVERLAY=1`) and requests a repaint only while visible. |
| D16 | The performance harness runs the production `App::draw` through a bare egui context via `CT_PERF_OUT`, measuring 1920x1080 UI-thread frame cost plus layout, paint and tessellation; SDL/GPU upload/present is excluded and stated in `docs/PERF.md`. | The workspace has no display in CI; using the same draw path as the window avoids measuring a synthetic screen. `App::build` is shared by eframe boot and the harness. |
| D17 | SQLite trace callback bumps a process-wide `DB_MUTATIONS` generation on mutating statements (any connection); `Db` caches read models keyed by `(&'static str, i64, i64)` and clears when the generation moves. | Per-frame screens were issuing 1–5 queries/frame and Home 5/frame; a cross-connection generation also catches import-worker writes. |
| D18 | Schema v6 adds `idx_games_profile_effective_time`, `idx_games_profile_effective_time_asc` and `idx_reviews_game_complete`; recent/latest read models use them. | Recent games/reviews and unreviewed counts were table scans on the 5,000-game fixture. |
| D19 | The opening explorer sample is mined once on a background thread into `ExplorerIndex`; UI lookups are hash hits. `ReviewView.series` and `game_at(ply)` are precomputed from FENs; `position_at` still replays for tests/retry/free board. | Review stepping was 50–60 ms per ply; now review-open and held navigation stay under 2 ms p99. |
| D20 | The catalog caches filtered indices, per-tab counts and a revision counter in `CatalogUi`; list/grid allocate one spacer and paint only rows intersecting the clip rect (`visible_row_range`). | Keeps 5,000-game scrolling bounded regardless of list length. |
| D21 | Engine egress uses one router (`App::route_engine_event`), separate buffers (`live_events`, `review_events`, `queue_events`) capped at 128 with newest kept, and `EngineEventCoalescer` keeping the newest non-bound info per `(role,id,multipv)` and delivering at 60 ms intervals (~15/s), flushing pending info before terminal events. `EngineManager::poll_bounded(512)` limits drains; `is_bound` lines are ignored by review/coach. | Prevents engine output bursts from stalling a frame and stops stale bound-score lines becoming labels. |
| D22 | `BoardState` animates a moved piece over 135 ms with cubic ease-out, keyed by `(last_move, ply, hash)` and only when animations are enabled (not reduced motion); dragging stays instant. | Spec asks for a smooth 120–150 ms piece slide without interfering with input. |
| D23 | The eval bar eases toward the engine share with exponential tau 0.12 s, snaps on first frame/takeback/reset/stale gaps, and takes colours from the active theme (`eval_bar_colours`). | Removes the jumpy bar and the hard-coded dark RGB literal. |
| D24 | Live history browsing caches its game snapshot per ply (`browse_game`) and clears it on new move/takeback/reopen/End. | Avoids replaying the game from the start on every browse frame. |
| D25 | Bot think delay is `engine::strength::ThinkDelay` (`Off`/`Natural` default/`Slow`, cap 1.5 s, 60 ms for obvious recaptures), persisted as `game.think_delay`; live game schedules opponent work with `PendingGo` (book or search) so a zero-delay `go` can be issued in the same frame. | Satisfies the "same frame `go`" and "Bot think delay" settings requirements. |
| D26 | `App::navigate` only persists `ui.route` when the route changes. | Avoids a DB write (and global cache clear) on every navigation. |
| D27 | Piece SVGs prewarm all 12 textures for the first size bucket on first board paint; resize buckets wait 120 ms of stable size before rasterising, keeping the previous bucket while resizing. | Startup/resize pre-rasterisation with debounce, as required by the fluidity brief. |
| D28 | Glass primary/secondary button gradients use a compact rounded-rect `egui::Mesh` cached by geometry/colour/radius as `Arc<Mesh>` (cache capped and cleared on overflow). Accent-contrast text comes from `Theme::on_accent()`; catalog literals use theme tokens. | Avoids rebuilding gradient vertices every repaint and removes hard-coded colours. |
| D29 | eframe uses Glow with vsync enabled, hardware acceleration preferred and `multisampling: 0` (no depth/stencil); release profile enables thin LTO and `codegen-units = 1`. | egui feathers its own 2D shapes, so MSAA only costs fill-rate; present pacing avoids spurious frames. |
| D30 | `docs/PERF.md` reports the harness's UI-thread frame cost including layout/paint/tessellation, with GPU upload/present excluded; the contaminated BEFORE `scroll_moves` p99 (unreleased ArrowRight) is documented rather than hidden. | Honest measurement of what can be proven headlessly; the harness now releases held keys/mouse between scenarios. |
