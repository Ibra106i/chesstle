# Chesstle Privacy Notice

**Status: DRAFT — not legal advice.** This draft needs owner and legal review
before a public release. Effective date: **[effective date to be filled in]**.
Contact for privacy questions and data requests: **[contact email to be filled
in]**.

## Summary

Chesstle is a local-first desktop application. You can play, review and train
without an account, and your games, moves, reviews, names and settings are
never uploaded. There is no advertising and no third-party analytics SDK.

Chesstle has **no telemetry and no analytics**: it does not send usage pings,
install identifiers, counters or crash reports to a Chesstle server.

- **Crash reports** stay on your computer. A crash is written to a local file;
  on the next launch the app offers to report it and shows the full contents
  first. Only when you click **Open GitHub issue** does Chesstle copy the
  report to your clipboard and open a prefilled GitHub issue in your browser.
  Nothing is sent automatically; you choose whether to submit the issue.
- **Check for updates** is on by default and only asks GitHub Releases for the
  latest version tag of Chesstle. It can be turned off in Settings > Privacy.

Account sign-in with Clerk and Lichess login are optional and only run when
you start them.

## Profiles and what is stored on your machine

Chesstle keeps its data in a single SQLite database named
`chess-trainer.sqlite` in the operating system's per-user application data
directory (shown in Settings > Data, with an Open folder action). Nothing is
stored in the install directory. The database holds:

- one or more local profiles, each with a stable id, display name, creation
  time and an optional linked account id; the active profile is remembered in
  an `active-profile` marker file beside the database;
- per-profile games, reviews, move classifications, ratings, bots, bot games,
  puzzles, courses, repertoires, calibration results and settings;
- linked Chess.com and Lichess usernames and imported game archives;
- non-secret account metadata (Clerk email, display name, subject id, token
  expiry, Lichess username). Tokens are never stored in the database.

Install-level release preferences live in `release.json` beside the database:
the on-launch update-check toggle and a dismissed update version. These are not
tied to any profile or account.

Temporary WAV files for move and alert sounds are written to the operating
system temporary directory and are regenerated from code when needed. The app
also writes files only when you explicitly export a profile, PGN, JSON or
course file, save a theme or bot file, send feedback, or restore a backup;
those files stay where you save them.

## First run and profiles

On first launch the welcome screen offers **Continue as guest** (a local
profile with a display name you choose, no account) or **Sign in or create
account** (optional Clerk sign-in). Existing profiles can be continued or
removed from the welcome screen. Each profile's data is isolated; deleting the
active profile removes only that profile's rows and tokens.

## Backups and exports

Before every schema migration, and once per day while the app is used,
Chesstle writes a copy of the database to the `backups` folder inside the app
data directory. The newest seven automatic backups are kept. Startup runs an
integrity check; if the database is damaged or cannot be opened, the recovery
overlay offers to restore the newest backup or to continue without restoring
where possible.

**Export profile** in Settings > Data writes one JSON file containing the
profile's games as PGN and its settings. Account tokens and `account.*`
metadata are excluded from exports. **Import profile** creates a new local
profile from such a file without touching existing profiles.

## Crash reports (local only; GitHub issue only when you click)

If Chesstle crashes, a local panic hook writes `crash-report.txt` in the app
data directory. The file contains the app version, operating system and
version, the panic message and a stack backtrace. Your home directory is
replaced with `~`, the working directory is replaced with `<cwd>`, and the OS
account name is scrubbed. The report does not include profile names, game
data, tokens, environment variables or clipboard contents. Nothing is sent
automatically.

On the next launch, Chesstle offers **Report this crash**. Clicking it shows
the full report contents in the app first. From there:

- **Open GitHub issue** copies the report to your clipboard and opens a
  prefilled GitHub new-issue page in your system browser. Chesstle sends
  nothing itself; GitHub receives the request only when your browser opens the
  page, and the issue is submitted only if you choose to submit it. GitHub's
  own privacy statement applies to that request. The local crash file is
  removed after the browser is opened.
