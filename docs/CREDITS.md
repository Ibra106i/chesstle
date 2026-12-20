# Credits

Chesstle is built with open-source software and chess artwork. This page lists
the main components and their licences.

## Application

- Chesstle — GNU General Public License v3.0 (see `LICENSE`).

## Chess and analysis

- Stockfish — GNU General Public License v3.0.
- `shakmaty` and `shakmaty-syzygy` — chess move generation and Syzygy
  tablebase probing, MIT / Apache-2.0.
- Syzygy endgame tablebases — Ronald de Man, distributed under their
  project's terms; downloaded only when you ask for them.
- `pgn-reader` — PGN parsing, MIT.

## Interface

- `egui` and `eframe` — immediate-mode GUI, MIT / Apache-2.0.
- `resvg` — SVG rendering, MPL-2.0.
- Bundled fonts and Cburnett chess pieces — see `THIRD-PARTY.md` for the
  complete licence notices.

## Services

- Lichess — independent open-source chess server (AGPL-3.0). Chesstle is not
  affiliated with or endorsed by Lichess.
- Chess.com — independent chess platform. Chesstle is not affiliated with or
  endorsed by Chess.com.
- Clerk — optional account sign-in for creating or signing in to a Chesstle
  account; only used when you choose to sign in.

The full third-party notice file lives in `THIRD-PARTY.md`.
