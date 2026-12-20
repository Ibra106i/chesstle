# Chesstle Terms of Use

**Status: DRAFT — not legal advice.** This draft needs owner and legal review
before a public release. Effective date: **[effective date to be filled in]**.
Contact: **[contact email to be filled in]**. This summary does not replace the
GNU GPL v3.0 licence text in [`LICENSE`](../LICENSE).

## Licence

Chesstle is free software released under the GNU General Public License,
version 3.0. You may use, study, share, modify and redistribute it under that
licence. The corresponding source for builds made from this project is at
**[source code URL to be filled in]** (the build can be pointed at a repository
with `CHESSTLE_SOURCE_URL`). The full licence text is bundled in the app under
Credits and in `LICENSE`.

## No warranty

Chesstle is provided "as is", without warranty of any kind, express or implied,
including fitness for a particular purpose. To the extent permitted by the
licence and applicable law, the authors are not liable for lost data, lost
games, engine output or other damages. Automatic backups and profile exports
are provided as a convenience; you are responsible for keeping copies of
anything you cannot lose.

## Third-party components

Chesstle drives or bundles work from other projects:

- Stockfish (19 on Linux and macOS; 18 per-CPU builds on Windows), licensed
  under GPL-3.0, runs as a separate process and is redistributed unmodified
  with its licence and authors files. Matching source is linked in the app
  under Settings > Credits.
- Inter and JetBrains Mono fonts are licensed under the SIL Open Font License
  1.1.
- The Cburnett chess piece set is licensed under GPL-2.0-or-later /
  GPL-3.0-or-later.
- Lichess piece sets and board themes keep their own licences, including
  non-commercial and share-alike terms for some sets. Those terms are listed
  in Settings > Credits and `docs/CREDITS.md`.
- Bundled puzzle and opening datasets are CC0; the tactics curriculum is
  CC BY-NC-SA 4.0 and the middle-game curriculum is CC BY 4.0.
- Rust crates keep their own licences; every crate resolved in `Cargo.lock` is
  listed in Settings > Credits and `docs/CREDITS.md`.

The exact notices are in [`THIRD-PARTY.md`](../THIRD-PARTY.md) and
[`docs/CREDITS.md`](CREDITS.md), generated from
`assets/credits/manifest.json`. Nothing in this document changes those
licences.

## Chess.com and Lichess

Chess.com and Lichess are independent services. Chesstle is not affiliated
with, sponsored by or endorsed by either of them. You can continue as a local
guest profile without linking any account. If you connect a Lichess account,
Chesstle uses Lichess OAuth to obtain a token for the existing import and
account lookup, and Disconnect asks Lichess to revoke it. You are responsible
for keeping your account use within their terms, their rate limits and any
rights you need to import the games.

## Optional Clerk account

Sign-in with Clerk is optional and only available when the build is configured
with Clerk application identifiers. It identifies you to Clerk through your
system browser; Chesstle runs no developer server holding your games, reviews
or settings. Linking an account keeps your local profile or creates a new one
on this computer. Managing or deleting the Clerk account happens on Clerk's
hosted page. Deleting your local data in Settings > Data is separate and does
not delete your online account.

## Crash reports, updates and feedback

- **No telemetry.** Chesstle has no usage ping, analytics or telemetry server
  and sends no usage data, counters or install identifiers.
- **Crash reports** stay local. The app shows the report contents first and
  sends nothing itself. Only if you click **Open GitHub issue** does it copy
  the report to your clipboard and open a prefilled GitHub issue in your
  system browser, where you choose whether to submit it.
- **Automatic update checks** are on by default and ask GitHub Releases for
  the latest version tag only. They can be turned off in Settings > Privacy;
  the app never downloads or installs an update automatically.
- **Send feedback** opens an external form or community invite in your system
  browser. Your use of that external service is governed by its own terms.

The current draft legal pages are bundled in the app (Settings > About &
legal). They are drafts pending owner and legal review and are not legal
advice.

## Your content and exports

Games, reviews, bots, themes, courses and settings you create stay on your
machine unless you export them or sync an account. You are responsible for
exported profile, PGN, JSON or course files and for where you save them.
Exported profiles do not include account tokens.

## Changes

This draft needs owner and legal review before a public release. Until then
the GPL-3.0 licence in `LICENSE` and the notices in `THIRD-PARTY.md` and
`docs/CREDITS.md` govern the software.