- **Copy report** copies the text so you can paste it into an issue manually.
- **Keep for later** leaves the file on disk and stops asking until the next
  launch.
- **Delete report** removes the file without reporting.

The GitHub issues URL is configured at build or run time with
`CHESSTLE_ISSUES_URL`. If it is not configured, the app only offers copying
and deleting the report. You can also delete `crash-report.txt` manually at
any time.

## Automatic update check (on by default, can be turned off)

On launch, and whenever you press **Check for updates** in Settings > Privacy,
Chesstle requests the latest release metadata from
`https://api.github.com/repos/OWNER/chesstle/releases/latest` (the exact
repository URL is configured at build time). The request asks GitHub only for
the latest release tag and page link. Chesstle sends no install id, account
data or usage counts with it. GitHub receives the connection's IP address and
standard HTTP headers under GitHub's own privacy statement. If a newer version
is found, Chesstle shows a small non-blocking banner with a link to the release
page, opened in your system browser. Nothing is downloaded or installed
automatically. Turn the on-launch check off in Settings > Privacy at any time.

## Send feedback

**Send feedback** in Settings and in the More drawer opens a configurable
feedback URL (a web form or Discord invite) in your system browser after
showing you the app version, operating system and a short copyable diagnostic
text. Chesstle does not send anything itself and nothing is uploaded until you
choose to submit the form or post in the community; what the external service
collects is governed by that service's own policy.

## Network access and outbound calls

Games and training work offline. Besides the update check above, network
requests happen only when you take an explicit action:

- `https://api.chess.com/pub` — public Chess.com archives when you start a
  Chess.com sync.
- `https://lichess.org` — Lichess game exports and account lookup when you
  start a Lichess sync, and the Lichess OAuth endpoints below when you connect.
- Lichess OAuth: `https://lichess.org/oauth` (authorize in your system
  browser), `https://lichess.org/api/token` (code exchange, POST, and token
  revocation, DELETE) and `https://lichess.org/api/account` (username lookup).
- Clerk OAuth (only when built with `CLERK_FRONTEND_API` and
  `CLERK_OAUTH_CLIENT_ID` and you choose sign-in): discovery at
  `https://<frontend>/.well-known/openid-configuration`, authorize at
  `/oauth/authorize`, token at `/oauth/token`, revoke at `/oauth/token/revoke`,
  userinfo at `/oauth/userinfo` and JWKS at `/.well-known/jwks.json` under the
  Clerk frontend API host.
- `https://api.github.com/repos/official-stockfish/Stockfish/releases/latest`
  and the official release asset URL — only when you press Check for updates
  in Settings > Engine.
- `https://tablebase.lichess.ovh` — only when you ask for Syzygy tablebase
  lookups or download the optional table files.
- The configured feedback URL, when you press Send feedback (opened in the
  system browser; the app sends no request itself).
- A prefilled GitHub new-issue URL in your system browser, only when you click
  **Open GitHub issue** in the crash report dialog (opened in the browser; the
  app sends no request itself).

Each request carries a descriptive `User-Agent` header identifying Chesstle and
its version, and HTTPS certificate validation is enabled. No email address,
token or authorization code is written to logs.

## Third parties

- **Clerk** (optional account sign-in). Clerk is the identity provider for
  optional Chesstle accounts. When you choose to sign in, Clerk processes your
  email address and authentication data under Clerk's own privacy policy.
  Chesstle stores only the non-secret account metadata listed above and never
  uploads your games or settings.
- **Lichess** (optional login and imports). Lichess processes the OAuth
  request and any games you import when you start an import.
- **Chess.com** (optional imports). Chesstle reads public archives from
  Chess.com when you start an import; no Chess.com credentials are requested
  or stored.
