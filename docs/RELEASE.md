# Release and packaging guide

This document collects the practical packaging details behind
[`README.md`](../README.md). **Status: beta release process.** It does not
replace the legal drafts in [`PRIVACY.md`](PRIVACY.md) and
[`TERMS.md`](TERMS.md).

## What gets built

| Platform | Artefacts | Notes |
| --- | --- | --- |
| Linux x86-64 | `Chesstle-<stamp>-linux-amd64.tar.gz`, `Chesstle-<stamp>-linux-x86_64.AppImage`, `chesstle_<version>_amd64.deb` | Stockfish 19 from `assets/engine/linux-x86-64`. |
| Windows x86-64 | `Chesstle-<stamp>-windows-x86_64.zip`, `Chesstle-<version>-windows-x86-64-setup.exe` | Three Stockfish 18 builds (AVX2/BMI2, SSE4.1/POPCNT, generic x86-64) fetched by `scripts/fetch_stockfish.py`. Installer built with NSIS. |
| macOS universal | `Chesstle-<stamp>-macos-universal.dmg` | Stockfish 19 universal binary; built only on macOS (`hdiutil`). |

`<stamp>` is `<cargo version>+<git short sha7>` unless `CHESSTLE_VERSION_STAMP`
is set. Installer and `.deb` file names use the plain `<version>` part.

Every artefact contains the staged directory `Chesstle/`:

```
Chesstle/
  chess-trainer(.exe)       release binary (LTO, stripped; no console on Windows)
  assets/
    engine/<platform>/      Stockfish binary/binaries, AUTHORS, Copying.txt, SOURCE.txt (where fetched)
    fonts/ pieces/ icons/ openings/ puzzles/
  content/README.md
  LICENSE
  THIRD-PARTY-NOTICES.txt   generated at package time
  VERSION                   stamp, version and platform
  THIRD-PARTY.md
```

All assets are discovered relative to the executable/staged folder, never via
developer paths. When testing a packaged build, move the staged folder (or
extracted archive) outside the repository and run it there.

## Build commands

Linux (run from the repository root):

```bash
CHESSTLE_VERSION_STAMP=0.1.0+local cargo build --release --bin chess-trainer
python3 scripts/package.py --platform linux \
  --binary target/release/chess-trainer \
  --engine-dir assets/engine/linux-x86-64 \
  --out dist --formats portable,deb,appimage \
  --appimagetool /path/to/appimagetool-x86_64.AppImage \
  --stamp 0.1.0+local
```

`appimagetool` is not bundled in the repository; download it from the AppImage
project or set `APPIMAGETOOL`. `dpkg-deb` is required for the `.deb`.

Windows (PowerShell, from the repository root):

```powershell
python scripts/fetch_stockfish.py --platform windows-x86-64 --out-dir engine/windows-x86-64
cargo build --release --bin chess-trainer
python scripts/package.py --platform windows `
  --binary target/release/chess-trainer.exe `
  --engine-dir engine/windows-x86-64 `
  --out dist --formats zip,installer `
  --stamp 0.1.0+local
```

Install NSIS (`makensis`) and put it on `PATH` or set `MAKENSIS`. The build-time
version stamp must be set before `cargo build` as well if the binary's
`--version` output should match; `package.py` uses `CHESSTLE_VERSION_STAMP`.

Windows resources (icon, `ProductName`, `FileDescription`, `CompanyName`,
`LegalCopyright`, `ProductVersion` with `Beta`, `FileVersion`) are embedded by
`build.rs` using `winresource`. The release profile uses `lto = true`,
`codegen-units = 1`, `strip = "debuginfo"` and `panic = "unwind"` (not
`panic = "abort"`, so the crash panic hook can run).

App icons all come from the wordmark in `assets/icons/brand-source.webp`.
Run `python3 scripts/make_icons.py` after replacing it to regenerate
`brand-1024.png` (macOS `.icns` source), `brand-256.png` (Linux hicolor icon,
AppImage icon and the in-app window icon set in `src/main.rs`) and `brand.ico`
(Windows exe resource, NSIS installer and shortcuts).

## Windows installer (NSIS)

Script: [`packaging/windows/chesstle.nsi`](../packaging/windows/chesstle.nsi).

- `RequestExecutionLevel user`, default directory
  `$LOCALAPPDATA\Programs\Chesstle` — per-user install, no UAC elevation.
- Installer title, branding text and Apps & Features display name include
  `${AppVersion} Beta`.
- Start Menu shortcut is created for the current user; a Desktop shortcut is an
  optional component, unchecked by default.
- The uninstaller shows a Yes/No prompt asking whether to delete user data,
  with **No (keep data)** as the default button. User data lives in
  `%APPDATA%\chesstrainer\ChessTrainer` (the `directories` crate data dir for
  `org`/`chesstrainer`/`ChessTrainer`); "Yes" removes that folder, "No" leaves
  it untouched. Application files and shortcuts are always removed.
- Silent install: `Chesstle-<version>-windows-x86-64-setup.exe /S` (default
  install dir). Silent uninstall: `Uninstall.exe /S`. Test the interactive
  uninstaller prompt as described in [`CLEAN_VM_TEST.md`](CLEAN_VM_TEST.md).

Why NSIS instead of cargo-wix or cargo-packager: see the README section
"Releases and packaging". In short, NSIS gives a small per-user installer with
full control over uninstaller behaviour and branding, while WiX produces an
MSI oriented toward machine-wide/admin installs and cargo-packager adds
indirection without removing the NSIS dependency.

## CI and release workflow

[`.github/workflows/release.yml`](../.github/workflows/release.yml) is triggered
by `v*` tags (or manual dispatch) and has four jobs:

