# Design audit: AI-generated look patterns

Scope: every Chesstle screen in Royal Black, Wood and Custom themes, the theme
editor defaults, bundled content, README and other in-repo copy. Board arrows
and the ten review classification hues are out of scope, though the Mistake
token is still checked against the neon rule.

Method: the mechanical checks live in `scripts/design_lint.py`. Its BEFORE run
is saved at [`docs/media/design_before/BEFORE.txt`](media/design_before/BEFORE.txt)
(209 failures) and was taken before any pattern fix. Visual BEFORE evidence is
the full screen sweep in
[`docs/media/design_before/royal-black/`](media/design_before/royal-black)
and [`docs/media/design_before/wood/`](media/design_before/wood) (22 captures
per theme: Home, Bot Ladder, Live Game, Game Review, Accounts, Insights,
Puzzles, Bot Builder, Settings, Theme Editor, Learn, Pathway, Course Creator,
Lesson, Calibration, Review Queue, Game Catalog, game setup, bot game and
personality game).

BEFORE screenshots used a deterministic sample profile labelled **Demo profile
(sample data)**, seeded only by the harness (`CT_SHOT_DIR`, `CT_SHOT_DEMO=1`)
and never in normal runs.

No website, store listing or release copy exists in the repository, so those
surfaces are marked N/A.

## Pattern table

