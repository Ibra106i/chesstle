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