1. `linux`: builds, packages tar.gz/deb/AppImage and writes
   `SHA256SUMS-linux-x86_64.txt`.
2. `windows`: fetches the Stockfish Windows variants, builds, ensures NSIS is
   present, packages ZIP + installer (optionally signed in a single step) and
   writes `SHA256SUMS-windows-x86_64.txt`.
3. `macos`: fetches Stockfish 19 for macOS, builds the app bundle/dmg and writes
   `SHA256SUMS-macos-universal.txt`.
4. `publish`: only for `v*` tags. Downloads all artefacts, renders release notes
   from [`.github/RELEASE_NOTES_TEMPLATE.md`](../.github/RELEASE_NOTES_TEMPLATE.md)
   and publishes the GitHub Release directly to the Releases tab, with the
   Beta label in its title and notes. Edit the notes afterwards if the tested
   distros/Windows versions or known limitations need updating.

### Build-time configuration and secrets

GitHub Actions supplies repository-derived defaults so the build never contains
`OWNER` placeholders:

| Variable | Default in workflow | Purpose |
| --- | --- | --- |
| `CHESSTLE_SOURCE_URL` | `<server>/<owner>/<repo>` | Corresponding source link in About/Credits/legal drafts. |
| `CHESSTLE_ISSUES_URL` | `<server>/<owner>/<repo>/issues/new` | Prefilled GitHub crash report issue URL. |
| `CHESSTLE_FEEDBACK_URL` | `<server>/<owner>/<repo>/issues/new` | Feedback button destination. |
| `CHESSTLE_UPDATE_FEED_URL` | `https://api.github.com/repos/<owner>/<repo>/releases/latest` | Launch update check. |
| `CHESSTLE_CONTACT_EMAIL` | placeholder | Contact shown in legal drafts / feedback dialog. |

Repository variables with the same names override these defaults without
editing code. Values are compiled in with `option_env!` and can also be
overridden at run time via the same environment variables.

**No telemetry server or Supabase credentials are used.** Chesstle v1 removed
the telemetry/usage ping; crash reports are local files and only open a
prefilled GitHub issue in the user's browser. If a future version reintroduces
an external endpoint, keep its URL/keys in repository secrets or variables
(`${{ secrets.NAME }}` / `${{ vars.NAME }}`) and never commit them.

### Optional Windows signing

The workflow has one optional signing step, `Package and sign Windows artefacts
(optional)`, gated by repository variable `CHESSTLE_SIGN_WINDOWS=true` plus
secrets `WINDOWS_SIGNING_PFX_BASE64` and `WINDOWS_SIGNING_PFX_PASSWORD`. When
enabled it signs `chess-trainer.exe` before packaging, then signs the installer
with `signtool` and a timestamp server. When disabled, the normal unsigned
packaging step runs. See README "SmartScreen and signing" for the free/paid
options researched (SignPath Foundation, Azure Artifact Signing, OV/EV
certificates) and their eligibility/cost. Do not commit a certificate or
password, and do not configure the variable until a legitimate certificate or
SignPath project exists.

## Release checklist

1. Ensure the legal drafts reflect the actual data flows and fill in effective
   date/contact/source URL placeholders if publishing publicly.
2. Bump `version` in `Cargo.toml`, run `cargo test --bin chess-trainer`, and
   commit.
3. Tag `v<version>` and push the tag (or run the workflow manually to test
   packaging without publishing).
4. Wait for the three platform jobs; the `publish` job puts the release on
   the Releases tab as soon as they pass.
5. Download and inspect the published assets and verify their checksums;
   complete the clean-VM checklist in [`CLEAN_VM_TEST.md`](CLEAN_VM_TEST.md)
   for the new build.
6. Edit the release notes to fill in tested OS/distro rows and any known
   limitations (the release is live from the moment the tag is pushed, so
   check notes carefully before tagging).
7. Record sizes/checksums and any untested platform in the release notes.

## Linux verification notes

- `.deb` declares the GTK/X11/Wayland runtime dependencies; audio is optional
  and uses whichever external player exists. Keyring use falls back to an
  owner-only file in the app data directory when no Secret Service is present.
- The AppImage requires FUSE on the host, or run it with
  `APPIMAGE_EXTRACT_AND_RUN=1`.
- The release linux job builds on `ubuntu-22.04` (glibc 2.35), not
  `ubuntu-latest`: the binary links against the runner's glibc, and a build on
  Ubuntu 26.04 (glibc 2.43) failed to load on Ubuntu 24.04 / Zorin 18 (glibc
  2.39) with `GLIBC_2.43 not found`. Do not move it back without checking
  `objdump -T target/release/chess-trainer | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1`
  stays at or below the oldest distro you claim to support.
- Local check on Zorin OS 18.1 (Ubuntu 24.04 noble), x86-64: the release build
  (stamp `0.1.0+8eb2c81`) produced portable tar.gz (127,465,159 bytes),
  AppImage (123,562,488 bytes) and `.deb` (113,968,292 bytes); checksums
  verified. Extracted/unpacked copies and the AppImage
  (`APPIMAGE_EXTRACT_AND_RUN=1`) were each run outside the repository with
  isolated `HOME`/`XDG_*` directories: each reported the expected `--version`,
  created `chesstrainer/chess-trainer.sqlite` in `$XDG_DATA_HOME`, started the
  bundled engine manager, and the bundled Stockfish 19 answered `uci`. The
  `.deb` depends on the GTK/X11/Wayland runtime libraries and does not require
  an audio player. Interactive play-through and non-Ubuntu distros remain to be
  tested against the checklist.
- Record tested distros in [`CLEAN_VM_TEST.md`](CLEAN_VM_TEST.md).
