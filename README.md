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

Bundled engines live in `assets/engine/<platform>/`: Stockfish 19 for Linux and
macOS, and three Stockfish 18 builds for Windows (AVX2+BMI2, SSE4.1+POPCNT and
generic x86-64). The app picks the best Windows build for the current CPU at
startup and shows which binary and CPU features it found in Settings > Engine.
A system `stockfish` on `PATH` is used only when no bundled binary is present.
If an engine fails to start, the error names the binary and CPU features rather
than crashing.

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
show it, with a **Beta** label while the version is pre-1.0. `scripts/package.py`
stages the binary, bundled Stockfish build(s), starter content packs, licence
and source notices and a build-time generated `THIRD-PARTY-NOTICES.txt`, then
builds:

- **Linux x86-64:** portable `.tar.gz`, `.deb` and `.AppImage`.
- **Windows x86-64:** portable `.zip` and a per-user **NSIS** installer
  (`packaging/windows/chesstle.nsi`). NSIS was chosen over cargo-wix and
  cargo-packager because it gives a lightweight per-user installer
  (`RequestExecutionLevel user`, `%LOCALAPPDATA%\Programs\Chesstle`, no admin),
  a Start Menu shortcut, an optional desktop shortcut, a custom uninstaller
  prompt that keeps user data by default, and easy Beta branding; an MSI is
  machine-oriented and heavier, and cargo-packager adds another abstraction
  layer for no benefit here.
- **macOS:** `.app` bundle and `.dmg`.

`scripts/fetch_stockfish.py` downloads official Stockfish archives and verifies
their pinned SHA-256 digests. Linux uses the already-bundled
`assets/engine/linux-x86-64/stockfish` (Stockfish 19); Windows fetches the three
`sf_18` per-CPU archives into `engine/windows-x86-64` and writes `SOURCE.txt`
next to the binaries. Windows CI also installs NSIS. Linux packages degrade
gracefully when optional desktop pieces are missing: sound uses whichever of
`pw-play`, `paplay`, `aplay` or `ffplay` exists (silent otherwise), and sign-in
tokens fall back to an owner-only file when no system keyring is available.

`.github/workflows/release.yml` runs Linux, Windows and macOS jobs on `v*` tags
(or manual dispatch), writes per-platform `SHA256SUMS-*.txt`, and publishes a
GitHub Release directly to the Releases tab with the installer, portable ZIP, AppImage, `.deb`,
portable tar.gz, macOS dmg and checksums. Release notes come from
`.github/RELEASE_NOTES_TEMPLATE.md`. Build-time URLs default to the repository
and can be overridden with repository variables (`CHESSTLE_SOURCE_URL`,
`CHESSTLE_ISSUES_URL`, `CHESSTLE_FEEDBACK_URL`, `CHESSTLE_UPDATE_FEED_URL`,
`CHESSTLE_CONTACT_EMAIL`). v1 has no telemetry or analytics server and therefore
needs no Supabase URL/key; if a future build adds an external service, configure
it from repository secrets/variables only and never commit credentials.

See [`docs/RELEASE.md`](docs/RELEASE.md) for the build commands, environment
variables and release checklist, and [`docs/CLEAN_VM_TEST.md`](docs/CLEAN_VM_TEST.md)
for the clean-VM test checklist and [`scripts/clean_vm_test.ps1`](scripts/clean_vm_test.ps1)
helper.

## Privacy and crash reports

Chesstle has **no telemetry, usage ping or analytics**. A panic writes a
plain-text report locally (`crash-report.txt` in the app data folder) with the
app version, OS, panic message and backtrace; the home directory becomes `~`,
and working directory and account name are scrubbed. On the next launch the app
offers **Report this crash** and shows the full text first. Only when the user
clicks **Open GitHub issue** does Chesstle copy the report to the clipboard and
open a prefilled GitHub new-issue URL in the system browser; nothing is sent by
the app, and the user still decides whether to submit the issue. The issue URL
is configured with `CHESSTLE_ISSUES_URL` at build or run time. Update checks
query GitHub Releases and can be turned off in Settings > Privacy.

## SmartScreen and signing

Release builds are **unsigned by default**; no certificate has been purchased.
Windows may therefore show Microsoft Defender SmartScreen's "Windows protected
your PC / unknown publisher" warning for the installer and the portable
executable. Verify the SHA-256 checksum from the release's
`SHA256SUMS-windows-x86_64.txt` before running, or build from source.

Signing options checked for this project (prices and eligibility change; verify
with each vendor before acting):

| Option | Cost | Eligibility / notes |
| --- | --- | --- |
| [SignPath Foundation](https://signpath.org/) | Free for eligible open-source projects | Requires an OSI-approved licence, no proprietary code in the signed product, an actively maintained/documented project with releases, and manual approval of each signing request. Certificates are issued to SignPath Foundation, so Publisher shows as SignPath Foundation rather than Chesstle. Good fit for a GPLv3 project once release cadence is established. |
| Microsoft Azure Artifact Signing (formerly Trusted Signing) | ~US$9.99/month Basic (5,000 signatures) or ~US$99.99/month Premium | Requires a paid Azure subscription and identity validation. Organisations must be in the USA, Canada, EU or UK; individual developers only in the USA or Canada. Integrates with `signtool`/AzureSignTool in CI. |
| Standard OV/EV code-signing certificate | Roughly US$150–300/year OV; US$400+/year EV, depending on CA and validation | Requires business or individual identity validation and a hardware token/HSM or cloud signing service. EV can build SmartScreen reputation faster than OV, but **no option removes SmartScreen warnings immediately**; reputation accrues with downloads. |
| Self-signed certificate | Free | Only useful for local development/testing; other machines still show unknown-publisher warnings and require trusting the certificate. Do not ship with it. |

The release workflow has **one optional signing step** for Windows
(`Package and sign Windows artefacts (optional)`), enabled only when the
repository variable `CHESSTLE_SIGN_WINDOWS=true` and the secrets
`WINDOWS_SIGNING_PFX_BASE64` and `WINDOWS_SIGNING_PFX_PASSWORD` are set. It
signs the app binary before packaging (so the portable ZIP and installer embed
the signed executable), builds the artefacts, then signs the installer with
`signtool` and a timestamp authority. Without those variables the normal
unsigned packaging step runs. To use SignPath Foundation instead, replace that
single optional step with SignPath's GitHub action; Azure Artifact Signing
would likewise replace only that step with its signing command. Nothing in this
repository buys, requests or assumes a certificate.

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
- [`docs/RELEASE.md`](docs/RELEASE.md): packaging commands, NSIS layout, CI and
  signing details.
- [`docs/CLEAN_VM_TEST.md`](docs/CLEAN_VM_TEST.md): clean Windows 10/11 VM
  checklist and Linux verification notes.
