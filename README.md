# Chesstle

A desktop chess trainer built with Rust, egui and Stockfish: live games with a
coach, game review with move classification, a custom bot builder, review
queue, calibration and an opening explorer.

![Home dashboard in Royal Black](docs/media/home.png)

| | |
|---|---|
| ![Live Game](docs/media/live-game.png) | ![Game Review](docs/media/game-review.png) |
| ![Theme Editor](docs/media/theme-editor.png) | ![Insights](docs/media/insights.png) |

Screenshots use the harness-only **Demo profile (sample data)** seeded by
`src/data/demo.rs`, so every figure shown is reproducible and no sample data
ships with the app. To see the deterministic walkthrough and recording
instructions, read [`docs/media/RECORDING.md`](docs/media/RECORDING.md).

## Running

Use the release build for normal play. It enables optimisations, thin LTO and
single codegen unit so the board, animations and image/engine work stay smooth:

```bash
cargo run --release
```

Place a Stockfish 19 binary in `assets/` or make `stockfish` available on
`PATH` (the engine panel in Settings shows which binary was found).

## Debug builds and tests

Debug builds keep the dependencies optimised (`opt-level = 3`) while the crate
itself uses `opt-level = 1` with debug info, so the UI-thread I/O guard is
usable without making image/SVG/database work unbearably slow. A full-frame I/O
sweep is available for developers:

```bash
CT_UI_GUARD_PANIC=1 CT_SHOT_DIR=/tmp/shots cargo run
```

Set `CT_UI_GUARD_PANIC=1` to panic at the end of any frame that touches the
filesystem, database writes, network, large PGN parsing, JSON parsing or image
decoding on the interface thread. The check is compiled out of release builds.

Run the test suite with:

```bash
cargo test --bin chess-trainer
```

## Releases and packaging

The binary carries a version stamp `<cargo version>+<git short sha7>` (override
with `CHESSTLE_VERSION_STAMP`); `chess-trainer --version` and Settings > About
show it. `scripts/package.py` stages the binary, bundled Stockfish 19, starter
content packs and a build-time generated `THIRD-PARTY-NOTICES.txt`, and builds
the per-platform artefacts: Linux portable tar.gz, deb and AppImage; Windows
portable zip and Inno Setup installer; macOS app bundle and dmg.
`.github/workflows/release.yml` runs the three platform jobs on `v*` tags or
manual dispatch, writes `SHA256SUMS-<platform>.txt` and publishes a GitHub
release. `scripts/fetch_stockfish.py` fetches and checksum-verifies Stockfish
19 for Windows and macOS; Linux uses the bundled binary in
`assets/engine/linux-x86-64`.

## Documentation

- [`docs/AUDIT.md`](docs/AUDIT.md): QA and performance audit, fixes, and
  measured evidence for steps 1–7 (F1–F27).
- [`docs/PERF.md`](docs/PERF.md): frame-time harness, BEFORE/AFTER tables and
  measurement method.
- [`docs/DECISIONS.md`](docs/DECISIONS.md): numbered design and audit
  decisions with their reasons.
- [`docs/DESIGN_AUDIT.md`](docs/DESIGN_AUDIT.md): 20-pattern design audit with
  BEFORE/AFTER evidence in `docs/media/design_before/` and
  `docs/media/design_after/`.
- [`docs/TERMS.md`](docs/TERMS.md) and [`docs/PRIVACY.md`](docs/PRIVACY.md):
  in-app About drafts for owner and legal review.
- `review_config.toml`: classification thresholds and sacrifice constants.
- [`content/README.md`](content/README.md): every starter learning component,
  its source, licence and shipped file.
- [`THIRD-PARTY.md`](THIRD-PARTY.md): full third-party notices and licences.