| # | Pattern | Status | BEFORE evidence | Fix |
|---|---|---|---|---|
| 1 | Gradients (subtle same-hue only; no gradient text/surfaces/on-gradient) | FOUND, FIXED | 9 lint hits: `src/ui/widgets.rs` `glow()`, `gradient_mesh` / `build_gradient_mesh` / `paint_glass_gradient` / `paint_button_gradient`; card top-edge highlight and Primary top sheen; visible panel sheen in every BEFORE capture | Delete all gradient mesh helpers and caches, outer glow, top sheen and top-edge highlight; flat fills with 1 px borders |
| 2 | Icon library / lookalike stroke icons | FOUND, FIXED | No `assets/icons`; `src/app/shell.rs` `Mark` painter draws 18 generic geometric strokes; ~40 Unicode arrows/triangles/transport glyphs in shell, Home, Live Game, Game Review, Calibration | Add a bespoke SVG set under `assets/icons/` (24 px grid, one stroke weight, chess motifs where natural, duotone/filled) rasterised or drawn through egui; replace every glyph icon and `Mark`; swaps recorded below |
| 3 | Pure white surfaces/text; native clear colour; Custom background clamp | FOUND, FIXED | Lint: `src/ui/board.rs:676` `Color32::WHITE` piece tint; no `clear_color` override in `src/app/mod.rs`; Custom theme editor accepted `#FFFFFF` background | Replace piece tint with themed off-white; add `eframe::App::clear_color` returning active theme background; clamp/validate Custom background away from pure white and document in DECISIONS |
| 4 | One accent hue per screen; neutral chips/charts | FOUND, FIXED | `good`/`warn`/`bad` and accent used on informational chips (`saved automatically`, `ply`, engine/depth chips), stat deltas, and sync state; multiple hue roles on Settings/Accounts/Home | Keep accent only for primary action/focus and selection, classification/result semantics for review/result badges; informational chips and stat deltas become neutral (`text_dim`/`text`) |
| 5 | Shadows only on floating layers | NOT FOUND, CONFIRMED | Lint shadow check 0; no `.shadow(` or `Shadow::` other than `NONE`; menus/popovers use 1 px borders | No change; guard added to lint |
| 6 | No 3+ equal feature cards; asymmetric layout | FOUND, FIXED | `src/ui/screens/stub.rs:191` `ui.columns(3)` stat cards; `ladder.rs:145/250`, `queue.rs:236`, `calibration.rs:821`, `accounts.rs:701` equal 3/4-column rows; visible in Insights, Calibration, Review Queue BEFORE captures | Replace equal 3/4-card rows with asymmetric two-column or split-width layout where the content is not a true grid of peers; keep real data tables as tables |
| 7 | Emojis/pictographs in UI, bot data, docs, README | FOUND, FIXED | 60 lint hits: chess queen/knight/pawn (U+265B, U+265E, U+265F), triangles/play/transport (U+25B6, U+25C0, U+23EE, U+23ED), swap/flip/circle (U+21C4, U+21C5, U+25D0), arrows (U+2192, U+2190, U+2191, U+2193), star/check (U+2605, U+2713) in source and docs arrows in `docs/AUDIT.md`, `DECISIONS.md`, `PERF.md`; chess glyphs also unrendered by bundled fonts | Replace UI glyphs with bespoke SVG icons / plain text; rewrite docs arrows as words; keep punctuation like `·` and ± where not pictographic |
| 8 | Restrained liquid glass (no shadow/neon glow/harsh sheen/small radius/hover motion) | FOUND, FIXED | Glass dominant on most screens: 22/22 BEFORE captures have translucent cards as the main surface; `glass_fill` alpha 150–230, `glow()` accent outer strokes, card top-edge sheen, 12 px radius, slider hover growth | Flat restrained glass tint (lower alpha, no glow/sheen), 8 px panels, 1 px border, instant hover; recount dominant screens AFTER |
| 9 | U+2014 em dashes and sentence en dashes | FOUND, FIXED | 114 em-dash lint hits across source, README and docs (100+ user-visible or doc strings, placeholders `"-"`); 55 en-dash warnings, most ranges, some sentence uses | Remove every U+2014, including placeholders (use "n/a" or "not available" / `-`); replace sentence en dashes with commas/colons; keep numeric ranges |
| 10 | Fake testimonials, ratings, counts; demo data labelled | NOT FOUND, CONFIRMED | No testimonials, invented review scores or fake counts in shipped UI; all figures query stored DB state (`stub.rs` states this). No demo data ships with the app | Demo fixture for screenshots only, labelled "Demo profile (sample data)" and harness-gated; log in DECISIONS |
| 11 | Deterministic demo profile, screenshots, screen recording, README, first-run board within 2 clicks | FOUND, FIXED | No demo profile; README has no screenshots; no `docs/media` images; first-run Home needs two clicks (New game then Start/Play) to show a real board | Harness-seeded deterministic demo profile; BEFORE/AFTER screenshot sets; `docs/media/` curation + `docs/media/RECORDING.md` (or recording if feasible); README embeds; Home makes first-run board reachable within two clicks |
| 12 | "It's X, not Y" / contrast slogans | FOUND, FIXED | Home hero "Command the board in quiet precision." (`src/ui/screens/home.rs:80`); Theme Editor preview "Quiet precision" (`theme_editor.rs`); other contrast-style copy in stub/learn copy | Rewrite as plain descriptive statements of what the screen does |
| 13 | Checkmark/tick bullets | FOUND, FIXED | Lint: `src/review/mod.rs:307` `Classification::Excellent` symbol is a check glyph (unused in current UI but in the shared symbol set); no other tick bullets | Resolved with pattern 7: the symbol is ASCII `+` and no tick glyphs remain in code, docs or copy (lint 0) |
| 14 | Radius scale 0/2/4/6/8; remove pills/squirciles | FOUND, FIXED | 21 lint hits: theme radius 12; shell 12/10/9/1; shortcuts 12; bot builder 18/16; catalog 7/1; learn 3; toggle track 11 (exempt toggle); chips 6; progress pills `height/2`; Custom radius slider 2–28 | Scale applied: theme default 8 and validated 0–8, Custom slider 0–8 step 2; cards/windows 8, buttons/inputs/nav 6, chips 4, progress/lines 2, board/cells 0; toggle capsules exempt; avatars/thumbnails 8 |
| 15 | Sparkles / magic wand / AI magic | NOT FOUND, CONFIRMED | 0 hits in `src/` code; the only doc matches were the audit's own pattern description and lint summary | No change; lint guard remains and now ignores audit summary lines so the report itself does not trip it |
| 16 | Animated/sliding/hovering arrows | NOT FOUND, CONFIRMED | Board arrows are a static `convex_polygon` painted once per frame from `BoardOverlay::arrow` (`src/ui/board.rs`); `overlay.animate` affects only piece-move slide and badge pop, never arrow position, pulse or hover | No change to arrows (out of scope by brief); hover highlights remain instant colour changes |
| 17 | Settings > About > Terms of Use + docs/TERMS.md | FOUND, FIXED | Settings tabs are General/Engine/Performance/Appearance/Account/Keyboard; no About, Terms or `docs/TERMS.md` | Added Settings > About with a Terms of Use card and `docs/TERMS.md`: GPL-3.0 licence, no warranty, Stockfish/font/piece licences via THIRD-PARTY, Chess.com/Lichess independence and API responsibility, exports responsibility; marked draft for owner and legal review (D72) |
| 18 | Settings > About > Privacy + docs/PRIVACY.md | FOUND, FIXED | No Privacy view or doc; verified by grep: no telemetry, network only in `src/import/http.rs` to `api.chess.com` and `lichess.org`, tracing writes to the process console (stdout), Lichess token stored per profile in SQLite profile settings | Added Settings > About > Privacy card and `docs/PRIVACY.md` matching the source: local SQLite storage, sync-only networks calls, plain-text token handling, console diagnostics, profile cascade delete and full data-directory removal; marked draft for legal review (D73) |
| 19 | Hover transitions (instant colour/border, pressed darker only) | FOUND, FIXED | Lint tween calls 0, but slider handle grew from 6 to 7 px on hover/drag (`widgets.rs`); egui default style animation time was still active | Removed slider hover growth (fixed 6 px). `Theme::apply` now sets `style.animation_time = 0.0` with a unit test, so hover and press paint as instant colour/border swaps and pressed states use the darker tokens. |
| 20 | HSV sat ≥ 0.80 & val ≥ 0.85 neon tokens | FOUND, FIXED | 2 lint hits: Mistake `Rgb(242,140,40)` in `src/theme/mod.rs` (class) and `src/review/mod.rs` (gcd) sat 0.835 val 0.949 | Mistake lowered to `Rgb(209,143,76)` (`#D18F4C`): hue 30.2° (was 29.7°), sat 0.636, val 0.820. Contrast 7.74:1 on Royal bg, 7.17:1 on Royal surface, 5.27:1 on Wood surface, 7.21:1 against badge ink; Royal gold accent stays glow-free. Lint neon 0 |

