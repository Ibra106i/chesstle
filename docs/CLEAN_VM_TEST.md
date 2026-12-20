# Clean VM test checklist

Use a clean Windows 10 (22H2) or Windows 11 (23H2+) x86-64 virtual machine with
no development tools, no Rust toolchain and no prior Chesstle data. Take a VM
snapshot before starting so each run begins from the same state. Test with a
standard (non-administrator) user account to prove the installer is per-user.

The helper script [`scripts/clean_vm_test.ps1`](../scripts/clean_vm_test.ps1)
automates the silent install checks, locates the data folder, and drives the
two uninstaller prompts; it pauses for the manual UI steps below. Record actual
results in the table at the end of this file or in the draft release notes for
the tag being tested.

## Windows 10/11 checklist

### 0. Preparation

- [ ] Clean VM with internet access and an audio output (VM audio can be
      enabled or a headset passed through; note if audio cannot be verified).
- [ ] Confirm the VM is not an administrator for the test user (or approve no
      UAC prompt during install).
- [ ] Copy `Chesstle-<version>-windows-x86-64-setup.exe`,
      `Chesstle-<stamp>-windows-x86_64.zip` and
      `SHA256SUMS-windows-x86_64.txt` into a test folder.
- [ ] Verify checksums in PowerShell:
      `Get-FileHash .\Chesstle-* -Algorithm SHA256` matches the sums file.
- [ ] Optional: observe whether SmartScreen warns (expected for an unsigned
      build; note the exact message and whether "More info > Run anyway" works).

### 1. Install

- [ ] Run the installer as the standard user; **no UAC/admin prompt** appears.
- [ ] Installer title/welcome/branding shows **Beta** and the version.
- [ ] Default install folder is
      `%LOCALAPPDATA%\Programs\Chesstle` (can be changed).
- [ ] Desktop shortcut checkbox is present and **unchecked by default**; leave
      it unchecked for the first run, and optionally re-test once checked.
