# Chesstle Privacy Notice

Status: draft for owner and legal review.

## Summary

Chesstle is a local-first desktop application. You can play, review and train
without an account. There is no telemetry, no analytics, no advertising and no
crash reporting. Account sign-in with Clerk and Lichess login are optional and
only run when you start them.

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

Temporary WAV files for move and alert sounds are written to the operating
system temporary directory and are regenerated from code when needed. The app
also writes files only when you explicitly export a profile, PGN, JSON or
course file, save a theme or bot file, or restore a backup; those files stay
where you save them.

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

## Network access and outbound calls

Games and training work offline. Chesstle does not fetch updates, load remote
fonts, call home or send usage data at launch. There are no third-party
analytics or advertising SDKs. Network requests happen only when you take an
explicit action, and they are:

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
  and the official release asset URL — only when you press Check for updates.
- `https://tablebase.lichess.ovh` — only when you ask for Syzygy tablebase
  lookups.

Each request carries a descriptive `User-Agent` header identifying Chesstle and
its version, and HTTPS certificate validation is enabled. No email address,
token or authorization code is written to logs.

## Clerk account (optional)

Clerk sign-in uses OpenID Connect with authorization code flow and PKCE (S256),
a random state and nonce, and the system browser. The callback is a local
loopback listener on `127.0.0.1` ports 47821 to 47823, one request accepted,
state validated, then the listener closes. The ID token is verified against
the provider's JWKS (issuer, audience, expiry, nonce). Signing in links the
local profile to the account subject id or offers to create a new profile; it
does not upload games or other local data, and there is no developer server.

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
the output to a review or import, or send it anywhere.

## Deleting your data

- On the welcome screen, **Remove profile** deletes a local profile (with a
  confirmation) and its games, reviews, settings and tokens.
- In Settings > Data, **Delete all local data** requires typing `DELETE` and
  deletes the active profile and its local data, including its stored tokens.
  Other local profiles are not touched. Deleting your online Clerk account is
  a separate action in Settings > Account, which opens Clerk's hosted page;
  it does not delete local data.
- To remove everything, close Chesstle and delete its application data
  directory, including `chess-trainer.sqlite` and the `backups` folder.

## Screenshot and performance harness

The sample profile used for screenshots is created only when the harness
environment variables are set (`CT_SHOT_DIR` or `CT_SHOT_DEMO=1`). A normal
launch never seeds it. Performance runs are also opt-in through environment
variables and write only the report file you ask for.

## Changes

This notice is a draft for owner and legal review. It describes the network
and storage paths present in the source tree at the time of writing. If you
find a discrepancy, please open an issue in the project repository.