## BEFORE lint summary

```
[FAIL] emoji and pictographs: 60
[FAIL] U+2014 em dash: 114
[WARN] en dash flag: 55
[FAIL] pure white surface/text: 1
[FAIL] gradients/glow/sheen helpers: 9
[PASS] drop-shadow helpers: 0
[FAIL] tick/check glyph bullets: 1
[PASS] sparkle/magic-wand: 0
[PASS] hover tween calls: 0
[FAIL] native window clear_color: 1
[FAIL] neon tokens: 2
[FAIL] corner radius scale: 21
TOTAL FAILURES: 209
```

Glass-dominant screens BEFORE: 22 of 22 captures (every capture's content
area is dominated by translucent glass cards; counted from the screenshot
sets above; see AFTER section for the post-fix count).

## Icon swaps (Pattern 2)

The bespoke set lives in `assets/icons/` (28 SVGs on a 24 px grid, 1.75 stroke,
round caps/joins, duotone accents) and is loaded by `src/assets/icons.rs`.

| Before | After |
|---|---|
| Brand chess-queen glyph | `brand.svg` crown motif |
| Sidebar route `Mark` painter (18 geometric shapes) | `route-*.svg` per route (rook, ladder, knight, board+magnifier, link, bars, jigsaw, robot, cap, gear, half-disc, book, nodes, pencil, play frame, target, stack, catalog) |
| Play triangle glyph on New game | `play.svg` in `button_with_icon` |
| Up-down arrow glyph on profile switch | `swap.svg` |
| Half-circle glyph on theme toggle | `route-theme-editor.svg` |
| Two-way arrow glyph on Sync games | `sync.svg` |
| Chess knight glyph hero watermark | `route-live-game.svg` at low accent alpha |
| Right arrow glyph on Solve puzzle / Go to Learn | `arrow-right.svg` with plain labels |
| Up-down arrow glyph on Flip (Live Game) | `flip.svg` with plain label |
| Skip and step transport glyphs on review transport (two locations) | `skip-back` / `step-back` / `step-forward` / `skip-forward` icon buttons with tooltips |