- **GitHub** (update check and release downloads). GitHub receives the update
  check request unless you turn it off, and serves Stockfish release downloads
  when you ask for them.
- **GitHub issues (optional crash reporting).** When you click **Open GitHub
  issue**, your browser opens a prefilled new-issue page on GitHub; GitHub
  receives the request and, if you submit it, the report text you reviewed.
- **Feedback destination.** A web form or Discord server chosen by the
  operator, opened only when you press Send feedback.

## Clerk account (optional)

Clerk sign-in uses OpenID Connect with authorization code flow and PKCE (S256),
a random state and nonce, and the system browser. The callback is a local
loopback listener on `127.0.0.1` ports 47821 to 47823, one request accepted,
state validated, then the listener closes. The ID token is verified against
the provider's JWKS (issuer, audience, expiry, nonce). Signing in links the
local profile to the account subject id or offers to create a new profile; it
does not upload games or other local data, and there is no developer server
holding your games.

## Lichess login (optional)

Lichess login uses OAuth with PKCE (S256) and the same loopback listener. The
minimal scope is requested; the access token (about one year, no refresh) is
used only for the existing Lichess import and account lookup. **Disconnect**
deletes the token locally and asks Lichess to revoke it.

## Credential storage

Clerk and Lichess tokens are kept in the operating system credential store
(Keyring on Windows, Secret Service on Linux). If no credential store is
available, Chesstle falls back to JSON files under `credentials/` in the app
data directory with owner-only permissions and shows a one-time notice. Tokens
are never stored in SQLite, never logged, and sent only to the service that
issued them. Signing out removes Clerk tokens (and revokes them when the
provider exposes a revocation endpoint); Disconnect removes Lichess tokens.
When an online token expires, Chesstle keeps working with the local profile
and asks you to sign in again.

## Diagnostics

Diagnostic tracing output goes to the process console (standard output) at the
log level selected by `RUST_LOG`. The app does not create a log file, attach
the output to a review or import, or send it anywhere. The separate local
crash file described above is written only after a panic and is never uploaded
by the app; reporting opens a prefilled GitHub issue in your browser only when
you click the button.

## Data we never upload

Chesstle never uploads:

- game contents, moves, PGN, opening lines or analysis trees;
- player names, profile names, usernames or email addresses (except to Clerk
  when you choose to sign in);
- your games, reviews, puzzle history, courses, repertoires or settings;
- your password (there is none in Chesstle) or account tokens;
- clipboard contents, files from your disk, or any usage counters.

## Deleting your data

- **Update preferences.** Delete `release.json` while Chesstle is closed to
  reset the on-launch update check and dismissed version.
- **Crash reports.** Delete `crash-report.txt` from the app data directory, or
  use **Delete report** in the crash overlay without reporting.
- On the welcome screen, **Remove profile** deletes a local profile (with a
  confirmation) and its games, reviews, settings and tokens.
- In Settings > Data, **Delete all local data** requires typing `DELETE` and
  deletes the active profile and its local data, including its stored tokens.
  Other local profiles are not touched. Deleting your online Clerk account is
  a separate action in Settings > Account, which opens Clerk's hosted page;
  it does not delete local data.
- To remove everything, close Chesstle and delete its application data
  directory, including `chess-trainer.sqlite`, `release.json`,
  `crash-report.txt`, the `backups` folder and the `credentials` folder.
- If you submitted a crash report as a GitHub issue, edit or delete the issue
  through GitHub under GitHub's own controls.

## Screenshot and performance harness

The sample profile used for screenshots is created only when the harness
environment variables are set (`CT_SHOT_DIR` or `CT_SHOT_DEMO=1`). A normal
launch never seeds it. Performance runs are also opt-in through environment
variables and write only the report file you ask for.

## Changes

This notice is a draft for owner and legal review and is not legal advice. It
describes the network and storage paths present in the source tree at the time
of writing. If you find a discrepancy, please contact **[contact email to be
filled in]**.
