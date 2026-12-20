# Chesstle {{VERSION}} Beta

Released {{DATE}} (`{{TAG}}`). **This is beta software.** Please keep a copy of
anything you cannot lose and report problems so they can be fixed before a
stable release.

## What's in this release

Chesstle is a local desktop chess trainer: live games with a Stockfish coach,
game review with move classification, a custom bot builder, review queue,
puzzles, openings, endgames and a daily plan. Games, reviews, profiles and
settings stay on this computer. There is no telemetry or analytics, and crash
reports are local files that only leave your machine if you choose to open a
prefilled GitHub issue in your browser.

## Install

### Windows 10/11 (x86-64)

- **Installer:** download `Chesstle-{{VERSION}}-windows-x86-64-setup.exe` and
  run it. The installer is per-user and does not need administrator rights. It
  installs to `%LOCALAPPDATA%\Programs\Chesstle`, adds a Start Menu shortcut,
  and offers an optional desktop shortcut. The uninstaller asks whether to
  delete your user data and keeps it by default.
- **Portable ZIP:** download the `Chesstle-...-windows-x86_64.zip` asset (the
  file name includes the short commit stamp), extract it anywhere and run
  `chess-trainer.exe`. The `assets` folder must stay next to the executable.
- The app bundles three Stockfish builds (AVX2/BMI2, SSE4.1/POPCNT and generic
  x86-64) and picks the best one for your CPU at startup.

### Linux (x86-64)

- **AppImage:** download the `Chesstle-...-linux-x86_64.AppImage` asset (the
  file name includes the short commit stamp), `chmod +x` it and run it. It
  needs a desktop with GTK3/X11 or Wayland.
- **Debian/Ubuntu `.deb`:** `sudo apt install ./chesstle_{{VERSION}}_amd64.deb`.
- **Portable tar.gz:** extract and run `./chess-trainer` from the extracted
  folder so the bundled `assets` directory is found.
- Sound is optional: if `pw-play`, `paplay`, `aplay` or `ffplay` is unavailable
  the game still runs silently. Credential storage falls back to an owner-only
  file when no system keyring is available.
- Linux test results for this release: see `docs/CLEAN_VM_TEST.md` (fill in the
  distros actually tested before un-drafting the release).

### macOS

- Download `Chesstle-{{VERSION}}-macos-universal.dmg`, open it and copy
  `Chesstle.app` to Applications. The bundle is not notarised unless signing is
  configured; right-click > Open may be required.

## Verify the downloads

Each platform ships a `SHA256SUMS-<platform>.txt` file:

- Windows (PowerShell): `Get-FileHash <file> -Algorithm SHA256` and compare.
- Linux/macOS: `sha256sum -c SHA256SUMS-linux-x86_64.txt` (or `shasum -a 256 -c`).

## Known limitations

- Beta quality. Back up your local data via the in-app profile export before
  trying risky operations.
- Windows builds are **not code-signed** unless the release pipeline was run
  with signing configured, so Microsoft Defender SmartScreen may show an
  "unknown publisher" warning. Verify the SHA-256 checksum above before running.
- Stockfish on Windows is release `sf_18` per-CPU builds (AVX2, SSE4.1, generic)
  because `sf_19` ships one universal Windows archive; Linux and macOS use
  `sf_19`. All are GPLv3; the source link ships in `assets/engine/.../SOURCE.txt`.
  A failed engine start shows the engine name and CPU features instead of
  crashing.
- Feedback, source and crash-issue links use the repository configured at build
  time; if a link is unconfigured the app explains which environment variable
  to set.
- The legal documents (`docs/PRIVACY.md`, `docs/TERMS.md`) are marked DRAFT
  until the owner fills in the effective date, contact address and repository
  URLs.
- Windows clean-VM testing is tracked in `docs/CLEAN_VM_TEST.md`; note here
  which Windows versions were actually tested for this tag.

## Release assets

{{ASSETS}}

## Feedback

- Report bugs and crashes: {{REPOSITORY}}/issues
- Privacy questions: see `docs/PRIVACY.md` and the contact configured in the
  build (placeholder until the owner fills it in).
- Please include your Chesstle version (`chess-trainer --version` or
  Settings > About), operating system and what you were doing when the problem
  happened. Crash reports are never sent automatically.