Textual arrows, shortcut labels and docs pictographs were removed in Pattern 7;
sentence dashes follow in Pattern 9.

## AFTER lint summary

`python3 scripts/design_lint.py` (also the CI gate in
`.github/workflows/design-lint.yml`) exits 0 after all fixes:

```
[PASS] emoji and pictographs: 0
[PASS] U+2014 em dash: 0
[WARN] en dash flag (warning): 57
[PASS] pure white surface/text (#FFFFFF): 0
[PASS] gradients/glow/sheen helpers: 0
[PASS] drop-shadow helpers: 0
[PASS] tick/check glyph bullets: 0
[PASS] sparkle/magic-wand glyphs and copy: 0
[PASS] hover tween calls: 0
[PASS] native window clear_color: 0
[PASS] neon tokens (HSV sat>=0.80 & val>=0.85): 0
[PASS] corner radius scale 0/2/4/6/8: 0
TOTAL FAILURES: 0
```

The 57 remaining en-dash warnings are numeric or identifier ranges (for
example F1 to F27, D42 to D43, 0 to 8, 16 to 32) plus the player name Byrne-Fischer; no
sentence en dash remains in user-facing copy. The linter ignores Rust
`#[cfg(test)] mod` blocks and this report's table/summary lines so evidence
text does not trip the copy rules.

## AFTER evidence

Visual AFTER evidence is the matching sweep in
[`docs/media/design_after/royal-black/`](media/design_after/royal-black) and
[`docs/media/design_after/wood/`](media/design_after/wood): 24 captures per
theme, 1440x920, made with the release binary built after all 20 fixes and the
same harness demo profile (`CT_SHOT_DEMO=1`, `CT_SHOT_THEME=royal` or `wood`).
The 22 routes keep the exact BEFORE filenames; two extra captures per theme
show the new Settings > About tab:

- `09-settings-about.png`: About tab with the Terms of Use card.
- `09-settings-privacy.png`: About tab with the Privacy card, captured through
  the harness-only `CT_SHOT_ABOUT_SECTION=privacy` switch.

The curated stills used by the README (`docs/media/home.png`,
`live-game.png`, `game-review.png`, `accounts.png`, `insights.png`,
`puzzles.png`, `openings-training.png`, `theme-editor.png`) were refreshed
from the same release binary. Spot checks covered Home, Live Game, Game
Review, Accounts, Insights, Calibration, Game Catalog, Settings (General,
About Terms, About Privacy) and Theme Editor in both Royal Black and Wood.

## BEFORE to AFTER comparison

| Check | BEFORE | AFTER |
|---|---:|---:|
| Lint failures | 209 | 0 |
| Emoji/pictographs | 60 | 0 |
| U+2014 em dash | 114 | 0 |
| En dash warnings | 55 | 57 (ranges/names only) |
| Pure white surface/text | 1 | 0 |
| Gradient/glow/sheen helpers | 9 | 0 |
| Drop-shadow helpers | 0 | 0 (guard active) |
| Tick/check glyphs | 1 | 0 |
| Sparkle/magic-wand | 0 | 0 (guard active) |
| Hover tween calls | 0 | 0 (egui `animation_time = 0.0`, tested) |
| Native `clear_color` override | missing | returns active theme `bg` |
| Neon tokens | 2 | 0 (Mistake `#D18F4C`) |
| Radius scale violations | 21 | 0 |
| `cargo test --bin chess-trainer` | n/a | 420 passed, 0 ignored |
| `cargo clippy --all-targets -- -D warnings` | n/a | clean |

