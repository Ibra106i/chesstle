# Chesstle Privacy Notice

Status: draft for owner and legal review.

## Summary

Chesstle is a local desktop application. It has no user accounts with the
developer, no telemetry, no analytics, no advertising and no crash reporting.
Nothing is uploaded to the developer or to a third party.

## What is stored on your machine

Chesstle keeps its data in a single SQLite database named
`chess-trainer.sqlite` in the operating system's per-user application data
directory (the exact path is shown in Settings > Account > Storage). That
database holds:

- profile names, avatars and per-profile settings;
- linked Chess.com and Lichess usernames and the imported game archives;
- games, reviews, move classifications, bots, bot games, puzzles, courses,
  repertoires and calibration results you create;
- themes, keyboard preferences, board and piece choices, and the optional
  Lichess token described below.

Temporary WAV files for move and alert sounds are written to the operating
system temporary directory and are regenerated from code when needed. The app
also writes files only when you explicitly export a PGN, JSON or course file,
choose a folder for a custom piece set, or save a theme or bot file; those
files stay wherever you save them.

## Network access

The only network code in Chesstle is the importer transport in
`src/import/http.rs`. Requests are made only after you link an account and start
a sync, and they go only to:

- `https://api.chess.com/pub` for Chess.com public archives;
- `https://lichess.org` for Lichess exports and account information.

Each request carries a descriptive `User-Agent` header identifying Chesstle and
its version. Chesstle does not fetch updates, load remote fonts, call home or
send usage data. There are no third-party analytics or advertising SDKs.

## Lichess API token

A Lichess personal API token is optional and raises import rate limits. When
you save one, it is stored in the local profile settings table of the same
SQLite database, in plain text, and is not encrypted by Chesstle. It is never
written to logs or sync records. The only place it is sent is the
`Authorization: Bearer ...` header on requests to `https://lichess.org`. You can
clear it with the **Clear** action on the Accounts screen or by deleting the
profile; deleting the database file removes it too.

## Diagnostics

Diagnostic tracing output goes to the process console (standard output) at the
log level selected by `RUST_LOG`. The app does not create a log file, attach
the output to a review or import, or send it anywhere. If you launch the app
from a terminal or your shell redirects output, your own environment controls
where that text goes.

## Deleting your data

- Deleting a profile in the profile switcher removes that profile and, through
  database cascades, its games, reviews, settings, themes, puzzles, courses and
  linked accounts. The last remaining profile cannot be deleted.
- To remove everything, close Chesstle and delete its application data
  directory, including `chess-trainer.sqlite`. Exported files you saved
  elsewhere are not touched.
- Clearing a Lichess token in Accounts removes it from the profile settings
  immediately.

## Screenshot and performance harness

The sample profile used for screenshots is created only when the harness
environment variables are set (`CT_SHOT_DIR` or `CT_SHOT_DEMO=1`). A normal
launch never seeds it. Performance runs are also opt-in through environment
variables and write only the report file you ask for.

## Changes

This notice is a draft for owner and legal review. It describes the network
and storage paths present in the source tree at the time of writing. If you
find a discrepancy, please open an issue in the project repository.
