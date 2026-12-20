# Chesstle Terms of Use

Status: draft for owner and legal review. This summary does not replace the
GPL-3.0 licence text in [`LICENSE`](../LICENSE).

## Licence

Chesstle is free software released under the GNU General Public License,
version 3.0. You may use, study, share and modify it under that licence. The
source code in this repository is the corresponding source for the builds made
from it.

## No warranty

Chesstle is provided "as is", without warranty of any kind, express or implied,
including fitness for a particular purpose. To the extent permitted by the
licence and applicable law, the authors are not liable for lost data, lost
games, engine output or other damages. Automatic backups and profile exports
are provided as a convenience; you are responsible for keeping copies of
anything you cannot lose.

## Third-party components

Chesstle drives or bundles work from other projects:

- Stockfish, licensed under GPL-3.0, runs as a separate process.
- Inter and JetBrains Mono fonts are licensed under the SIL Open Font License
  1.1.
- The Cburnett chess piece set is licensed under GPL-3.0-or-later.
- Rust crates keep their own licences.

The exact notices are in [`THIRD-PARTY.md`](../THIRD-PARTY.md). Nothing in
this document changes those licences.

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
system browser; Chesstle runs no server and does not upload your games,
reviews or settings. Linking an account keeps your local profile or creates a
new one on this computer. Managing or deleting the Clerk account happens on
Clerk's hosted page. Deleting your local data in Settings > Data is separate
and does not delete your online account.

## Your content and exports

Games, reviews, bots, themes, courses and settings you create stay on your
machine unless you export them or sync an account. You are responsible for
exported profile, PGN, JSON or course files and for where you save them.
Exported profiles do not include account tokens.

## Changes

This draft needs owner and legal review before a public release. Until then
the GPL-3.0 licence in `LICENSE` and the notices in `THIRD-PARTY.md` govern
the software.