Qualitative changes: glass tint opacity dropped from 150 to 230 alpha to a flat
`86 + 64 * strength` (124 at the shipped 0.6 strength, test-capped at 150);
cards moved from 12 px radius plus gradient mesh/sheen/glow to 8 px radius,
one flat fill and a 1 px border; all pictograph icons were replaced by the 28
bespoke SVGs in `assets/icons/`; informational chips and stat deltas use
neutral text colours; equal 3/4-card rows were replaced by asymmetric cards;
the Home New game and Start game actions open the board directly.

## Restrained glass recount

Counting the 22 route captures per theme (excluding the two extra About views,
which share the Settings layout): cards remain the main content container on
22 of 22 AFTER captures because the layout still groups content into cards.
However, 0 of 22 captures use the heavy glass treatment (gradient mesh, top
sheen, glow, shadow or pill shapes); every card is a single flat tint at
alpha 124 with a 1 px border and 8 px corners, and the theme background is
visible through it. A pixel sample at 240x153 per capture puts the solid
card-fill colour at a median 29.1% of pixels (range 14.6 to 43.5%) in Royal Black
and 25.9% (range 13.2 to 40.4%) in Wood; the BEFORE card fill covered a median
27.7% (Royal Black) and 36.4% (Wood) while being far more opaque and carrying
the sheen/gradient visible in the BEFORE captures. So: heavy-glass-dominant
screens went from 22 of 22 to 0 of 22; flat card containers remain on 22 of 22.

## Performance rerun (post-design release binary)

Same harness, seven scenarios, 600 frames, rebuilt fixture of the same shape
(5,000 catalog games plus one game with a stored 120-ply review):

| Scenario | p50 ms | p95 ms | p99 ms | Target p99 |
|---|---:|---:|---:|---:|
| idle Home | 0.342 | 0.571 | 0.854 | <=16.7 |
| idle Live game | 0.415 | 0.569 | 0.825 | <=16.7 |
| drag piece | 0.475 | 0.819 | 1.014 | <=16.7 |
| hold Right 3 s | 0.606 | 0.633 | 0.946 | <=16.7 |
| open 60-move review | 0.613 | 2.615 | 3.813 | <=16.7 |
| scroll 5,000-game catalog | 1.133 | 2.433 | 3.236 | <=16.7 |
| scroll 120-ply move list | 0.534 | 0.578 | 0.875 | <=16.7 |

No fluidity regression: every p99 is at or below 3.813 ms. Two p99 values rose
against the earlier AFTER table on the rebuilt fixture (`review_open` 1.119 to
3.813 ms, `scroll_catalog` 2.004 to 3.236 ms) and are recorded in
[`docs/PERF.md`](PERF.md#after-design-qa-rerun) without re-tuning. The
non-zero `db_per_frame` values in the run come from background worker
connections sharing the process-global SQLite trace counter, not
interface-thread queries.

## Ambiguities and limits

- **Legal documents are drafts.** `docs/TERMS.md`, `docs/PRIVACY.md` and the
  in-app About cards summarise the current licence and data behaviour but are
  marked for owner and legal review; they are not legal advice.
- **About captures are harness-selected.** Both About cards were captured by
  persisting `ui.settings_tab=6` and, for Privacy, setting the harness-only
  `CT_SHOT_ABOUT_SECTION=privacy`; the normal UI reaches the same cards by
  clicking Settings then About then the Terms or Privacy selector.
- **Recording.** No mp4/gif is committed: the walkthrough needs a live X
  display and Stockfish. `docs/media/RECORDING.md` carries the deterministic
  20 to 30 s storyboard and exact `ffmpeg`/harness commands.
- **Out of scope by brief.** Review classification hues are unchanged apart
  from the Mistake de-neonisation; board arrows stay static (verified, not
  changed); engine, review, import and learning logic were not modified.
- **Fixture dependence.** Performance numbers come from a rebuilt scratch
  fixture under `/tmp`; they are not embedded in the repository and can be
  reproduced with `tools/make_catalog_fixture.py` as described in
  `docs/PERF.md`.