- [ ] Finish page can launch Chesstle; install completes without errors.
- [ ] `%LOCALAPPDATA%\Programs\Chesstle\chess-trainer.exe` and the `assets`
      folder exist; `assets\engine\windows-x86-64\` contains
      `stockfish-avx2.exe`, `stockfish-sse41-popcnt.exe`, `stockfish-x86-64.exe`,
      `Copying.txt`, `AUTHORS` and `SOURCE.txt`.
- [ ] Start Menu shows **Chesstle**. Apps & Features / Installed apps shows
      **Chesstle <version> Beta**.
- [ ] `chess-trainer.exe` has the Chesstle icon and file version info; no
      console window appears when launched.

### 2. First launch and welcome flow

- [ ] App opens to the welcome screen; window title shows Chesstle.
- [ ] Privacy/terms/credits links open/show the expected content; About shows
      **Beta**, version and a configured (non-`OWNER`) source link.
- [ ] No mandatory account is needed; create a **guest profile** and enter the
      app.

### 3. Gameplay and engine

- [ ] Start a full bot game at a low level and play it to checkmate, draw or
      resignation (full game, not just one move).
- [ ] Engine responds every move; no engine-missing error. Settings > Engine
      names the chosen Stockfish variant and CPU features.
- [ ] (Optional on older hardware or VM with masked CPU features) confirm a
      fallback variant is selected rather than crashing; if you can simulate a
      failed engine, the error names the engine and CPU info and the app stays
      alive.

### 4. Review, appearance, sound

- [ ] Open the finished game in Review; classification/coach output appears and
      the review completes.
- [ ] Change the piece set in Settings/Appearance; board updates immediately.
- [ ] Play a move/capture: sound plays. If no audio player/device is present,
      the app stays silent without errors or crashes.

### 5. Reopen persistence

- [ ] Close Chesstle completely.
- [ ] Verify `%APPDATA%\chesstrainer\ChessTrainer\data\chess-trainer.sqlite`
      exists (and is non-trivial in size).
- [ ] Reopen Chesstle: guest profile is still selected/available, the finished
      game and its review remain, and the changed piece set is still active.
- [ ] Crash-report sanity: no crash dialog appears in normal use; delete
      `crash-report.txt` if a test panic created one.

### 6. Uninstall — keep data (default)

- [ ] Open Apps & Features > Chesstle > Uninstall (or run
      `%LOCALAPPDATA%\Programs\Chesstle\Uninstall.exe`).
- [ ] Prompt asks whether to delete user data; the default button is **No
      (keep)**. Press Enter / choose No without changing the default.
- [ ] App files under `%LOCALAPPDATA%\Programs\Chesstle` are removed; Start
      Menu (and Desktop if created) shortcuts are removed; Apps & Features
      entry disappears.
- [ ] User data in `%APPDATA%\chesstrainer\ChessTrainer` **still exists**.

### 7. Uninstall — delete data

- [ ] Reinstall from the same installer (data from the previous run is still
      present; app launches with existing profile).
- [ ] Uninstall again; this time explicitly choose **Yes (delete)** in the
      prompt.
- [ ] Verify `%LOCALAPPDATA%\Programs\Chesstle` and
      `%APPDATA%\chesstrainer\ChessTrainer` are both gone.

### 8. Portable ZIP

- [ ] Extract the portable ZIP to a clean folder outside any install
      directory (for example `C:\Users\<user>\Desktop\ChesstlePortable`).
- [ ] Run `chess-trainer.exe`; app starts, finds its bundled assets/engine and
      can play a move. Delete the folder afterwards and confirm it did not rely
      on the repository/source tree.

### 9. Release checks

- [ ] Note Windows edition/version, CPU features (if known), installer size,
      portable ZIP size, and any warnings observed.
- [ ] Attach a crash report or logs only if a failure occurs (remember crash
      reports are local until you choose to open a GitHub issue).

## Linux verification checklist

Test the Linux artefacts on a clean desktop VM or spare machine with a standard
user account:

- [ ] **`.deb`**: `sudo apt install ./chesstle_<version>_amd64.deb`; launch from
      the application menu or `chesstle`; assets/engine found; play a move;
      uninstall with `sudo apt remove chesstle` leaves user data in
      `~/.local/share/chesstrainer`.
- [ ] **AppImage**: `chmod +x Chesstle-*-linux-x86_64.AppImage` and run; if
      FUSE is unavailable, run with `APPIMAGE_EXTRACT_AND_RUN=1`; assets/engine
      found; play a move.
- [ ] **Portable tar.gz**: extract outside the source tree and run
      `./chess-trainer` from the extracted `Chesstle` folder.
- [ ] Verify SHA-256 with `sha256sum -c SHA256SUMS-linux-x86_64.txt`.
- [ ] Missing optional dependencies: on a minimal desktop without
      `pw-play`/`paplay`/`aplay`/`ffplay`, moves are silent and the app does not
      crash; without a Secret Service keyring, sign-in tokens are stored in an
      owner-only file and the app explains this rather than failing. Record
      whether these fallbacks were exercised.
- [ ] About/Privacy show **Beta**, no telemetry, and the crash-report flow
      shows report text before opening any browser URL (if tested).

### Tested distros for this release

Fill in for the tag being released. Local preparation verification was done
on **Zorin OS 18.1 (Ubuntu 24.04 noble base), x86-64**, with `pw-play`, `aplay`,
`ffplay` and `xdg-open` present and `secret-tool` absent. The release build
(LTO, stripped, `0.1.0+8eb2c81`) was packaged into tar.gz (127,465,159 bytes),
AppImage (123,562,488 bytes) and `.deb` (113,968,292 bytes); each archive
passed `sha256sum -c`. The tar.gz was extracted, the `.deb` unpacked with
`dpkg-deb -x`, and the AppImage run with `APPIMAGE_EXTRACT_AND_RUN=1`, all
under `/tmp/ct-isolated` with isolated `HOME`/`XDG_DATA_HOME`/`XDG_CONFIG_HOME`
and working directory `/tmp` (no source tree). Each reported
`Chesstle 0.1.0+8eb2c81`, created its database under
`$XDG_DATA_HOME/chesstrainer` and logged
`engine manager started in Split mode (bundled)` while booting the UI headlessly
(`CT_PERF_OUT`, `home_idle`). The bundled Stockfish 19 answered `uci`. The
interactive GUI click-through (full game, review, pieces, sound, keyring
fallback) and the other distros/Windows rows below still need a desktop test
session.

| Distro / version | Desktop / Wayland or X11 | Artefact | Audio fallback | Keyring fallback | Result |
| --- | --- | --- | --- | --- | --- |
| Zorin OS 18.1 (Ubuntu noble), x86-64 | Headless boot on Wayland/X11 session; interactive GUI not exercised | tar.gz / AppImage / .deb | External players present; fallback not exercised | `secret-tool` absent; fallback not exercised interactively | Version, isolated startup, bundled engine manager and UCI engine OK; interactive checklist pending |
| Ubuntu 24.04, x86-64 | | | | | Not tested yet |
| Fedora 41, x86-64 | | | | | Not tested yet |
| Debian 12, x86-64 | | | | | Not tested yet |

## Windows results for this release

| Windows version | Installer | Full game | Review | Pieces | Sound | Persistence | Uninstall keep | Uninstall delete | Portable | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Windows 10 22H2 | Not tested yet | | | | | | | | | |
| Windows 11 23H2+ | Not tested yet | | | | | | | | | |

> Automated builds run on GitHub Actions `windows-latest` and `ubuntu-latest`,
> which verifies compilation and packaging only, not the interactive checklist
> above. Do not mark a release tested on a Windows version until the checklist
> has been run on a clean VM of that version.
