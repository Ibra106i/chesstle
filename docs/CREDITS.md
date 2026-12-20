# Credits and licences

Chesstle is free software under the GNU General Public License v3.0.
This file is generated from `assets/credits/manifest.json` by
`scripts/make_credits.py`; the same manifest drives the in-app
**Settings > Credits** screen.

## Source code and GPLv3

- Chesstle source code: <https://github.com/OWNER/chesstle>
  (replace `OWNER/chesstle` with the real repository before release; the
  in-app link reads `CHESSTLE_SOURCE_URL` at build or run time).
- Chesstle is licensed under the GNU General Public License v3.0; the full
  licence text is bundled in [`LICENSE`](../LICENSE).
- **Stockfish is GPLv3 free software.** Chesstle drives Stockfish as a
  separate process over a pipe; unmodified official Stockfish binaries are
  redistributed with their licence text (`Copying.txt`), `AUTHORS` and
  `SOURCE.txt` beside the binaries. Linux and macOS bundle Stockfish 19
  (<https://github.com/official-stockfish/Stockfish/tree/sf_19>); Windows bundles Stockfish 18 per-CPU builds
  (AVX2/BMI2, SSE4.1/POPCNT and generic x86-64, picked at runtime) from
  <https://github.com/official-stockfish/Stockfish/tree/sf_18>.

### GPLv3 obligations in plain language

- Chesstle as a whole is distributed under GPLv3. Anyone who receives a
  copy may use, study, share, modify and redistribute it under the same
  licence.
- If you distribute a modified build, you must provide the complete
  corresponding source (including your modifications) under GPLv3 and
  keep copyright and licence notices intact.
- Stockfish runs as a separate program, invoked over the UCI text
  protocol rather than linked into Chesstle. Chesstle does not change
  Stockfish; it is redistributed unmodified under GPLv3 with its source
  link above. Distributing Chesstle with Stockfish is distribution of
  both programs, so the Stockfish licence and source offer travel with
  the build. If you replace Stockfish with a modified engine, that
  engine's source must be offered under GPLv3 too.
- There is no warranty, to the extent permitted by law. The full terms
  are in `LICENSE`; this summary is plain-language guidance, not legal
  advice.

## Bundled licence texts

- GNU GPL v3.0: `LICENSE`
- Stockfish licence: `assets/engine/linux-x86-64/Copying.txt`
- Stockfish authors: `assets/engine/linux-x86-64/AUTHORS`
- SIL Open Font License 1.1: `assets/fonts/licenses/OFL-1.1.txt`
- Lichess lila artwork notice: `assets/lichess/COPYING.md`

## Summary of components

- Application: 1
- Engine: 1
- Fonts: 2
- Icons: 1
- Sounds: 1
- Artwork: 2
- Lichess piece sets: 44
- Lichess board themes: 27
- Datasets: 6
- Rust crates: 544

## Application

### Chesstle

- Author: Chesstle contributors
- Licence: GNU General Public License v3.0
- Link: <https://github.com/OWNER/chesstle>
- Licence text: `LICENSE`
- Notes: The application itself. Source code link is configured in one place (see docs/RELEASE.md).

## Engine

### Stockfish 19 (Linux/macOS) / 18 variants (Windows)

- Author: The Stockfish developers (see assets/engine/linux-x86-64/AUTHORS)
- Licence: GNU General Public License v3.0
- Link: <https://github.com/official-stockfish/Stockfish/tree/sf_19>
- Licence text: `assets/engine/linux-x86-64/Copying.txt`
- Notes: Bundled unmodified official builds driven over the UCI text protocol: sf_19 on Linux/macOS and sf_18 per-CPU variants (AVX2/BMI2, SSE4.1/POPCNT, generic x86-64) on Windows. Licence text, AUTHORS and SOURCE.txt ship beside the binaries.

## Fonts

### Inter

- Author: Rasmus Andersson (https://rsms.me/inter/)
- Licence: SIL Open Font License 1.1
- Link: <https://rsms.me/inter/>
- Licence text: `assets/fonts/licenses/OFL-1.1.txt`
- Notes: Regular, Medium and SemiBold bundled in assets/fonts.

### JetBrains Mono

- Author: The JetBrains Mono Project Authors (https://www.jetbrains.com/lp/mono/)
- Licence: SIL Open Font License 1.1
- Link: <https://www.jetbrains.com/lp/mono/>
- Licence text: `assets/fonts/licenses/OFL-1.1.txt`
- Notes: Regular and Medium bundled in assets/fonts.

## Icons

### Chesstle interface icons and brand mark

- Author: Chesstle contributors
- Licence: GNU General Public License v3.0
- Link: <https://github.com/OWNER/chesstle>
- Licence text: `LICENSE`
- Notes: Bespoke SVG interface icons in assets/icons plus the brand SVG/PNG/ICO. No third-party icon font is bundled.

## Sounds

### Move, capture, check and alert sounds

- Author: Chesstle contributors (synthesized in code)
- Licence: GNU General Public License v3.0
- Link: <https://github.com/OWNER/chesstle>
- Licence text: `LICENSE`
- Notes: Generated as short WAV files by src/sound.rs at runtime. No third-party audio files are bundled.

## Artwork

### Cburnett chess pieces

- Author: Colin M.L. Burnett
- Licence: GPL-2.0-or-later / GPL-3.0-or-later
- Link: <https://en.wikipedia.org/wiki/User:Cburnett>
- Licence text: `LICENSE`
- Notes: Twelve SVGs bundled in assets/pieces/cburnett, compatible with Chesstle's GPL-3.0.

### Lichess lila artwork collection notice

- Author: The lila authors
- Licence: AGPL-3.0-or-later (notice); individual sets vary
- Link: <https://github.com/lichess-org/lila/blob/master/COPYING.md>
- Licence text: `https://github.com/lichess-org/lila/blob/master/COPYING.md`
- Notes: The full per-set terms are bundled in assets/lichess/COPYING.md and listed below for every piece set and board theme.

## Datasets

### Lichess open puzzle database

- Author: Lichess (https://database.lichess.org/)
- Licence: CC0 1.0 public domain dedication
- Link: <https://database.lichess.org/#puzzles>
- Licence text: `https://creativecommons.org/publicdomain/zero/1.0/`
- Notes: Starter pack sampled into assets/puzzles/lichess_db_puzzle.sqlite.

### Lichess chess-openings TSV library

- Author: Lichess (https://github.com/lichess-org/chess-openings)
- Licence: CC0 1.0 public domain dedication
- Link: <https://github.com/lichess-org/chess-openings>
- Licence text: `https://creativecommons.org/publicdomain/zero/1.0/`
- Notes: a.tsv to e.tsv bundled verbatim in assets/openings.

### Lichess monthly opening tree pack

- Author: Lichess (https://database.lichess.org/)
- Licence: CC0 1.0 public domain dedication
- Link: <https://database.lichess.org/#standard_games>
- Licence text: `https://creativecommons.org/publicdomain/zero/1.0/`
- Notes: Built from the 2013-01 standard rated PGN; bundled as assets/openings/lichess_2013-01.sqlite.

### Syzygy endgame tablebases

- Author: Ronald de Man and contributors
- Licence: CC0 1.0 public domain dedication
- Link: <https://tablebase.lichess.ovh/tables/standard/>
- Licence text: `https://creativecommons.org/publicdomain/zero/1.0/`
- Notes: Not bundled; downloaded only when the user asks in Settings > Endgames.

### Tactics curriculum lessons

- Author: Chesstle contributors
- Licence: CC BY-NC-SA 4.0
- Link: <https://creativecommons.org/licenses/by-nc-sa/4.0/>
- Licence text: `https://creativecommons.org/licenses/by-nc-sa/4.0/`
- Flags: Non-commercial, Share-alike
- Notes: content/tactics/*.md, 21 authored lessons compiled into the tactics course.

### Middle-game curriculum lessons

- Author: Chesstle contributors
- Licence: CC BY 4.0
- Link: <https://creativecommons.org/licenses/by/4.0/>
- Licence text: `https://creativecommons.org/licenses/by/4.0/`
- Notes: content/middlegame/*.md and the bundled middle-game course.

## Non-commercial, share-alike and restricted assets

These artwork or content entries carry non-commercial (NC), share-alike
(SA) or restricted/unknown terms. They are not sold separately and keep
their own terms; the GPLv3 does not override them.

| Component | Category | Author | Licence | Flags | Link |
|---|---|---|---|---|---|
| alpha | Lichess piece sets | Eric Bentzen | "free for personal non commercial use" (see zip (http://www.enpassant.dk/chess/downl/alpha.zip)) | Non-commercial, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/alpha> |
| anarcandy | Lichess piece sets | caderek (https://github.com/caderek) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/anarcandy> |
| caliente | Lichess piece sets | avi (https://github.com/avi-0/caliente) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/caliente> |
| california | Lichess piece sets | Jerry S. (https://sites.google.com/view/jerrychess/home) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/california> |
| cardinal | Lichess piece sets | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/cardinal> |
| chess7 | Lichess piece sets | Style-7 (http://www.styleseven.com/) | "freeware" | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/chess7> |
| chessboart | Lichess piece sets | Michał Fudalej / ChessboArt (https://chessboart.com) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/chessboart> |
| companion | Lichess piece sets | David L. Brown | "freeware" (http://www.enpassant.dk/chess/fonteng.htm#GC) | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/companion> |
| cooke | Lichess piece sets | fejfar (https://github.com/fejfar) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/cooke> |
| disguised | Lichess piece sets | danegraphics | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/disguised> |
| dubrovny | Lichess piece sets | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/dubrovny> |
| fresca | Lichess piece sets | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/fresca> |
| gioco | Lichess piece sets | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/gioco> |
| horsey | Lichess piece sets | cham, michael1241 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/horsey> |
| icpieces | Lichess piece sets | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/icpieces> |
| leipzig | Lichess piece sets | Armando Hernandez Marroquin | "freeware" (http://www.enpassant.dk/chess/fonteng.htm#LEIPZIG) | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/leipzig> |
| maestro | Lichess piece sets | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/maestro> |
| minimal-warmth | Lichess piece sets | blunder_reign (https://lichess.org/@/blunder_reign) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/minimal-warmth> |
| monarchy | Lichess piece sets | slither77 (https://github.com/slither77) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/monarchy> |
| papercut | Lichess piece sets | Nikolay Anzarov (https://nikoichu.itch.io/) | CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/) | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/papercut> |
| reillycraig | Lichess piece sets | Reilly Craig (https://instagram.com/fader_) | See Lichess COPYING.md | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/reillycraig> |
| riohacha | Lichess piece sets | Unknown | See Lichess COPYING.md | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/riohacha> |
| shahi-ivory-brown | Lichess piece sets | Tamer Karatekin | Free for personal and commercial use, but non-derivative non-modify license (Şahî Chess & Shatranj Font License v1.0 – https://github.com/TamerKaratekin/shahi-chess-shatranj-font/blob/main/LICENSE.txt) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/shahi-ivory-brown> |
| shapes | Lichess piece sets | flugsio (https://github.com/flugsio/chess_shapes) | CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/) | Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/shapes> |
| staunty | Lichess piece sets | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/staunty> |
| tatiana | Lichess piece sets | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/tatiana> |
| totoy | Lichess piece sets | Kosal Sen (https://github.com/lichess-org/lila) | CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/) | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/totoy> |
| xkcd | Lichess piece sets | Randall Munroe (https://xkcd.com/about) | CC BY-NC-SA 2.5 (https://xkcd.com/license.html) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/xkcd> |
| chessboart | Lichess board themes | Michał Fudalej / ChessboArt (https://chessboart.com) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| Tactics curriculum lessons | Datasets | Chesstle contributors | CC BY-NC-SA 4.0 | Non-commercial, Share-alike | <https://creativecommons.org/licenses/by-nc-sa/4.0/> |

## Lichess piece sets (44)

Bundled from the Lichess lila project (`assets/lichess`), with the
full notice in `assets/lichess/COPYING.md`.

| Set | Author | Licence | Flags | Link |
|---|---|---|---|---|
| alpha | Eric Bentzen | "free for personal non commercial use" (see zip (http://www.enpassant.dk/chess/downl/alpha.zip)) | Non-commercial, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/alpha> |
| anarcandy | caderek (https://github.com/caderek) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/anarcandy> |
| caliente | avi (https://github.com/avi-0/caliente) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/caliente> |
| california | Jerry S. (https://sites.google.com/view/jerrychess/home) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/california> |
| cardinal | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/cardinal> |
| cburnett | Colin M.L. Burnett (https://en.wikipedia.org/wiki/User:Cburnett) | GPLv2+ (https://www.gnu.org/licenses/gpl-2.0.txt) | — | <https://github.com/lichess-org/lila/tree/master/public/piece/cburnett> |
| celtic | Maurizio Monge (https://github.com/maurimo/chess-art) | MIT (https://github.com/maurimo/chess-art/blob/main/LICENSE) | — | <https://github.com/lichess-org/lila/tree/master/public/piece/celtic> |
| chess7 | Style-7 (http://www.styleseven.com/) | "freeware" | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/chess7> |
| chessboart | Michał Fudalej / ChessboArt (https://chessboart.com) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/chessboart> |
| chessnut | Alexis Luengas (https://github.com/LexLuengas) | Apache 2.0 (https://github.com/LexLuengas/chessnut-pieces/blob/master/LICENSE.txt) | — | <https://github.com/lichess-org/lila/tree/master/public/piece/chessnut> |
| companion | David L. Brown | "freeware" (http://www.enpassant.dk/chess/fonteng.htm#GC) | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/companion> |
| cooke | fejfar (https://github.com/fejfar) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/cooke> |
| disguised | danegraphics | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/disguised> |
| dubrovny | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/dubrovny> |
| fantasy | Maurizio Monge (https://github.com/maurimo/chess-art) | MIT (https://github.com/maurimo/chess-art/blob/main/LICENSE) | — | <https://github.com/lichess-org/lila/tree/master/public/piece/fantasy> |
| firi | James Faure (https://github.com/jfaure/Firi-pieceset) | CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/) | — | <https://github.com/lichess-org/lila/tree/master/public/piece/firi> |
| fresca | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/fresca> |
| gioco | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/gioco> |
| governor | the lila authors | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/piece/governor> |
| horsey | cham, michael1241 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/horsey> |
| icpieces | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/icpieces> |
| kiwen-suwi | neverRare (https://github.com/neverRare) | CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/) | — | <https://github.com/lichess-org/lila/tree/master/public/piece/kiwen-suwi> |
| kosal | the lila authors | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/piece/kosal> |
| leipzig | Armando Hernandez Marroquin | "freeware" (http://www.enpassant.dk/chess/fonteng.htm#LEIPZIG) | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/leipzig> |
| letter | usolando (https://lichess.org/@/usolando) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/piece/letter> |
| maestro | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/maestro> |
| merida | Armando Hernandez Marroquin | GPLv2+ (https://www.gnu.org/licenses/gpl-2.0.txt) | — | <https://github.com/lichess-org/lila/tree/master/public/piece/merida> |
| minimal-warmth | blunder_reign (https://lichess.org/@/blunder_reign) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/minimal-warmth> |
| monarchy | slither77 (https://github.com/slither77) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/monarchy> |
| mono | Thibault Duplessis and Colin M.L. Burnett (https://en.wikipedia.org/wiki/User:Cburnett) | GPLv2+ (https://www.gnu.org/licenses/gpl-2.0.txt) | — | <https://github.com/lichess-org/lila/tree/master/public/piece/mono> |
| mpchess | Maxime Chupin (https://github.com/chupinmaxime) | GPL3v3+ (https://www.gnu.org/licenses/quick-guide-gplv3.en.html) | — | <https://github.com/lichess-org/lila/tree/master/public/piece/mpchess> |
| papercut | Nikolay Anzarov (https://nikoichu.itch.io/) | CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/) | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/papercut> |
| pirouetti | pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/piece/pirouetti> |
| pixel | therealqtpi | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/piece/pixel> |
| reillycraig | Reilly Craig (https://instagram.com/fader_) | See Lichess COPYING.md | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/reillycraig> |
| rhosgfx | RhosGFX (https://rhosgfx.itch.io/) | CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/) | — | <https://github.com/lichess-org/lila/tree/master/public/piece/rhosgfx> |
| riohacha | Unknown | See Lichess COPYING.md | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/riohacha> |
| shahi-ivory-brown | Tamer Karatekin | Free for personal and commercial use, but non-derivative non-modify license (Şahî Chess & Shatranj Font License v1.0 – https://github.com/TamerKaratekin/shahi-chess-shatranj-font/blob/main/LICENSE.txt) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/shahi-ivory-brown> |
| shapes | flugsio (https://github.com/flugsio/chess_shapes) | CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/) | Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/shapes> |
| spatial | Maurizio Monge (https://github.com/maurimo/chess-art) | MIT (https://github.com/maurimo/chess-art/blob/main/LICENSE) | — | <https://github.com/lichess-org/lila/tree/master/public/piece/spatial> |
| staunty | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/staunty> |
| tatiana | sadsnake1 | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/tatiana> |
| totoy | Kosal Sen (https://github.com/lichess-org/lila) | CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/) | Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/totoy> |
| xkcd | Randall Munroe (https://xkcd.com/about) | CC BY-NC-SA 2.5 (https://xkcd.com/license.html) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/piece/xkcd> |

## Lichess board themes (27)

Bundled from the Lichess lila project (`assets/lichess`), with the
full notice in `assets/lichess/COPYING.md`.

| Set | Author | Licence | Flags | Link |
|---|---|---|---|---|
| blue | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| blue-marble | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| blue2 | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| blue3 | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| brown | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| canvas2 | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| chessboart | Michał Fudalej / ChessboArt (https://chessboart.com) | CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/) | Non-commercial, Share-alike, Restricted / check terms | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| green | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| green-plastic | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| grey | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| horsey | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| ic | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| leather | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| maple | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| maple2 | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| marble | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| metal | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| ncf-board | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| newspaper | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| olive | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| pink-pyramid | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| purple | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| purple-diag | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| wood | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| wood2 | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| wood3 | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |
| wood4 | the lila authors and pirouetti (https://lichess.org/@/pirouetti) | AGPLv3+ | — | <https://github.com/lichess-org/lila/tree/master/public/images/board/svg> |

## Rust crates (544)

Every third-party crate resolved in `Cargo.lock` (the root
`chess-trainer` package is listed under Application). Authors and
licences are taken from `cargo metadata`; where a crate does not list
authors, its repository is the contact point.

| Crate | Licence | Author | Link |
|---|---|---|---|
| accesskit 0.25.2 | MIT OR Apache-2.0 | The AccessKit contributors | <https://github.com/AccessKit/accesskit> |
| accesskit_atspi_common 0.21.2 | MIT OR Apache-2.0 | The AccessKit contributors | <https://github.com/AccessKit/accesskit> |
| accesskit_consumer 0.39.3 | MIT OR Apache-2.0 | The AccessKit contributors | <https://github.com/AccessKit/accesskit> |
| accesskit_ios 0.3.0 | MIT OR Apache-2.0 | The AccessKit contributors | <https://github.com/AccessKit/accesskit> |
| accesskit_macos 0.27.3 | MIT OR Apache-2.0 | The AccessKit contributors | <https://github.com/AccessKit/accesskit> |
| accesskit_unix 0.24.2 | MIT OR Apache-2.0 | The AccessKit contributors | <https://github.com/AccessKit/accesskit> |
| accesskit_windows 0.35.3 | MIT OR Apache-2.0 | The AccessKit contributors | <https://github.com/AccessKit/accesskit> |
| accesskit_winit 0.34.3 | Apache-2.0 | The AccessKit contributors | <https://github.com/AccessKit/accesskit> |
| adler2 2.0.1 | 0BSD OR MIT OR Apache-2.0 | Jonas Schievink <jonasschievink@gmail.com>, oyvindln <oyvindln@users.noreply.github.com> | <https://github.com/oyvindln/adler2> |
| aes 0.9.4 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/block-ciphers> |
| ahash 0.8.17 | MIT OR Apache-2.0 | Tom Kaitchuck <Tom.Kaitchuck@gmail.com> | <https://github.com/tkaitchuck/ahash> |
| aho-corasick 1.1.5 | Unlicense OR MIT | Andrew Gallant <jamslam@gmail.com> | <https://github.com/BurntSushi/aho-corasick> |
| android-activity 0.6.1 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/rust-mobile/android-activity> |
| android-properties 0.2.2 | MIT | Mikhail Lappo <mikhail.lappo@esrlabs.com> | <https://github.com/miklelappo/android-properties> |
| anyhow 1.0.105 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/anyhow> |
| apple-native-keyring-store 1.0.3 | MIT OR Apache-2.0 | Daniel Brotsky <dev@brotsky.com> | <https://github.com/open-source-cooperative/apple-native-keyring-store.git> |
| arboard 3.7.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/1Password/arboard> |
| arrayref 0.3.9 | BSD-2-Clause | David Roundy <roundyd@physics.oregonstate.edu> | <https://github.com/droundy/arrayref> |
| arrayvec 0.7.9 | MIT OR Apache-2.0 | bluss | <https://github.com/bluss/arrayvec> |
| as-raw-xcb-connection 1.0.1 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/psychon/as-raw-xcb-connection> |
| async-broadcast 0.7.2 | MIT OR Apache-2.0 | Stjepan Glavina <stjepang@gmail.com>, Yoshua Wuyts <yoshuawuyts@gmail.com>, Zeeshan Ali Khan <zeeshanak@gnome.org> | <https://github.com/smol-rs/async-broadcast> |
| async-channel 2.5.0 | Apache-2.0 OR MIT | Stjepan Glavina <stjepang@gmail.com> | <https://github.com/smol-rs/async-channel> |
| async-executor 1.14.1 | Apache-2.0 OR MIT | Stjepan Glavina <stjepang@gmail.com>, John Nunley <dev@notgull.net> | <https://github.com/smol-rs/async-executor> |
| async-io 2.6.0 | Apache-2.0 OR MIT | Stjepan Glavina <stjepang@gmail.com> | <https://github.com/smol-rs/async-io> |
| async-lock 3.5.0 | Apache-2.0 OR MIT | Stjepan Glavina <stjepang@gmail.com> | <https://github.com/smol-rs/async-lock> |
| async-process 2.6.0 | Apache-2.0 OR MIT | Stjepan Glavina <stjepang@gmail.com> | <https://github.com/smol-rs/async-process> |
| async-recursion 1.2.0 | MIT OR Apache-2.0 | Robert Usher <266585+dcchut@users.noreply.github.com> | <https://github.com/dcchut/async-recursion> |
| async-signal 0.2.15 | Apache-2.0 OR MIT | John Nunley <dev@notgull.net> | <https://github.com/smol-rs/async-signal> |
| async-task 4.8.0 | Apache-2.0 OR MIT | Stjepan Glavina <stjepang@gmail.com> | <https://github.com/smol-rs/async-task> |
| async-trait 0.1.92 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/async-trait> |
| atomic-waker 1.1.2 | Apache-2.0 OR MIT | Stjepan Glavina <stjepang@gmail.com>, Contributors to futures-rs | <https://github.com/smol-rs/atomic-waker> |
| atspi 0.29.0 | Apache-2.0 OR MIT | Alberto Tirla <albertotirla@gmail.com>, DataTriny <datatriny@gmail.com>, Luuk van der Duim <luukvanderduim@gmail.com>, Michael Connor Buchan <mikey@blindcomputing.org>, Tait Hoyem <tait@tait.tech> | <https://github.com/odilia-app/atspi> |
| atspi-common 0.13.0 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/odilia-app/atspi> |
| atspi-proxies 0.13.0 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/odilia-app/atspi> |
| autocfg 1.5.2 | Apache-2.0 OR MIT | Josh Stone <cuviper@gmail.com> | <https://github.com/cuviper/autocfg> |
| aws-lc-rs 1.20.0 | ISC AND (Apache-2.0 OR ISC) | AWS-LibCrypto | <https://github.com/aws/aws-lc-rs> |
| aws-lc-sys 0.48.0 | ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0) | AWS-LC | <https://github.com/aws/aws-lc-rs> |
| base64 0.23.1 | MIT OR Apache-2.0 | Marshall Pierce <marshall@mpierce.org> | <https://github.com/marshallpierce/rust-base64> |
| bit-set 0.10.0 | Apache-2.0 OR MIT | Alexis Beingessner <a.beingessner@gmail.com> | <https://github.com/contain-rs/bit-set> |
| bit-vec 0.9.1 | Apache-2.0 OR MIT | Alexis Beingessner <a.beingessner@gmail.com> | <https://github.com/contain-rs/bit-vec> |
| bitflags 1.3.2 | MIT/Apache-2.0 | The Rust Project Developers | <https://github.com/bitflags/bitflags> |
| bitflags 2.13.2 | MIT OR Apache-2.0 | The Rust Project Developers | <https://github.com/bitflags/bitflags> |
| block-buffer 0.12.2 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/utils> |
| block-padding 0.4.2 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/utils> |
| block2 0.5.1 | MIT | Steven Sheldon, Mads Marquart <mads@marquart.dk> | <https://github.com/madsmtm/objc2> |
| block2 0.6.2 | MIT | Mads Marquart <mads@marquart.dk> | <https://github.com/madsmtm/objc2> |
| blocking 1.7.0 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/smol-rs/blocking> |
| btoi 0.5.0 | MIT OR Apache-2.0 | Niklas Fiekas <niklas.fiekas@backscattering.de> | <https://github.com/niklasf/rust-btoi> |
| bumpalo 3.20.4 | MIT OR Apache-2.0 | Nick Fitzgerald <fitzgen@gmail.com> | <https://github.com/fitzgen/bumpalo> |
| bytemuck 1.25.2 | Zlib OR Apache-2.0 OR MIT | Lokathor <zefria@gmail.com> | <https://github.com/Lokathor/bytemuck> |
| bytemuck_derive 1.12.1 | Zlib OR Apache-2.0 OR MIT | Lokathor <zefria@gmail.com> | <https://github.com/Lokathor/bytemuck> |
| byteorder 1.5.1 | Unlicense OR MIT | Andrew Gallant <jamslam@gmail.com> | <https://github.com/BurntSushi/byteorder> |
| byteorder-lite 0.1.0 | Unlicense OR MIT | Authors not listed in crate metadata | <https://github.com/image-rs/byteorder-lite> |
| bytes 1.12.2 | MIT | Carl Lerche <me@carllerche.com>, Sean McArthur <sean@seanmonstar.com> | <https://github.com/tokio-rs/bytes> |
| calloop 0.13.0 | MIT | Elinor Berger <elinor@safaradeg.net> | <https://github.com/Smithay/calloop> |
| calloop 0.14.5 | MIT | Elinor Berger <elinor@safaradeg.net> | <https://github.com/Smithay/calloop> |
| calloop-wayland-source 0.3.0 | MIT | Kirill Chibisov <contact@kchibisov.com> | <https://github.com/smithay/calloop-wayland-source> |
| calloop-wayland-source 0.4.2 | MIT | Kirill Chibisov <contact@kchibisov.com> | <https://github.com/smithay/calloop-wayland-source> |
| cbc 0.2.1 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/block-modes> |
| cc 1.14.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/rust-lang/cc-rs> |
| cfg-if 1.0.5 | MIT OR Apache-2.0 | Alex Crichton <alex@alexcrichton.com> | <https://github.com/rust-lang/cfg-if> |
| cfg_aliases 0.2.2 | MIT | Zicklag <zicklag@katharostech.com> | <https://github.com/katharostech/cfg_aliases> |
| cgl 0.3.2 | MIT / Apache-2.0 | The Servo Project Developers | <https://github.com/servo/cgl-rs> |
| cipher 0.5.2 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/traits> |
| clipboard-win 5.5.0 | BSL-1.0 | Douman <douman@gmx.se> | <https://github.com/DoumanAsh/clipboard-win> |
| cmake 0.1.58 | MIT OR Apache-2.0 | Alex Crichton <alex@alexcrichton.com> | <https://github.com/rust-lang/cmake-rs> |
| cmov 0.5.4 | Apache-2.0 OR MIT | RustCrypto Developers | <https://github.com/RustCrypto/utils> |
| codespan-reporting 0.13.1 | Apache-2.0 | Brendan Zabarauskas <bjzaba@yahoo.com.au> | <https://github.com/brendanzab/codespan> |
| color 0.3.3 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/linebender/color> |
| color_quant 1.1.0 | MIT | nwin <nwin@users.noreply.github.com> | <https://github.com/image-rs/color_quant.git> |
| combine 4.6.10 | MIT | Markus Westerlind <marwes91@gmail.com> | <https://github.com/Marwes/combine> |
| concurrent-queue 2.5.0 | Apache-2.0 OR MIT | Stjepan Glavina <stjepang@gmail.com>, Taiki Endo <te316e89@gmail.com>, John Nunley <dev@notgull.net> | <https://github.com/smol-rs/concurrent-queue> |
| const-oid 0.10.3 | Apache-2.0 OR MIT | RustCrypto Developers | <https://github.com/RustCrypto/formats> |
| constant_time_eq 0.6.2 | CC0-1.0 OR MIT-0 OR Apache-2.0 | Cesar Eduardo Barros <cesarb@cesarb.eti.br> | <https://codeberg.org/cesarb/constant_time_eq> |
| cookie 0.18.4 | MIT OR Apache-2.0 | Sergio Benitez <sb@sergio.bz>, Alex Crichton <alex@alexcrichton.com> | <https://github.com/SergioBenitez/cookie-rs> |
| cookie_store 0.22.1 | MIT OR Apache-2.0 | Patrick Fernie <patrick.fernie@gmail.com> | <https://github.com/pfernie/cookie_store> |
| core-foundation 0.10.1 | MIT OR Apache-2.0 | The Servo Project Developers | <https://github.com/servo/core-foundation-rs> |
| core-foundation 0.9.4 | MIT OR Apache-2.0 | The Servo Project Developers | <https://github.com/servo/core-foundation-rs> |
| core-foundation-sys 0.8.7 | MIT OR Apache-2.0 | The Servo Project Developers | <https://github.com/servo/core-foundation-rs> |
| core-graphics 0.23.2 | MIT OR Apache-2.0 | The Servo Project Developers | <https://github.com/servo/core-foundation-rs> |
| core-graphics-types 0.1.3 | MIT OR Apache-2.0 | The Servo Project Developers | <https://github.com/servo/core-foundation-rs> |
| cpubits 0.1.1 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/utils> |
| cpufeatures 0.3.2 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/utils> |
| crc32fast 1.5.6 | MIT OR Apache-2.0 | Sam Rijs <srijs@airpost.net>, Alex Crichton <alex@alexcrichton.com> | <https://github.com/srijs/rust-crc32fast> |
| crossbeam-utils 0.8.23 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/crossbeam-rs/crossbeam> |
| crunchy 0.2.4 | MIT | Eira Fransham <jackefransham@gmail.com> | <https://github.com/eira-fransham/crunchy> |
| crypto-common 0.2.2 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/traits> |
| ctutils 0.4.9 | Apache-2.0 OR MIT | RustCrypto Developers | <https://github.com/RustCrypto/utils> |
| cursor-icon 1.2.0 | MIT OR Apache-2.0 OR Zlib | Kirill Chibisov <contact@kchibisov.com> | <https://github.com/rust-windowing/cursor-icon> |
| data-url 0.3.2 | MIT OR Apache-2.0 | Simon Sapin <simon.sapin@exyr.org> | <https://github.com/servo/rust-url> |
| deranged 0.5.9 | MIT OR Apache-2.0 | Jacob Pratt <jacob@jhpratt.dev> | <https://github.com/jhpratt/deranged> |
| digest 0.11.3 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/traits> |
| directories 6.0.0 | MIT OR Apache-2.0 | Simon Ochsenreither <simon@ochsenreither.de> | <https://github.com/soc/directories-rs> |
| dirs-sys 0.5.0 | MIT OR Apache-2.0 | Simon Ochsenreither <simon@ochsenreither.de> | <https://github.com/dirs-dev/dirs-sys-rs> |
| dispatch 0.2.0 | MIT | Steven Sheldon | <http://github.com/SSheldon/rust-dispatch> |
| dispatch2 0.3.1 | Zlib OR Apache-2.0 OR MIT | Mads Marquart <mads@marquart.dk>, Mary <mary@mary.zone> | <https://github.com/madsmtm/objc2> |
| displaydoc 0.2.7 | MIT OR Apache-2.0 | Jane Lusby <jlusby@yaah.dev> | <https://github.com/yaahc/displaydoc> |
| dlib 0.5.3 | MIT | Elinor Berger <elinor@safaradeg.net> | <https://github.com/elinorbgr/dlib> |
| document-features 0.2.12 | MIT OR Apache-2.0 | Slint Developers <info@slint.dev> | <https://github.com/slint-ui/document-features> |
| downcast-rs 1.2.1 | MIT/Apache-2.0 | Ashish Myles <marcianx@gmail.com>, Runji Wang <wangrunji0408@163.com> | <https://github.com/marcianx/downcast-rs> |
| dpi 0.1.2 | Apache-2.0 AND MIT | Authors not listed in crate metadata | <https://github.com/rust-windowing/winit> |
| dunce 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 | Kornel <kornel@geekhood.net> | <https://gitlab.com/kornelski/dunce> |
| ecolor 0.38.0 | MIT OR Apache-2.0 | Emil Ernerfeldt <emil.ernerfeldt@gmail.com>, Andreas Reich <reichandreas@gmx.de> | <https://github.com/emilk/egui> |
| eframe 0.38.0 | MIT OR Apache-2.0 | Emil Ernerfeldt <emil.ernerfeldt@gmail.com> | <https://github.com/emilk/egui/tree/main/crates/eframe> |
| egui 0.38.0 | MIT OR Apache-2.0 | Emil Ernerfeldt <emil.ernerfeldt@gmail.com> | <https://github.com/emilk/egui> |
| egui-wgpu 0.38.0 | MIT OR Apache-2.0 | Nils Hasenbanck <nils@hasenbanck.de>, embotech <opensource@embotech.com>, Emil Ernerfeldt <emil.ernerfeldt@gmail.com> | <https://github.com/emilk/egui/tree/main/crates/egui-wgpu> |
| egui-winit 0.38.0 | MIT OR Apache-2.0 | Emil Ernerfeldt <emil.ernerfeldt@gmail.com> | <https://github.com/emilk/egui/tree/main/crates/egui-winit> |
| egui_glow 0.38.0 | MIT OR Apache-2.0 | Emil Ernerfeldt <emil.ernerfeldt@gmail.com> | <https://github.com/emilk/egui/tree/main/crates/egui_glow> |
| egui_system_font_provider 0.38.0 | MIT OR Apache-2.0 | Emil Ernerfeldt <emil.ernerfeldt@gmail.com> | <https://github.com/emilk/egui/tree/main/crates/egui_system_font_provider> |
| either 1.19.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/rayon-rs/either> |
| emath 0.38.0 | MIT OR Apache-2.0 | Emil Ernerfeldt <emil.ernerfeldt@gmail.com> | <https://github.com/emilk/egui/tree/main/crates/emath> |
| endi 1.1.1 | MIT | Zeeshan Ali Khan <zeenix@gmail.com> | <https://github.com/zeenix/endi> |
| enumflags2 0.7.12 | MIT OR Apache-2.0 | maik klein <maikklein@googlemail.com>, Maja Kądziołka <maya@compilercrim.es> | <https://github.com/meithecatte/enumflags2> |
| enumflags2_derive 0.7.12 | MIT OR Apache-2.0 | maik klein <maikklein@googlemail.com>, Maja Kądziołka <maya@compilercrim.es> | <https://github.com/meithecatte/enumflags2> |
| epaint 0.38.0 | MIT OR Apache-2.0 | Emil Ernerfeldt <emil.ernerfeldt@gmail.com> | <https://github.com/emilk/egui/tree/main/crates/epaint> |
| epaint_default_fonts 0.38.0 | (MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0 | Emil Ernerfeldt <emil.ernerfeldt@gmail.com> | <https://github.com/emilk/egui/tree/main/crates/epaint_default_fonts> |
| equivalent 1.0.3 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/indexmap-rs/equivalent> |
| errno 0.3.15 | MIT OR Apache-2.0 | Chris Wong <lambda.fairy@gmail.com>, Dan Gohman <dev@sunfishcode.online> | <https://github.com/lambda-fairy/rust-errno> |
| error-code 3.4.0 | BSL-1.0 | Douman <douman@gmx.se> | <https://github.com/DoumanAsh/error-code> |
| euclid 0.22.14 | MIT OR Apache-2.0 | The Servo Project Developers | <https://github.com/servo/euclid> |
| event-listener 5.4.2 | Apache-2.0 OR MIT | Stjepan Glavina <stjepang@gmail.com>, John Nunley <dev@notgull.net> | <https://github.com/smol-rs/event-listener> |
| event-listener-strategy 0.5.4 | Apache-2.0 OR MIT | John Nunley <dev@notgull.net> | <https://github.com/smol-rs/event-listener-strategy> |
| fallible-iterator 0.3.0 | MIT/Apache-2.0 | Steven Fackler <sfackler@gmail.com> | <https://github.com/sfackler/rust-fallible-iterator> |
| fallible-streaming-iterator 0.1.9 | MIT/Apache-2.0 | Steven Fackler <sfackler@gmail.com> | <https://github.com/sfackler/fallible-streaming-iterator> |
| fastrand 2.5.0 | Apache-2.0 OR MIT | Stjepan Glavina <stjepang@gmail.com> | <https://github.com/smol-rs/fastrand> |
| fax 0.2.7 | MIT | Sebastian K <s3bk@protonmail.com> | <https://github.com/pdf-rs/fax> |
| fdeflate 0.3.7 | MIT OR Apache-2.0 | The image-rs Developers | <https://github.com/image-rs/fdeflate> |
| fearless_simd 1.3.0 | Apache-2.0 OR MIT | Raph Levien <raph.levien@gmail.com> | <https://github.com/linebender/fearless_simd> |
| fearless_simd_macros 0.1.0 | Apache-2.0 OR MIT | Sergey "Shnatsel" Davidoff <shnatsel@gmail.com> | <https://github.com/linebender/fearless_simd> |
| filtra 0.1.1 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/LaurenzV/filtra> |
| filtra_core 0.1.1 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/LaurenzV/filtra> |
| filtra_kernels 0.1.1 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/LaurenzV/filtra> |
| filtra_types 0.1.1 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/LaurenzV/filtra> |
| find-msvc-tools 0.1.18 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/rust-lang/cc-rs> |
| fixedbitset 0.5.9 | MIT OR Apache-2.0 | bluss | <https://github.com/petgraph/fixedbitset> |
| flate2 1.1.11 | MIT OR Apache-2.0 | Alex Crichton <alex@alexcrichton.com>, Josh Triplett <josh@joshtriplett.org> | <https://github.com/rust-lang/flate2-rs> |
| float-cmp 0.9.0 | MIT | Mike Dilger <mike@mikedilger.com> | <https://github.com/mikedilger/float-cmp> |
| foldhash 0.1.5 | Zlib | Orson Peters <orsonpeters@gmail.com> | <https://github.com/orlp/foldhash> |
| foldhash 0.2.0 | Zlib | Orson Peters <orsonpeters@gmail.com> | <https://github.com/orlp/foldhash> |
| font-types 0.12.7 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/googlefonts/fontations> |
| fontconfig-parser 0.5.9 | MIT | Authors not listed in crate metadata | <https://github.com/Riey/fontconfig-parser> |
| fontdb 0.24.0 | MIT | Yevhenii Reizner <razrfalcon@gmail.com> | <https://github.com/RazrFalcon/fontdb> |
| fontique 0.13.0 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/linebender/parley> |
| foreign-types 0.5.0 | MIT/Apache-2.0 | Steven Fackler <sfackler@gmail.com> | <https://github.com/sfackler/foreign-types> |
| foreign-types-macros 0.2.4 | MIT/Apache-2.0 | Steven Fackler <sfackler@gmail.com> | <https://github.com/sfackler/foreign-types> |
| foreign-types-shared 0.3.1 | MIT/Apache-2.0 | Steven Fackler <sfackler@gmail.com> | <https://github.com/sfackler/foreign-types> |
| form_urlencoded 1.2.3 | MIT OR Apache-2.0 | The rust-url developers | <https://github.com/servo/rust-url> |
| futures-core 0.3.34 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/rust-lang/futures-rs> |
| futures-io 0.3.34 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/rust-lang/futures-rs> |
| futures-lite 2.7.0 | Apache-2.0 OR MIT | Stjepan Glavina <stjepang@gmail.com>, Contributors to futures-rs | <https://github.com/smol-rs/futures-lite> |
| futures-macro 0.3.34 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/rust-lang/futures-rs> |
| futures-task 0.3.34 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/rust-lang/futures-rs> |
| futures-util 0.3.34 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/rust-lang/futures-rs> |
| gethostname 1.1.0 | Apache-2.0 | Sebastian Wiesner <sebastian@swsnr.de> | <https://codeberg.org/swsnr/gethostname.rs.git> |
| getrandom 0.2.17 | MIT OR Apache-2.0 | The Rand Project Developers | <https://github.com/rust-random/getrandom> |
| getrandom 0.4.4 | MIT OR Apache-2.0 | The Rand Project Developers | <https://github.com/rust-random/getrandom> |
| gif 0.14.2 | MIT OR Apache-2.0 | The image-rs Developers | <https://github.com/image-rs/image-gif> |
| gl_generator 0.14.0 | Apache-2.0 | Brendan Zabarauskas <bjzaba@yahoo.com.au>, Corey Richardson, Arseny Kapoulkine | <https://github.com/brendanzab/gl-rs/> |
| glifo 0.5.0 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/linebender/vello> |
| glow 0.17.0 | MIT OR Apache-2.0 OR Zlib | Joshua Groves <josh@joshgroves.com>, Dzmitry Malyshau <kvarkus@gmail.com> | <https://github.com/grovesNL/glow> |
| glutin 0.32.3 | Apache-2.0 | Kirill Chibisov <contact@kchibisov.com> | <https://github.com/rust-windowing/glutin> |
| glutin-winit 0.5.0 | MIT | Kirill Chibisov <contact@kchibisov.com> | <https://github.com/rust-windowing/glutin> |
| glutin_egl_sys 0.7.1 | Apache-2.0 | Kirill Chibisov <contact@kchibisov.com> | <https://github.com/rust-windowing/glutin> |
| glutin_glx_sys 0.6.1 | Apache-2.0 | Kirill Chibisov <contact@kchibisov.com> | <https://github.com/rust-windowing/glutin> |
| glutin_wgl_sys 0.6.1 | Apache-2.0 | Kirill Chibisov <contact@kchibisov.com> | <https://github.com/rust-windowing/glutin> |
| guillotiere 0.7.0 | MIT/Apache-2.0 | Nicolas Silva <nical@fastmail.com> | <https://github.com/nical/guillotiere> |
| half 2.7.1 | MIT OR Apache-2.0 | Kathryn Long <squeeself@gmail.com> | <https://github.com/VoidStarKat/half-rs> |
| harfrust 0.15.0 | MIT | Authors not listed in crate metadata | <https://github.com/harfbuzz/harfrust> |
| harfrust 0.16.2 | MIT | Authors not listed in crate metadata | <https://github.com/harfbuzz/harfrust> |
| hashbrown 0.15.5 | MIT OR Apache-2.0 | Amanieu d'Antras <amanieu@gmail.com> | <https://github.com/rust-lang/hashbrown> |
| hashbrown 0.17.2 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/rust-lang/hashbrown> |
| hashlink 0.12.3 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/djc/hashlink> |
| hermit-abi 0.5.3 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/hermit-os/hermit-rs> |
| hex 0.4.3 | MIT OR Apache-2.0 | KokaKiwi <kokakiwi@kokakiwi.net> | <https://github.com/KokaKiwi/rust-hex> |
| hkdf 0.13.0 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/KDFs/> |
| hmac 0.13.0 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/MACs> |
| http 1.6.0 | MIT OR Apache-2.0 | Alex Crichton <alex@alexcrichton.com>, Carl Lerche <me@carllerche.com>, Sean McArthur <sean@seanmonstar.com> | <https://github.com/hyperium/http> |
| httparse 1.10.1 | MIT OR Apache-2.0 | Sean McArthur <sean@seanmonstar.com> | <https://github.com/seanmonstar/httparse> |
| hybrid-array 0.4.16 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/hybrid-array> |
| icu_collections 2.4.0 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| icu_locale_core 2.4.0 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| icu_normalizer 2.4.0 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| icu_normalizer_data 2.4.0 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| icu_properties 2.4.0 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| icu_properties_data 2.4.0 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| icu_provider 2.4.0 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| idna 1.1.0 | MIT OR Apache-2.0 | The rust-url developers | <https://github.com/servo/rust-url/> |
| idna_adapter 1.2.2 | Apache-2.0 OR MIT | The rust-url developers | <https://github.com/hsivonen/idna_adapter> |
| image 0.25.10 | MIT OR Apache-2.0 | The image-rs Developers | <https://github.com/image-rs/image> |
| image-webp 0.2.5 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/image-rs/image-webp> |
| imagesize 0.15.0 | MIT | Maid Dog <maiddogsrl@gmail.com> | <https://github.com/Roughsketch/imagesize> |
| indexmap 2.15.0 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/indexmap-rs/indexmap> |
| inout 0.2.6 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/utils> |
| itertools 0.15.0 | MIT OR Apache-2.0 | bluss | <https://github.com/rust-itertools/itertools> |
| itoa 1.0.19 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/itoa> |
| jni 0.22.4 | MIT OR Apache-2.0 | jni team | <https://github.com/jni-rs/jni-rs> |
| jni-macros 0.22.4 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/jni-rs/jni-rs> |
| jni-sys 0.3.1 | MIT OR Apache-2.0 | Steven Fackler <sfackler@gmail.com> | <https://github.com/jni-rs/jni-sys> |
| jni-sys 0.4.1 | MIT OR Apache-2.0 | Steven Fackler <sfackler@gmail.com>, Robert Bragg <robert@sixbynine.org> | <https://github.com/jni-rs/jni-sys> |
| jni-sys-macros 0.4.1 | MIT OR Apache-2.0 | Robert Bragg <robert@sixbynine.org> | <https://github.com/jni-rs/jni-sys> |
| jobserver 0.1.35 | MIT OR Apache-2.0 | Alex Crichton <alex@alexcrichton.com> | <https://github.com/rust-lang/jobserver-rs> |
| js-sys 0.3.107 | MIT OR Apache-2.0 | The wasm-bindgen Developers | <https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/js-sys> |
| keyring 4.2.0 | MIT OR Apache-2.0 | Daniel Brotsky <dev@brotsky.com> | <https://github.com/open-source-cooperative/keyring-rs> |
| keyring-core 1.1.0 | MIT OR Apache-2.0 | Daniel Brotsky <dev@brotsky.com> | <https://github.com/open-source-cooperative/keyring-core.git> |
| khronos_api 3.1.0 | Apache-2.0 | Brendan Zabarauskas <bjzaba@yahoo.com.au>, Corey Richardson, Arseny Kapoulkine, Pierre Krieger <pierre.krieger1708@gmail.com> | <https://github.com/brendanzab/gl-rs/> |
| kurbo 0.13.1 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/linebender/kurbo> |
| lazy_static 1.5.1 | MIT OR Apache-2.0 | Marvin Löbel <loebel.marvin@gmail.com> | <https://github.com/rust-lang-nursery/lazy-static.rs> |
| libc 0.2.191 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/rust-lang/libc> |
| libloading 0.8.9 | ISC | Simonas Kazlauskas <libloading@kazlauskas.me> | <https://github.com/nagisa/rust_libloading/> |
| libm 0.2.16 | MIT | Alex Crichton <alex@alexcrichton.com>, Amanieu d'Antras <amanieu@gmail.com>, Jorge Aparicio <japaricious@gmail.com>, Trevor Gross <tg@trevorgross.com> | <https://github.com/rust-lang/compiler-builtins> |
| libredox 0.1.25 | MIT | 4lDO2 <4lDO2@protonmail.com> | <https://gitlab.redox-os.org/redox-os/libredox.git> |
| libsqlite3-sys 0.41.0 | MIT | The rusqlite developers | <https://github.com/rusqlite/rusqlite> |
| linebender_resource_handle 0.1.1 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/linebender/raw_resource_handle> |
| linux-raw-sys 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Dan Gohman <dev@sunfishcode.online> | <https://github.com/sunfishcode/linux-raw-sys> |
| linux-raw-sys 0.4.15 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Dan Gohman <dev@sunfishcode.online> | <https://github.com/sunfishcode/linux-raw-sys> |
| litemap 0.8.3 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| litrs 1.1.0 | MIT OR Apache-2.0 | Lukas Kalbertodt <lukas.kalbertodt@gmail.com> | <https://github.com/LukasKalbertodt/litrs> |
| lock_api 0.4.14 | MIT OR Apache-2.0 | Amanieu d'Antras <amanieu@gmail.com> | <https://github.com/Amanieu/parking_lot> |
| log 0.4.35 | MIT OR Apache-2.0 | The Rust Project Developers | <https://github.com/rust-lang/log> |
| matchers 0.2.0 | MIT | Eliza Weisman <eliza@buoyant.io> | <https://github.com/hawkw/matchers> |
| memchr 2.8.4 | Unlicense OR MIT | Andrew Gallant <jamslam@gmail.com>, bluss | <https://github.com/BurntSushi/memchr> |
| memmap2 0.9.12 | MIT OR Apache-2.0 | Dan Burkert <dan@danburkert.com>, Yevhenii Reizner <razrfalcon@gmail.com>, The Contributors | <https://github.com/RazrFalcon/memmap2-rs> |
| memoffset 0.9.1 | MIT | Gilad Naaman <gilad.naaman@gmail.com> | <https://github.com/Gilnaa/memoffset> |
| miniz_oxide 0.8.9 | MIT OR Zlib OR Apache-2.0 | Frommi <daniil.liferenko@gmail.com>, oyvindln <oyvindln@users.noreply.github.com>, Rich Geldreich richgel99@gmail.com | <https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide> |
| miniz_oxide 0.9.1 | MIT OR Zlib OR Apache-2.0 | Frommi <daniil.liferenko@gmail.com>, oyvindln <oyvindln@users.noreply.github.com>, Rich Geldreich richgel99@gmail.com | <https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide> |
| moxcms 0.8.2 | BSD-3-Clause OR Apache-2.0 | Radzivon Bartoshyk | <https://github.com/awxkee/moxcms.git> |
| naga 30.0.2 | MIT OR Apache-2.0 | gfx-rs developers | <https://github.com/gfx-rs/wgpu> |
| naga-types 30.0.2 | MIT OR Apache-2.0 | gfx-rs developers | <https://github.com/gfx-rs/wgpu> |
| ndk 0.9.0 | MIT OR Apache-2.0 | The Rust Mobile contributors | <https://github.com/rust-mobile/ndk> |
| ndk-context 0.1.1 | MIT OR Apache-2.0 | The Rust Windowing contributors | <https://github.com/rust-windowing/android-ndk-rs> |
| ndk-sys 0.6.0+11769913 | MIT OR Apache-2.0 | The Rust Windowing contributors | <https://github.com/rust-mobile/ndk> |
| nix 0.32.0 | MIT | Authors not listed in crate metadata | <https://github.com/nix-rust/nix> |
| nohash-hasher 0.2.0 | Apache-2.0 OR MIT | Parity Technologies <admin@parity.io> | <https://github.com/paritytech/nohash-hasher> |
| nom 8.0.0 | MIT | contact@geoffroycouprie.com | <https://github.com/rust-bakery/nom> |
| ntapi 0.4.3 | Apache-2.0 OR MIT | MSxDOS <melcodos@gmail.com> | <https://github.com/MSxDOS/ntapi> |
| nu-ansi-term 0.50.3 | MIT | ogham@bsago.me, Ryan Scheel (Havvy) <ryan.havvy@gmail.com>, Josh Triplett <josh@joshtriplett.org>, The Nushell Project Developers | <https://github.com/nushell/nu-ansi-term> |
| num 0.4.3 | MIT OR Apache-2.0 | The Rust Project Developers | <https://github.com/rust-num/num> |
| num-bigint 0.4.8 | MIT OR Apache-2.0 | The Rust Project Developers | <https://github.com/rust-num/num-bigint> |
| num-complex 0.4.6 | MIT OR Apache-2.0 | The Rust Project Developers | <https://github.com/rust-num/num-complex> |
| num-conv 0.2.2 | MIT OR Apache-2.0 | Jacob Pratt <jacob@jhpratt.dev> | <https://github.com/jhpratt/num-conv> |
| num-integer 0.1.47 | MIT OR Apache-2.0 | The Rust Project Developers | <https://github.com/rust-num/num-integer> |
| num-iter 0.1.46 | MIT OR Apache-2.0 | The Rust Project Developers | <https://github.com/rust-num/num-iter> |
| num-rational 0.4.2 | MIT OR Apache-2.0 | The Rust Project Developers | <https://github.com/rust-num/num-rational> |
| num-traits 0.2.19 | MIT OR Apache-2.0 | The Rust Project Developers | <https://github.com/rust-num/num-traits> |
| num_enum 0.7.6 | BSD-3-Clause OR MIT OR Apache-2.0 | Daniel Wagner-Hall <dawagner@gmail.com>, Daniel Henry-Mantilla <daniel.henry.mantilla@gmail.com>, Vincent Esche <regexident@gmail.com> | <https://github.com/illicitonion/num_enum> |
| num_enum_derive 0.7.6 | BSD-3-Clause OR MIT OR Apache-2.0 | Daniel Wagner-Hall <dawagner@gmail.com>, Daniel Henry-Mantilla <daniel.henry.mantilla@gmail.com>, Vincent Esche <regexident@gmail.com> | <https://github.com/illicitonion/num_enum> |
| objc-sys 0.3.5 | MIT | Mads Marquart <mads@marquart.dk> | <https://github.com/madsmtm/objc2> |
| objc2 0.5.3 | MIT | Steven Sheldon, Mads Marquart <mads@marquart.dk> | <https://github.com/madsmtm/objc2> |
| objc2 0.6.5 | MIT | Mads Marquart <mads@marquart.dk> | <https://github.com/madsmtm/objc2> |
| objc2-app-kit 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-app-kit 0.3.2 | Zlib OR Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-cloud-kit 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-contacts 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-core-data 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-core-foundation 0.3.2 | Zlib OR Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-core-graphics 0.3.2 | Zlib OR Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-core-image 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-core-location 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-core-text 0.3.2 | Zlib OR Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-encode 4.1.0 | MIT | Mads Marquart <mads@marquart.dk> | <https://github.com/madsmtm/objc2> |
| objc2-foundation 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-foundation 0.3.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-io-kit 0.3.2 | Zlib OR Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-io-surface 0.3.2 | Zlib OR Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-link-presentation 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-metal 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-open-directory 0.3.2 | Zlib OR Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-quartz-core 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-symbols 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-ui-kit 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-ui-kit 0.3.2 | Zlib OR Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-uniform-type-identifiers 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-uniform-type-identifiers 0.3.2 | Zlib OR Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| objc2-user-notifications 0.2.2 | MIT | Authors not listed in crate metadata | <https://github.com/madsmtm/objc2> |
| once_cell 1.21.4 | MIT OR Apache-2.0 | Aleksey Kladov <aleksey.kladov@gmail.com> | <https://github.com/matklad/once_cell> |
| option-ext 0.2.0 | MPL-2.0 | Simon Ochsenreither <simon@ochsenreither.de> | <https://github.com/soc/option-ext.git> |
| orbclient 0.3.55 | MIT | Jeremy Soller <jackpot51@gmail.com> | <https://gitlab.redox-os.org/redox-os/orbclient> |
| ordered-stream 0.2.0 | MIT OR Apache-2.0 | Daniel De Graaf <code@danieldg.net>, Zeeshan Ali Khan <zeeshanak@gnome.org> | <https://github.com/danieldg/ordered-stream> |
| os_pipe 1.2.4 | MIT | Jack O'Connor | <https://github.com/oconnor663/os_pipe.rs> |
| parking 2.2.1 | Apache-2.0 OR MIT | Stjepan Glavina <stjepang@gmail.com>, The Rust Project Developers | <https://github.com/smol-rs/parking> |
| parking_lot 0.12.5 | MIT OR Apache-2.0 | Amanieu d'Antras <amanieu@gmail.com> | <https://github.com/Amanieu/parking_lot> |
| parking_lot_core 0.9.12 | MIT OR Apache-2.0 | Amanieu d'Antras <amanieu@gmail.com> | <https://github.com/Amanieu/parking_lot> |
| parlance 0.1.2 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/linebender/parley> |
| peniko 0.6.1 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/linebender/peniko> |
| percent-encoding 2.3.2 | MIT OR Apache-2.0 | The rust-url developers | <https://github.com/servo/rust-url/> |
| petgraph 0.8.3 | MIT OR Apache-2.0 | bluss, mitchmindtree | <https://github.com/petgraph/petgraph> |
| pgn-reader 0.29.2 | GPL-3.0-or-later | Authors not listed in crate metadata | <https://github.com/niklasf/shakmaty> |
| phf 0.14.0 | MIT | Steven Fackler <sfackler@gmail.com> | <https://github.com/rust-phf/rust-phf> |
| phf_generator 0.14.0 | MIT | Steven Fackler <sfackler@gmail.com> | <https://github.com/rust-phf/rust-phf> |
| phf_macros 0.14.0 | MIT | Steven Fackler <sfackler@gmail.com> | <https://github.com/rust-phf/rust-phf> |
| phf_shared 0.14.0 | MIT | Steven Fackler <sfackler@gmail.com> | <https://github.com/rust-phf/rust-phf> |
| pico-args 0.5.0 | MIT | Yevhenii Reizner <razrfalcon@gmail.com> | <https://github.com/RazrFalcon/pico-args> |
| pin-project 1.2.0 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/taiki-e/pin-project> |
| pin-project-internal 1.2.0 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/taiki-e/pin-project> |
| pin-project-lite 0.2.19 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/taiki-e/pin-project-lite> |
| piper 0.2.5 | MIT OR Apache-2.0 | Stjepan Glavina <stjepang@gmail.com>, John Nunley <dev@notgull.net> | <https://github.com/smol-rs/piper> |
| pkg-config 0.3.34 | MIT OR Apache-2.0 | Alex Crichton <alex@alexcrichton.com> | <https://github.com/rust-lang/pkg-config-rs> |
| plain 0.2.3 | MIT/Apache-2.0 | jzr | <https://github.com/randomites/plain> |
| png 0.18.1 | MIT OR Apache-2.0 | The image-rs Developers | <https://github.com/image-rs/image-png> |
| poll-promise 0.3.0 | MIT OR Apache-2.0 | Embark <opensource@embark-studios.com> | <https://github.com/EmbarkStudios/poll-promise> |
| polling 3.12.0 | Apache-2.0 OR MIT | Stjepan Glavina <stjepang@gmail.com>, John Nunley <dev@notgull.net> | <https://github.com/smol-rs/polling> |
| pollster 1.0.3 | MIT OR Apache-2.0 | Joshua Barretto <joshua@jsbarretto.com> | <https://github.com/zesterer/pollster> |
| polycool 0.4.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/linebender/kurbo> |
| portable-atomic 1.15.0 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/taiki-e/portable-atomic> |
| portable-atomic-util 0.2.8 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/taiki-e/portable-atomic-util> |
| potential_utf 0.1.6 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| powerfmt 0.2.1 | MIT OR Apache-2.0 | Jacob Pratt <jacob@jhpratt.dev> | <https://github.com/jhpratt/powerfmt> |
| proc-macro-crate 3.5.0 | MIT OR Apache-2.0 | Bastian Köcher <git@kchr.de> | <https://github.com/bkchr/proc-macro-crate> |
| proc-macro2 1.0.107 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com>, Alex Crichton <alex@alexcrichton.com> | <https://github.com/dtolnay/proc-macro2> |
| profiling 1.0.18 | MIT OR Apache-2.0 | Philip Degarmo <aclysma@gmail.com> | <https://github.com/aclysma/profiling> |
| profiling-procmacros 1.0.18 | MIT OR Apache-2.0 | Philip Degarmo <aclysma@gmail.com> | <https://github.com/aclysma/profiling> |
| pxfm 0.2.2 | BSD-3-Clause OR Apache-2.0 | Radzivon Bartoshyk | <https://github.com/awxkee/pxfm> |
| quick-error 2.0.1 | MIT/Apache-2.0 | Paul Colomiets <paul@colomiets.name>, Colin Kiegel <kiegel@gmx.de> | <http://github.com/tailhook/quick-error> |
| quick-xml 0.41.0 | MIT | Authors not listed in crate metadata | <https://github.com/tafia/quick-xml> |
| quote 1.0.47 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/quote> |
| r-efi 7.2.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | Authors not listed in crate metadata | <https://github.com/r-efi/r-efi> |
| raw-window-handle 0.6.2 | MIT OR Apache-2.0 OR Zlib | Osspial <osspial@gmail.com> | <https://github.com/rust-windowing/raw-window-handle> |
| read-fonts 0.46.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/googlefonts/fontations> |
| read-fonts 0.47.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/googlefonts/fontations> |
| redox_syscall 0.4.1 | MIT | Jeremy Soller <jackpot51@gmail.com> | <https://gitlab.redox-os.org/redox-os/syscall> |
| redox_syscall 0.5.18 | MIT | Jeremy Soller <jackpot51@gmail.com> | <https://gitlab.redox-os.org/redox-os/syscall> |
| redox_syscall 0.9.5 | MIT | Jeremy Soller <jackpot51@gmail.com> | <https://gitlab.redox-os.org/redox-os/kernel> |
| redox_users 0.5.3 | MIT | Jose Narvaez <goyox86@gmail.com>, Wesley Hershberger <mggmugginsmc@gmail.com> | <https://gitlab.redox-os.org/redox-os/users> |
| regex 1.13.2 | MIT OR Apache-2.0 | The Rust Project Developers, Andrew Gallant <jamslam@gmail.com> | <https://github.com/rust-lang/regex> |
| regex-automata 0.4.19 | MIT OR Apache-2.0 | The Rust Project Developers, Andrew Gallant <jamslam@gmail.com> | <https://github.com/rust-lang/regex> |
| regex-syntax 0.8.12 | MIT OR Apache-2.0 | The Rust Project Developers, Andrew Gallant <jamslam@gmail.com> | <https://github.com/rust-lang/regex> |
| renderdoc-sys 1.1.0 | MIT OR Apache-2.0 | Eyal Kalderon <ebkalderon@gmail.com> | <https://github.com/ebkalderon/renderdoc-rs> |
| resvg 0.51.0 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/linebender/resvg> |
| rfd 0.18.0 | MIT | Poly <marynczak.bartlomiej@gmail.com> | <https://github.com/PolyMeilex/rfd> |
| rgb 0.8.53 | MIT | Kornel Lesiński <kornel@geekhood.net>, James Forster <james.forsterer@gmail.com> | <https://github.com/kornelski/rust-rgb> |
| ring 0.17.14 | Apache-2.0 AND ISC | Authors not listed in crate metadata | <https://github.com/briansmith/ring> |
| roxmltree 0.21.3 | MIT OR Apache-2.0 | Yevhenii Reizner <razrfalcon@gmail.com> | <https://github.com/RazrFalcon/roxmltree> |
| rsqlite-vfs 0.2.0 | MIT | Authors not listed in crate metadata | <https://github.com/Spxg/sqlite-wasm-rs> |
| rusqlite 0.44.0 | MIT | The rusqlite developers | <https://github.com/rusqlite/rusqlite> |
| rustc-hash 1.1.0 | Apache-2.0/MIT | The Rust Project Developers | <https://github.com/rust-lang-nursery/rustc-hash> |
| rustc-hash 2.1.4 | Apache-2.0 OR MIT | The Rust Project Developers | <https://github.com/rust-lang/rustc-hash> |
| rustc_version 0.4.1 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/djc/rustc-version-rs> |
| rustix 0.38.44 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Dan Gohman <dev@sunfishcode.online>, Jakub Konka <kubkon@jakubkonka.com> | <https://github.com/bytecodealliance/rustix> |
| rustix 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Dan Gohman <dev@sunfishcode.online>, Jakub Konka <kubkon@jakubkonka.com> | <https://github.com/bytecodealliance/rustix> |
| rustls 0.23.49 | Apache-2.0 OR ISC OR MIT | Authors not listed in crate metadata | <https://github.com/rustls/rustls> |
| rustls-pki-types 1.16.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/rustls/pki-types> |
| rustls-webpki 0.103.17 | ISC | Authors not listed in crate metadata | <https://github.com/rustls/webpki> |
| rustversion 1.0.23 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/rustversion> |
| same-file 1.0.6 | Unlicense/MIT | Andrew Gallant <jamslam@gmail.com> | <https://github.com/BurntSushi/same-file> |
| scoped-tls 1.0.1 | MIT/Apache-2.0 | Alex Crichton <alex@alexcrichton.com> | <https://github.com/alexcrichton/scoped-tls> |
| scopeguard 1.2.0 | MIT OR Apache-2.0 | bluss | <https://github.com/bluss/scopeguard> |
| secret-service 5.2.0 | MIT OR Apache-2.0 | Walther Chen <walther.chen@gmail.com> | <https://github.com/hwchen/secret-service-rs.git> |
| security-framework 3.7.0 | MIT OR Apache-2.0 | Steven Fackler <sfackler@gmail.com>, Kornel <kornel@geekhood.net> | <https://github.com/kornelski/rust-security-framework> |
| security-framework-sys 2.17.0 | MIT OR Apache-2.0 | Steven Fackler <sfackler@gmail.com>, Kornel <kornel@geekhood.net> | <https://github.com/kornelski/rust-security-framework> |
| self_cell 1.3.0 | Apache-2.0 OR GPL-2.0-only | Lukas Bergdoll <lukas.bergdoll@gmail.com> | <https://github.com/Voultapher/self_cell> |
| semver 1.0.28 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/semver> |
| send_wrapper 0.6.0 | MIT/Apache-2.0 | Thomas Keh | <https://github.com/thk1/send_wrapper> |
| serde 1.0.230 | MIT OR Apache-2.0 | Erick Tryzelaar <erick.tryzelaar@gmail.com>, David Tolnay <dtolnay@gmail.com> | <https://github.com/serde-rs/serde> |
| serde_core 1.0.230 | MIT OR Apache-2.0 | Erick Tryzelaar <erick.tryzelaar@gmail.com>, David Tolnay <dtolnay@gmail.com> | <https://github.com/serde-rs/serde> |
| serde_derive 1.0.230 | MIT OR Apache-2.0 | Erick Tryzelaar <erick.tryzelaar@gmail.com>, David Tolnay <dtolnay@gmail.com> | <https://github.com/serde-rs/serde> |
| serde_json 1.0.157 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/serde-rs/json> |
| serde_repr 0.1.21 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/serde-repr> |
| serde_spanned 1.1.3 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/toml-rs/toml> |
| sha2 0.11.3 | MIT OR Apache-2.0 | RustCrypto Developers | <https://github.com/RustCrypto/hashes> |
| shakmaty 0.30.3 | GPL-3.0-or-later | Authors not listed in crate metadata | <https://github.com/niklasf/shakmaty> |
| shakmaty-syzygy 0.28.1 | GPL-3.0-or-later | Authors not listed in crate metadata | <https://github.com/niklasf/shakmaty> |
| sharded-slab 0.1.7 | MIT | Eliza Weisman <eliza@buoyant.io> | <https://github.com/hawkw/sharded-slab> |
| shlex 2.0.1 | MIT OR Apache-2.0 | comex <comexk@gmail.com>, Fenhl <fenhl@fenhl.net>, Adrian Taylor <adetaylor@chromium.org>, Alex Touchet <alextouchet@outlook.com>, Daniel Parks <dp+git@oxidized.org>, Garrett Berg <googberg@gmail.com> | <https://github.com/comex/rust-shlex> |
| signal-hook-registry 1.4.9 | MIT OR Apache-2.0 | Michal 'vorner' Vaner <vorner@vorner.cz>, Masaki Hara <ackie.h.gmai@gmail.com> | <https://github.com/vorner/signal-hook> |
| simd-adler32 0.3.10 | MIT | Marvin Countryman <me@maar.vin> | <https://github.com/mcountryman/simd-adler32> |
| simd_cesu8 1.2.1 | Apache-2.0 OR MIT | Sean C. Roach <me@seancroach.dev> | <https://github.com/seancroach/simd_cesu8> |
| simdutf8 0.1.5 | MIT OR Apache-2.0 | Hans Kratz <hans@appfour.com> | <https://github.com/rusticstuff/simdutf8> |
| simplecss 0.2.2 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/linebender/simplecss> |
| siphasher 1.0.5 | MIT OR Apache-2.0 | Frank Denis <github@pureftpd.org> | <https://github.com/jedisct1/rust-siphash> |
| skrifa 0.49.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/googlefonts/fontations> |
| skrifa 0.50.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/googlefonts/fontations> |
| slab 0.4.12 | MIT | Carl Lerche <me@carllerche.com> | <https://github.com/tokio-rs/slab> |
| slotmap 1.1.1 | Zlib | Orson Peters <orsonpeters@gmail.com> | <https://github.com/orlp/slotmap> |
| smallvec 1.16.6 | MIT OR Apache-2.0 | The Servo Project Developers | <https://github.com/smallvec/smallvec> |
| smithay-client-toolkit 0.19.2 | MIT | Elinor Berger <elinor@safaradeg.net>, i509VCB <mail@i509.me>, Ashley Wulber <ashley@system76.com> | <https://github.com/smithay/client-toolkit> |
| smithay-client-toolkit 0.20.0 | MIT | Elinor Berger <elinor@safaradeg.net>, i509VCB <mail@i509.me>, Ashley Wulber <ashley@system76.com> | <https://github.com/smithay/client-toolkit> |
| smithay-clipboard 0.7.3 | MIT | Kirill Chibisov <contact@kchibisov.com>, Elinor Berger <elinor@safaradeg.net> | <https://github.com/smithay/smithay-clipboard> |
| smol_str 0.2.2 | MIT OR Apache-2.0 | Aleksey Kladov <aleksey.kladov@gmail.com> | <https://github.com/rust-analyzer/smol_str> |
| sqlite-wasm-rs 0.7.0 | MIT | Spxg <noz@live.com> | <https://github.com/Spxg/sqlite-wasm-rs> |
| stable_deref_trait 1.2.1 | MIT OR Apache-2.0 | Robert Grosse <n210241048576@gmail.com> | <https://github.com/storyyeller/stable_deref_trait> |
| static_assertions 1.1.0 | MIT OR Apache-2.0 | Nikolai Vazquez | <https://github.com/nvzqz/static-assertions-rs> |
| strict-num 0.1.1 | MIT | Yevhenii Reizner <razrfalcon@gmail.com> | <https://github.com/RazrFalcon/strict-num> |
| subtle 2.6.1 | BSD-3-Clause | Isis Lovecruft <isis@patternsinthevoid.net>, Henry de Valence <hdevalence@hdevalence.ca> | <https://github.com/dalek-cryptography/subtle> |
| svgtypes 0.16.2 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/linebender/svgtypes> |
| syn 2.0.119 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/syn> |
| syn 3.0.10 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/syn> |
| synstructure 0.14.0 | MIT | Nika Layzell <nika@thelayzells.com> | <https://github.com/mystor/synstructure> |
| sys-locale 0.3.2 | MIT OR Apache-2.0 | 1Password | <https://github.com/1Password/sys-locale> |
| sysinfo 0.40.5 | MIT | Guillaume Gomez <guillaume1.gomez@gmail.com> | <https://github.com/GuillaumeGomez/sysinfo> |
| tempfile 3.27.0 | MIT OR Apache-2.0 | Steven Allen <steven@stebalien.com>, The Rust Project Developers, Ashley Mannix <ashleymannix@live.com.au>, Jason White <me@jasonwhite.io> | <https://github.com/Stebalien/tempfile> |
| thiserror 1.0.69 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/thiserror> |
| thiserror 2.0.21 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/thiserror> |
| thiserror-impl 1.0.69 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/thiserror> |
| thiserror-impl 2.0.21 | MIT OR Apache-2.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/thiserror> |
| thread_local 1.1.10 | MIT OR Apache-2.0 | Amanieu d'Antras <amanieu@gmail.com> | <https://github.com/Amanieu/thread_local-rs> |
| tiff 0.11.3 | MIT | The image-rs Developers | <https://github.com/image-rs/image-tiff> |
| time 0.3.55 | MIT OR Apache-2.0 | Jacob Pratt <open-source@jhpratt.dev>, Time contributors | <https://github.com/time-rs/time> |
| time-core 0.1.9 | MIT OR Apache-2.0 | Jacob Pratt <open-source@jhpratt.dev>, Time contributors | <https://github.com/time-rs/time> |
| time-macros 0.2.32 | MIT OR Apache-2.0 | Jacob Pratt <open-source@jhpratt.dev>, Time contributors | <https://github.com/time-rs/time> |
| tiny-skia 0.12.0 | BSD-3-Clause | Yevhenii Reizner <razrfalcon@gmail.com> | <https://github.com/linebender/tiny-skia> |
| tiny-skia-path 0.12.0 | BSD-3-Clause | Yevhenii Reizner <razrfalcon@gmail.com> | <https://github.com/linebender/tiny-skia/tree/master/path> |
| tinystr 0.8.5 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| tinyvec 1.13.3 | Zlib OR Apache-2.0 OR MIT | Lokathor <zefria@gmail.com> | <https://github.com/Lokathor/tinyvec> |
| tokio 1.54.2 | MIT | Tokio Contributors <team@tokio.rs> | <https://github.com/tokio-rs/tokio> |
| toml 1.2.3+spec-1.1.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/toml-rs/toml> |
| toml_datetime 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/toml-rs/toml> |
| toml_edit 0.25.21+spec-1.1.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/toml-rs/toml> |
| toml_parser 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/toml-rs/toml> |
| toml_writer 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/toml-rs/toml> |
| tracing 0.1.44 | MIT | Eliza Weisman <eliza@buoyant.io>, Tokio Contributors <team@tokio.rs> | <https://github.com/tokio-rs/tracing> |
| tracing-attributes 0.1.32 | MIT | Tokio Contributors <team@tokio.rs>, Eliza Weisman <eliza@buoyant.io>, David Barsky <dbarsky@amazon.com> | <https://github.com/tokio-rs/tracing> |
| tracing-core 0.1.37 | MIT | Tokio Contributors <team@tokio.rs> | <https://github.com/tokio-rs/tracing> |
| tracing-log 0.2.0 | MIT | Tokio Contributors <team@tokio.rs> | <https://github.com/tokio-rs/tracing> |
| tracing-subscriber 0.3.23 | MIT | Eliza Weisman <eliza@buoyant.io>, David Barsky <me@davidbarsky.com>, Tokio Contributors <team@tokio.rs> | <https://github.com/tokio-rs/tracing> |
| tree_magic_mini 3.2.2 | MIT | Matt Brubeck <mbrubeck@limpet.net>, Allison Hancock <aahancoc@umich.edu> | <https://github.com/mbrubeck/tree_magic/> |
| type-map 0.5.1 | MIT/Apache-2.0 | Jacob Brown <kardeiz@gmail.com> | <https://github.com/kardeiz/type-map> |
| typed-path 0.13.0 | MIT OR Apache-2.0 | Chip Senkbeil <chip@senkbeil.org> | <https://github.com/chipsenkbeil/typed-path> |
| typenum 1.20.1 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/paholg/typenum> |
| uds_windows 1.2.1 | MIT | Azure IoT Edge Devs, Harald Hoyer <harald@redhat.com> | <https://github.com/haraldh/rust_uds_windows> |
| unicode-bidi 0.3.18 | MIT OR Apache-2.0 | The Servo Project Developers | <https://github.com/servo/unicode-bidi> |
| unicode-general-category 1.1.0 | Apache-2.0 | YesLogic Pty. Ltd. <info@yeslogic.com> | <https://github.com/yeslogic/unicode-general-category> |
| unicode-ident 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/unicode-ident> |
| unicode-properties 0.1.5 | (MIT OR Apache-2.0) AND Unicode-3.0 | Charles Lew <crlf0710@gmail.com>, Manish Goregaokar <manishsmail@gmail.com> | <https://github.com/unicode-rs/unicode-properties> |
| unicode-script 0.5.9 | MIT OR Apache-2.0 | Manish Goregaokar <manishsmail@gmail.com> | <https://github.com/unicode-rs/unicode-script> |
| unicode-segmentation 1.14.0 | MIT OR Apache-2.0 | kwantam <kwantam@gmail.com>, Manish Goregaokar <manishsmail@gmail.com> | <https://github.com/unicode-rs/unicode-segmentation> |
| unicode-vo 0.1.0 | MIT/Apache-2.0 | Evgeniy Reizner <razrfalcon@gmail.com> | <https://github.com/RazrFalcon/unicode-vo> |
| unicode-width 0.2.3 | MIT OR Apache-2.0 | kwantam <kwantam@gmail.com>, Manish Goregaokar <manishsmail@gmail.com> | <https://github.com/unicode-rs/unicode-width> |
| untrusted 0.9.0 | ISC | Brian Smith <brian@briansmith.org> | <https://github.com/briansmith/untrusted> |
| ureq 3.6.0 | MIT OR Apache-2.0 | Martin Algesten <martin@algesten.se>, Jacob Hoffman-Andrews <ureq@hoffman-andrews.com> | <https://github.com/algesten/ureq> |
| ureq-proto 0.7.2 | MIT OR Apache-2.0 | Martin Algesten <martin@algesten.se> | <https://github.com/algesten/ureq-proto> |
| url 2.5.9 | MIT OR Apache-2.0 | The rust-url developers | <https://github.com/servo/rust-url> |
| usvg 0.51.0 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/linebender/resvg> |
| utf8-zero 0.8.1 | MIT OR Apache-2.0 | Simon Sapin <simon.sapin@exyr.org>, Martin Algesten <martin@algesten.se> | <https://github.com/algesten/utf8-zero> |
| utf8_iter 1.1.0 | Apache-2.0 OR MIT | Henri Sivonen <hsivonen@hsivonen.fi> | <https://github.com/hsivonen/utf8_iter> |
| utf_types 1.0.0 | Apache-2.0 OR MIT | Henri Sivonen <hsivonen@hsivonen.fi> | <https://github.com/hsivonen/utf_types> |
| uuid 1.29.3 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/uuid-rs/uuid> |
| valuable 0.1.1 | MIT | Authors not listed in crate metadata | <https://github.com/tokio-rs/valuable> |
| vcpkg 0.2.15 | MIT/Apache-2.0 | Jim McGrath <jimmc2@gmail.com> | <https://github.com/mcgoo/vcpkg-rs> |
| vello_common 0.4.0 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/linebender/vello> |
| vello_cpu 0.4.0 | Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/linebender/vello> |
| version_check 0.9.5 | MIT/Apache-2.0 | Sergio Benitez <sb@sergio.bz> | <https://github.com/SergioBenitez/version_check> |
| walkdir 2.5.1 | Unlicense/MIT | Andrew Gallant <jamslam@gmail.com> | <https://github.com/BurntSushi/walkdir> |
| wasi 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | The Cranelift Project Developers | <https://github.com/bytecodealliance/wasi> |
| wasm-bindgen 0.2.130 | MIT OR Apache-2.0 | The wasm-bindgen Developers | <https://github.com/wasm-bindgen/wasm-bindgen> |
| wasm-bindgen-futures 0.4.80 | MIT OR Apache-2.0 | The wasm-bindgen Developers | <https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/futures> |
| wasm-bindgen-macro 0.2.130 | MIT OR Apache-2.0 | The wasm-bindgen Developers | <https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro> |
| wasm-bindgen-macro-support 0.2.130 | MIT OR Apache-2.0 | The wasm-bindgen Developers | <https://github.com/wasm-bindgen/wasm-bindgen/tree/main/crates/macro-support> |
| wasm-bindgen-shared 0.2.130 | MIT OR Apache-2.0 | The wasm-bindgen Developers | <https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/shared> |
| wayland-backend 0.3.17 | MIT | Elinor Berger <elinor@safaradeg.net> | <https://github.com/smithay/wayland-rs> |
| wayland-client 0.31.15 | MIT | Elinor Berger <elinor@safaradeg.net> | <https://github.com/smithay/wayland-rs> |
| wayland-csd-frame 0.3.0 | MIT | Kirill Chibisov <contact@kchibisov.com> | <https://github.com/rust-windowing/wayland-csd-frame> |
| wayland-cursor 0.31.14 | MIT | Elinor Berger <elinor@safaradeg.net> | <https://github.com/smithay/wayland-rs> |
| wayland-protocols 0.32.13 | MIT | Elinor Berger <elinor@safaradeg.net> | <https://github.com/smithay/wayland-rs> |
| wayland-protocols-experimental 20250721.0.1 | MIT | Elinor Berger <elinor@safaradeg.net> | <https://github.com/smithay/wayland-rs> |
| wayland-protocols-misc 0.3.12 | MIT | Elinor Berger <elinor@safaradeg.net> | <https://github.com/smithay/wayland-rs> |
| wayland-protocols-plasma 0.3.12 | MIT | Elinor Berger <elinor@safaradeg.net> | <https://github.com/smithay/wayland-rs> |
| wayland-protocols-wlr 0.3.12 | MIT | Elinor Berger <elinor@safaradeg.net> | <https://github.com/smithay/wayland-rs> |
| wayland-scanner 0.31.11 | MIT | Elinor Berger <elinor@safaradeg.net> | <https://github.com/smithay/wayland-rs> |
| wayland-sys 0.31.11 | MIT | Elinor Berger <elinor@safaradeg.net> | <https://github.com/smithay/wayland-rs> |
| web-sys 0.3.107 | MIT OR Apache-2.0 | The wasm-bindgen Developers | <https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/web-sys> |
| web-time 1.1.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/daxpedda/web-time> |
| webpki-roots 1.0.12 | CDLA-Permissive-2.0 | Authors not listed in crate metadata | <https://github.com/rustls/webpki-roots> |
| weezl 0.1.12 | MIT OR Apache-2.0 | The image-rs Developers | <https://github.com/image-rs/weezl> |
| wgpu 30.0.2 | MIT OR Apache-2.0 | gfx-rs developers | <https://github.com/gfx-rs/wgpu> |
| wgpu-core 30.0.2 | MIT OR Apache-2.0 | gfx-rs developers | <https://github.com/gfx-rs/wgpu> |
| wgpu-core-deps-windows-linux-android 30.0.2 | MIT OR Apache-2.0 | gfx-rs developers | <https://github.com/gfx-rs/wgpu> |
| wgpu-hal 30.0.2 | MIT OR Apache-2.0 | gfx-rs developers | <https://github.com/gfx-rs/wgpu> |
| wgpu-naga-bridge 30.0.2 | MIT OR Apache-2.0 | gfx-rs developers | <https://github.com/gfx-rs/wgpu> |
| wgpu-types 30.0.2 | MIT OR Apache-2.0 | gfx-rs developers | <https://github.com/gfx-rs/wgpu> |
| winapi 0.3.9 | MIT/Apache-2.0 | Peter Atashian <retep998@gmail.com> | <https://github.com/retep998/winapi-rs> |
| winapi-i686-pc-windows-gnu 0.4.0 | MIT/Apache-2.0 | Peter Atashian <retep998@gmail.com> | <https://github.com/retep998/winapi-rs> |
| winapi-util 0.1.11 | Unlicense OR MIT | Andrew Gallant <jamslam@gmail.com> | <https://github.com/BurntSushi/winapi-util> |
| winapi-x86_64-pc-windows-gnu 0.4.0 | MIT/Apache-2.0 | Peter Atashian <retep998@gmail.com> | <https://github.com/retep998/winapi-rs> |
| windows 0.62.2 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows-collections 0.3.2 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows-core 0.62.2 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows-future 0.3.2 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows-implement 0.60.2 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows-interface 0.59.3 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows-link 0.101.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows-link 0.2.1 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows-native-keyring-store 1.1.0 | MIT OR Apache-2.0 | Daniel Brotsky <dev@brotsky.com> | <https://github.com/open-source-cooperative/windows-native-keyring-store.git> |
| windows-numerics 0.3.1 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows-result 0.4.1 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows-strings 0.5.1 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows-sys 0.101.0 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows-sys 0.52.0 | MIT OR Apache-2.0 | Microsoft | <https://github.com/microsoft/windows-rs> |
| windows-sys 0.59.0 | MIT OR Apache-2.0 | Microsoft | <https://github.com/microsoft/windows-rs> |
| windows-sys 0.61.2 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows-targets 0.52.6 | MIT OR Apache-2.0 | Microsoft | <https://github.com/microsoft/windows-rs> |
| windows-threading 0.2.1 | MIT OR Apache-2.0 | Authors not listed in crate metadata | <https://github.com/microsoft/windows-rs> |
| windows_aarch64_gnullvm 0.52.6 | MIT OR Apache-2.0 | Microsoft | <https://github.com/microsoft/windows-rs> |
| windows_aarch64_msvc 0.52.6 | MIT OR Apache-2.0 | Microsoft | <https://github.com/microsoft/windows-rs> |
| windows_i686_gnu 0.52.6 | MIT OR Apache-2.0 | Microsoft | <https://github.com/microsoft/windows-rs> |
| windows_i686_gnullvm 0.52.6 | MIT OR Apache-2.0 | Microsoft | <https://github.com/microsoft/windows-rs> |
| windows_i686_msvc 0.52.6 | MIT OR Apache-2.0 | Microsoft | <https://github.com/microsoft/windows-rs> |
| windows_x86_64_gnu 0.52.6 | MIT OR Apache-2.0 | Microsoft | <https://github.com/microsoft/windows-rs> |
| windows_x86_64_gnullvm 0.52.6 | MIT OR Apache-2.0 | Microsoft | <https://github.com/microsoft/windows-rs> |
| windows_x86_64_msvc 0.52.6 | MIT OR Apache-2.0 | Microsoft | <https://github.com/microsoft/windows-rs> |
| winit 0.30.13 | Apache-2.0 | The winit contributors, Pierre Krieger <pierre.krieger1708@gmail.com> | <https://github.com/rust-windowing/winit> |
| winnow 1.0.5 | MIT | Authors not listed in crate metadata | <https://github.com/winnow-rs/winnow> |
| winresource 0.1.34 | MIT | Max Resch <resch.max@gmail.com> | <https://github.com/BenjaminRi/winresource> |
| wl-clipboard-rs 0.9.5 | MIT OR Apache-2.0 | Ivan Molodetskikh <yalterz@gmail.com> | <https://github.com/YaLTeR/wl-clipboard-rs> |
| writeable 0.6.4 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| x11-dl 2.21.0 | MIT | daggerbot <daggerbot@gmail.com>, Erle Pereira <erle@erlepereira.com>, AltF02 <contact@altf2.dev> | <https://github.com/AltF02/x11-rs.git> |
| x11rb 0.13.2 | MIT OR Apache-2.0 | Uli Schlachter <psychon@znc.in>, Eduardo Sánchez Muñoz <eduardosm-dev@e64.io>, notgull <jtnunley01@gmail.com> | <https://github.com/psychon/x11rb> |
| x11rb-protocol 0.13.2 | MIT OR Apache-2.0 | Uli Schlachter <psychon@znc.in>, Eduardo Sánchez Muñoz <eduardosm-dev@e64.io>, notgull <jtnunley01@gmail.com> | <https://github.com/psychon/x11rb> |
| xcursor 0.3.12 | MIT | Samuele Esposito | <https://github.com/esposm03/xcursor-rs> |
| xkbcommon-dl 0.4.2 | MIT | Francesca Frangipane <francesca@comfysoft.net> | <https://github.com/rust-windowing/xkbcommon-dl> |
| xkeysym 0.2.1 | MIT OR Apache-2.0 OR Zlib | John Nunley <jtnunley01@gmail.com> | <https://github.com/notgull/xkeysym> |
| xml-rs 0.8.29 | MIT | Vladimir Matveev <vmatveev@citrine.cc> | <https://github.com/kornelski/xml-rs> |
| xmlwriter 0.1.0 | MIT | Evgeniy Reizner <razrfalcon@gmail.com> | <https://github.com/RazrFalcon/xmlwriter> |
| yeslogic-fontconfig-sys 6.0.2 | MIT | Austin Bonander <austin.bonander@gmail.com>, The Servo Project Developers, YesLogic Pty. Ltd. <info@yeslogic.com> | <https://github.com/yeslogic/fontconfig-rs> |
| yoke 0.8.4 | Unicode-3.0 | Manish Goregaokar <manishsmail@gmail.com> | <https://github.com/unicode-org/icu4x> |
| yoke-derive 0.8.4 | Unicode-3.0 | Manish Goregaokar <manishsmail@gmail.com> | <https://github.com/unicode-org/icu4x> |
| zbus 5.19.0 | MIT | Zeeshan Ali Khan <zeeshanak@gnome.org> | <https://github.com/z-galaxy/zbus/> |
| zbus-lockstep 0.5.2 | MIT | Luuk van der Duim <luukvanderduim@gmail.com>, Tait Hoyem<tait@tait.tech> | <https://github.com/luukvanderduim/zbus-lockstep> |
| zbus-lockstep-macros 0.5.2 | MIT | Luuk van der Duim <luukvanderduim@gmail.com> | <https://github.com/luukvanderduim/zbus-lockstep> |
| zbus-secret-service-keyring-store 1.0.1 | MIT OR Apache-2.0 | Daniel Brotsky <dev@brotsky.com> | <https://github.com/open-source-cooperative/zbus-secret-service-keyring-store.git> |
| zbus_macros 5.19.0 | MIT | Marc-André Lureau <marcandre.lureau@redhat.com>, Zeeshan Ali Khan <zeeshanak@gnome.org> | <https://github.com/z-galaxy/zbus/> |
| zbus_names 4.3.5 | MIT | Zeeshan Ali Khan <zeeshanak@gnome.org> | <https://github.com/z-galaxy/zbus/> |
| zbus_xml 5.2.1 | MIT | Zeeshan Ali Khan <zeeshanak@gnome.org> | <https://github.com/z-galaxy/zbus/> |
| zcheapstr 1.4.0 | MIT | Zeeshan Ali Khan <zeeshanak@gnome.org> | <https://github.com/z-galaxy/zcheapstr/> |
| zerocopy 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/google/zerocopy> |
| zerocopy-derive 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | Authors not listed in crate metadata | <https://github.com/google/zerocopy> |
| zerofrom 0.1.8 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| zerofrom-derive 0.1.8 | Unicode-3.0 | Manish Goregaokar <manishsmail@gmail.com> | <https://github.com/unicode-org/icu4x> |
| zeroize 1.9.2 | Apache-2.0 OR MIT | The RustCrypto Project Developers | <https://github.com/RustCrypto/utils> |
| zeroize_derive 1.5.0 | Apache-2.0 OR MIT | The RustCrypto Project Developers | <https://github.com/RustCrypto/utils> |
| zerotrie 0.2.5 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| zerovec 0.11.9 | Unicode-3.0 | The ICU4X Project Developers | <https://github.com/unicode-org/icu4x> |
| zerovec-derive 0.11.7 | Unicode-3.0 | Manish Goregaokar <manishsmail@gmail.com> | <https://github.com/unicode-org/icu4x> |
| zip 9.9.0 | MIT | Mathijs van de Nes <git@mathijs.vd-nes.nl>, Marli Frost <marli@frost.red>, Ryan Levick <ryan.levick@gmail.com>, Chris Hennick <hennickc@amazon.com> | <https://github.com/zip-rs/zip2> |
| zlib-rs 0.6.9 | Zlib | Authors not listed in crate metadata | <https://github.com/trifectatechfoundation/zlib-rs> |
| zmij 1.0.23 | MIT | David Tolnay <dtolnay@gmail.com> | <https://github.com/dtolnay/zmij> |
| zopfli 0.8.4 | Apache-2.0 | Authors not listed in crate metadata | <https://github.com/zopfli-rs/zopfli> |
| zstd 0.14.5 | BSD-3-Clause | Alexandre Bury <alexandre.bury@gmail.com> | <https://github.com/gyscos/zstd-rs> |
| zstd-safe 8.4.0 | BSD-3-Clause | Alexandre Bury <alexandre.bury@gmail.com> | <https://github.com/gyscos/zstd-rs> |
| zstd-sys 2.2.0+zstd.1.6.0 | BSD-3-Clause AND BSD-2-Clause | Alexandre Bury <alexandre.bury@gmail.com> | <https://github.com/gyscos/zstd-rs> |
| zune-core 0.5.4 | MIT OR Apache-2.0 OR Zlib | Authors not listed in crate metadata | <https://github.com/etemesi254/zune-image> |
| zune-jpeg 0.5.15 | MIT OR Apache-2.0 OR Zlib | caleb <etemesicaleb@gmail.com> | <https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg> |
| zvariant 5.15.1 | MIT | Zeeshan Ali Khan <zeeshanak@gnome.org> | <https://github.com/z-galaxy/zbus/> |
| zvariant_derive 5.15.1 | MIT | Zeeshan Ali Khan <zeeshanak@gnome.org> | <https://github.com/z-galaxy/zbus/> |
| zvariant_utils 4.2.0 | MIT | Zeeshan Ali Khan <zeeshanak@gnome.org>, turbocooler <turbocooler@cocaine.ninja> | <https://github.com/z-galaxy/zbus/> |
