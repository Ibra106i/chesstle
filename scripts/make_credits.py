#!/usr/bin/env python3
"""Generate the bundled credits manifest and docs/CREDITS.md.

Every third-party component the app ships or drives is listed with its name,
author, licence and link: the application itself, Stockfish, the bundled fonts
and icons, every Lichess piece set and board theme in src/assets/lichess.rs,
the synthesized sounds, the bundled datasets and every crate in Cargo.lock.

Run from the repository root:

    python3 scripts/make_credits.py

Outputs:
    assets/credits/manifest.json  (embedded in the app with include_str!)
    docs/CREDITS.md               (human-readable mirror, embedded as well)
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MANIFEST_OUT = ROOT / "assets" / "credits" / "manifest.json"
CREDITS_OUT = ROOT / "docs" / "CREDITS.md"
LICHESS_RS = ROOT / "src" / "assets" / "lichess.rs"

SOURCE_URL_PLACEHOLDER = "https://github.com/OWNER/chesstle"
STOCKFISH_SOURCE = "https://github.com/official-stockfish/Stockfish/tree/sf_19"
STOCKFISH_SOURCE_WINDOWS = "https://github.com/official-stockfish/Stockfish/tree/sf_18"
STOCKFISH_SITE = "https://stockfishchess.org/"
LICHESS_LILA = "https://github.com/lichess-org/lila"


def rust_string(raw: str) -> str:
    """Decode a Rust string literal body (without surrounding quotes)."""
    try:
        return json.loads('"' + raw + '"')
    except Exception:
        return raw.replace('\\"', '"').replace("\\\\", "\\")


def field(line: str, name: str) -> str | None:
    m = re.search(rf'\b{name}: "((?:[^"\\]|\\.)*)"', line)
    return rust_string(m.group(1)) if m else None


def flag(line: str, name: str) -> bool:
    m = re.search(rf"\b{name}: (true|false)", line)
    return bool(m and m.group(1) == "true")


def parse_lichess(rs_path: Path) -> tuple[list[dict], list[dict]]:
    text = rs_path.read_text(encoding="utf-8")

    def block(const_name: str) -> str:
        start = text.index(f"pub const {const_name}")
        end = text.index("\n];", start)
        return text[start:end]

    sets: list[dict] = []
    for line in block("PIECES").splitlines():
        if "PieceSet {" not in line:
            continue
        set_id = field(line, "id")
        if not set_id:
            continue
        sets.append(
            {
                "category": "Lichess piece sets",
                "id": f"piece:{set_id}",
                "name": set_id,
                "kind": "Piece set",
                "author": field(line, "author") or "Unknown",
                "license": field(line, "license") or "See Lichess COPYING.md",
                "link": f"{LICHESS_LILA}/tree/master/public/piece/{set_id}",
                "license_link": f"{LICHESS_LILA}/blob/master/COPYING.md",
                "nc": flag(line, "nc"),
                "sa": flag(line, "sa"),
                "restricted": flag(line, "restricted"),
                "note": "Bundled SVG/WebP frames from the Lichess lila project.",
            }
        )

    boards: list[dict] = []
    for line in block("BOARDS").splitlines():
        if "BoardSet {" not in line:
            continue
        set_id = field(line, "id")
        if not set_id:
            continue
        boards.append(
            {
                "category": "Lichess board themes",
                "id": f"board:{set_id}",
                "name": set_id,
                "kind": "Board theme",
                "author": field(line, "author") or "Unknown",
                "license": field(line, "license") or "See Lichess COPYING.md",
                "link": f"{LICHESS_LILA}/tree/master/public/images/board/svg",
                "license_link": f"{LICHESS_LILA}/blob/master/COPYING.md",
                "nc": flag(line, "nc"),
                "sa": flag(line, "sa"),
                "restricted": flag(line, "restricted"),
                "note": "Bundled board image from the Lichess lila project.",
            }
        )
    return sets, boards


def load_crates() -> list[dict]:
    meta = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    )
    data = json.loads(meta.stdout)
    root_id = data["resolve"]["root"]
    crates: list[dict] = []
    for pkg in sorted(data["packages"], key=lambda p: (p["name"].lower(), p["version"])):
        if pkg["id"] == root_id:
            continue
        authors = pkg.get("authors") or []
        author = ", ".join(authors) if authors else "Authors not listed in crate metadata"
        lic = pkg.get("license") or pkg.get("license_file") or "See crate repository"
        link = (
            pkg.get("repository")
            or pkg.get("homepage")
            or f"https://crates.io/crates/{pkg['name']}/{pkg['version']}"
        )
        crates.append(
            {
                "category": "Rust crates",
                "id": f"crate:{pkg['name']}:{pkg['version']}",
                "name": f"{pkg['name']} {pkg['version']}",
                "kind": "Rust crate",
                "author": author,
                "license": lic,
                "link": link,
                "license_link": "",
                "nc": False,
                "sa": False,
                "restricted": False,
                "note": "",
            }
        )
    return crates


def build_manifest() -> dict:
    piece_sets, board_sets = parse_lichess(LICHESS_RS)

    components: list[dict] = [
        {
            "category": "Application",
            "id": "app:chesstle",
            "name": "Chesstle",
            "kind": "Application",
            "author": "Chesstle contributors",
            "license": "GNU General Public License v3.0",
            "link": SOURCE_URL_PLACEHOLDER,
            "license_link": "LICENSE",
            "nc": False,
            "sa": False,
            "restricted": False,
            "note": "The application itself. Source code link is configured in one place (see docs/RELEASE.md).",
        },
        {
            "category": "Engine",
            "id": "engine:stockfish",
            "name": "Stockfish 19 (Linux/macOS) / 18 variants (Windows)",
            "kind": "Chess engine (separate process)",
            "author": "The Stockfish developers (see assets/engine/linux-x86-64/AUTHORS)",
            "license": "GNU General Public License v3.0",
            "link": STOCKFISH_SOURCE,
            "license_link": "assets/engine/linux-x86-64/Copying.txt",
            "homepage": STOCKFISH_SITE,
            "nc": False,
            "sa": False,
            "restricted": False,
            "note": "Bundled unmodified official builds driven over the UCI text protocol: sf_19 on Linux/macOS and sf_18 per-CPU variants (AVX2/BMI2, SSE4.1/POPCNT, generic x86-64) on Windows. Licence text, AUTHORS and SOURCE.txt ship beside the binaries.",
        },
        {
            "category": "Fonts",
            "id": "font:inter",
            "name": "Inter",
            "kind": "Font",
            "author": "Rasmus Andersson (https://rsms.me/inter/)",
            "license": "SIL Open Font License 1.1",
            "link": "https://rsms.me/inter/",
            "license_link": "assets/fonts/licenses/OFL-1.1.txt",
            "nc": False,
            "sa": False,
            "restricted": False,
            "note": "Regular, Medium and SemiBold bundled in assets/fonts.",
        },
        {
            "category": "Fonts",
            "id": "font:jetbrains-mono",
            "name": "JetBrains Mono",
            "kind": "Font",
            "author": "The JetBrains Mono Project Authors (https://www.jetbrains.com/lp/mono/)",
            "license": "SIL Open Font License 1.1",
            "link": "https://www.jetbrains.com/lp/mono/",
            "license_link": "assets/fonts/licenses/OFL-1.1.txt",
            "nc": False,
            "sa": False,
            "restricted": False,
            "note": "Regular and Medium bundled in assets/fonts.",
        },
        {
            "category": "Artwork",
            "id": "artwork:cburnett",
            "name": "Cburnett chess pieces",
            "kind": "Piece set",
            "author": "Colin M.L. Burnett",
            "license": "GPL-2.0-or-later / GPL-3.0-or-later",
            "link": "https://en.wikipedia.org/wiki/User:Cburnett",
            "license_link": "LICENSE",
            "nc": False,
            "sa": False,
            "restricted": False,
            "note": "Twelve SVGs bundled in assets/pieces/cburnett, compatible with Chesstle's GPL-3.0.",
        },
        {
            "category": "Icons",
            "id": "icons:chesstle",
            "name": "Chesstle interface icons and brand mark",
            "kind": "Icons",
            "author": "Chesstle contributors",
            "license": "GNU General Public License v3.0",
            "link": SOURCE_URL_PLACEHOLDER,
            "license_link": "LICENSE",
            "nc": False,
            "sa": False,
            "restricted": False,
            "note": "Bespoke SVG interface icons in assets/icons plus the brand SVG/PNG/ICO. No third-party icon font is bundled.",
        },
        {
            "category": "Sounds",
            "id": "sounds:synth",
            "name": "Move, capture, check and alert sounds",
            "kind": "Sound",
            "author": "Chesstle contributors (synthesized in code)",
            "license": "GNU General Public License v3.0",
            "link": SOURCE_URL_PLACEHOLDER,
            "license_link": "LICENSE",
            "nc": False,
            "sa": False,
            "restricted": False,
            "note": "Generated as short WAV files by src/sound.rs at runtime. No third-party audio files are bundled.",
        },
        {
            "category": "Datasets",
            "id": "dataset:lichess-puzzles",
            "name": "Lichess open puzzle database",
            "kind": "Puzzle pack",
            "author": "Lichess (https://database.lichess.org/)",
            "license": "CC0 1.0 public domain dedication",
            "link": "https://database.lichess.org/#puzzles",
            "license_link": "https://creativecommons.org/publicdomain/zero/1.0/",
            "nc": False,
            "sa": False,
            "restricted": False,
            "note": "Starter pack sampled into assets/puzzles/lichess_db_puzzle.sqlite.",
        },
        {
            "category": "Datasets",
            "id": "dataset:chess-openings",
            "name": "Lichess chess-openings TSV library",
            "kind": "Opening library",
            "author": "Lichess (https://github.com/lichess-org/chess-openings)",
            "license": "CC0 1.0 public domain dedication",
            "link": "https://github.com/lichess-org/chess-openings",
            "license_link": "https://creativecommons.org/publicdomain/zero/1.0/",
            "nc": False,
            "sa": False,
            "restricted": False,
            "note": "a.tsv to e.tsv bundled verbatim in assets/openings.",
        },
        {
            "category": "Datasets",
            "id": "dataset:lichess-opening-tree",
            "name": "Lichess monthly opening tree pack",
            "kind": "Opening tree",
            "author": "Lichess (https://database.lichess.org/)",
            "license": "CC0 1.0 public domain dedication",
            "link": "https://database.lichess.org/#standard_games",
            "license_link": "https://creativecommons.org/publicdomain/zero/1.0/",
            "nc": False,
            "sa": False,
            "restricted": False,
            "note": "Built from the 2013-01 standard rated PGN; bundled as assets/openings/lichess_2013-01.sqlite.",
        },
        {
            "category": "Datasets",
            "id": "dataset:syzygy",
            "name": "Syzygy endgame tablebases",
            "kind": "Optional download",
            "author": "Ronald de Man and contributors",
            "license": "CC0 1.0 public domain dedication",
            "link": "https://tablebase.lichess.ovh/tables/standard/",
            "license_link": "https://creativecommons.org/publicdomain/zero/1.0/",
            "nc": False,
            "sa": False,
            "restricted": False,
            "note": "Not bundled; downloaded only when the user asks in Settings > Endgames.",
        },
        {
            "category": "Datasets",
            "id": "dataset:tactics-curriculum",
            "name": "Tactics curriculum lessons",
            "kind": "Authored lessons",
            "author": "Chesstle contributors",
            "license": "CC BY-NC-SA 4.0",
            "link": "https://creativecommons.org/licenses/by-nc-sa/4.0/",
            "license_link": "https://creativecommons.org/licenses/by-nc-sa/4.0/",
            "nc": True,
            "sa": True,
            "restricted": False,
            "note": "content/tactics/*.md, 21 authored lessons compiled into the tactics course.",
        },
        {
            "category": "Datasets",
            "id": "dataset:middlegame-curriculum",
            "name": "Middle-game curriculum lessons",
            "kind": "Authored lessons",
            "author": "Chesstle contributors",
            "license": "CC BY 4.0",
            "link": "https://creativecommons.org/licenses/by/4.0/",
            "license_link": "https://creativecommons.org/licenses/by/4.0/",
            "nc": False,
            "sa": False,
            "restricted": False,
            "note": "content/middlegame/*.md and the bundled middle-game course.",
        },
        {
            "category": "Artwork",
            "id": "artwork:lichess-lila-notice",
            "name": "Lichess lila artwork collection notice",
            "kind": "Licence notice",
            "author": "The lila authors",
            "license": "AGPL-3.0-or-later (notice); individual sets vary",
            "link": f"{LICHESS_LILA}/blob/master/COPYING.md",
            "license_link": f"{LICHESS_LILA}/blob/master/COPYING.md",
            "nc": False,
            "sa": False,
            "restricted": False,
            "note": "The full per-set terms are bundled in assets/lichess/COPYING.md and listed below for every piece set and board theme.",
        },
    ]

    components.extend(piece_sets)
    components.extend(board_sets)
    components.extend(load_crates())

    # Stable category order.
    order = [
        "Application",
        "Engine",
        "Fonts",
        "Icons",
        "Sounds",
        "Artwork",
        "Lichess piece sets",
        "Lichess board themes",
        "Datasets",
        "Rust crates",
    ]
    rank = {name: i for i, name in enumerate(order)}
    components.sort(key=lambda c: rank.get(c["category"], 99))

    counts: dict[str, int] = {}
    for c in components:
        counts[c["category"]] = counts.get(c["category"], 0) + 1

    return {
        "format": 1,
        "generated_by": "scripts/make_credits.py",
        "source_url_placeholder": SOURCE_URL_PLACEHOLDER,
        "licenses": {
            "gpl3": "LICENSE",
            "stockfish_license": "assets/engine/linux-x86-64/Copying.txt",
            "stockfish_authors": "assets/engine/linux-x86-64/AUTHORS",
            "ofl": "assets/fonts/licenses/OFL-1.1.txt",
            "lichess_copying": "assets/lichess/COPYING.md",
        },
        "counts": counts,
        "components": components,
    }


def md_escape(text: str) -> str:
    return text.replace("|", "\\|").replace("\n", " ")


def flag_labels(c: dict) -> str:
    labels = []
    if c.get("nc"):
        labels.append("Non-commercial")
    if c.get("sa"):
        labels.append("Share-alike")
    if c.get("restricted"):
        labels.append("Restricted / check terms")
    return ", ".join(labels)


def render_markdown(manifest: dict) -> str:
    components = manifest["components"]
    counts = manifest["counts"]
    lines: list[str] = []

    def add(text: str = "") -> None:
        lines.append(text)

    add("# Credits and licences")
    add()
    add("Chesstle is free software under the GNU General Public License v3.0.")
    add("This file is generated from `assets/credits/manifest.json` by")
    add("`scripts/make_credits.py`; the same manifest drives the in-app")
    add("**Settings > Credits** screen.")
    add()
    add("## Source code and GPLv3")
    add()
    add(f"- Chesstle source code: <{SOURCE_URL_PLACEHOLDER}>")
    add("  (replace `OWNER/chesstle` with the real repository before release; the")
    add("  in-app link reads `CHESSTLE_SOURCE_URL` at build or run time).")
    add("- Chesstle is licensed under the GNU General Public License v3.0; the full")
    add("  licence text is bundled in [`LICENSE`](../LICENSE).")
    add("- **Stockfish is GPLv3 free software.** Chesstle drives Stockfish as a")
    add("  separate process over a pipe; unmodified official Stockfish binaries are")
    add("  redistributed with their licence text (`Copying.txt`), `AUTHORS` and")
    add("  `SOURCE.txt` beside the binaries. Linux and macOS bundle Stockfish 19")
    add(f"  (<{STOCKFISH_SOURCE}>); Windows bundles Stockfish 18 per-CPU builds")
    add("  (AVX2/BMI2, SSE4.1/POPCNT and generic x86-64, picked at runtime) from")
    add(f"  <{STOCKFISH_SOURCE_WINDOWS}>.")
    add()
    add("### GPLv3 obligations in plain language")
    add()
    add("- Chesstle as a whole is distributed under GPLv3. Anyone who receives a")
    add("  copy may use, study, share, modify and redistribute it under the same")
    add("  licence.")
    add("- If you distribute a modified build, you must provide the complete")
    add("  corresponding source (including your modifications) under GPLv3 and")
    add("  keep copyright and licence notices intact.")
    add("- Stockfish runs as a separate program, invoked over the UCI text")
    add("  protocol rather than linked into Chesstle. Chesstle does not change")
    add("  Stockfish; it is redistributed unmodified under GPLv3 with its source")
    add("  link above. Distributing Chesstle with Stockfish is distribution of")
    add("  both programs, so the Stockfish licence and source offer travel with")
    add("  the build. If you replace Stockfish with a modified engine, that")
    add("  engine's source must be offered under GPLv3 too.")
    add("- There is no warranty, to the extent permitted by law. The full terms")
    add("  are in `LICENSE`; this summary is plain-language guidance, not legal")
    add("  advice.")
    add()
    add("## Bundled licence texts")
    add()
    add("- GNU GPL v3.0: `LICENSE`")
    add("- Stockfish licence: `assets/engine/linux-x86-64/Copying.txt`")
    add("- Stockfish authors: `assets/engine/linux-x86-64/AUTHORS`")
    add("- SIL Open Font License 1.1: `assets/fonts/licenses/OFL-1.1.txt`")
    add("- Lichess lila artwork notice: `assets/lichess/COPYING.md`")
    add()
    add("## Summary of components")
    add()
    for cat in [
        "Application",
        "Engine",
        "Fonts",
        "Icons",
        "Sounds",
        "Artwork",
        "Lichess piece sets",
        "Lichess board themes",
        "Datasets",
        "Rust crates",
    ]:
        if cat in counts:
            add(f"- {cat}: {counts[cat]}")
    add()

    for cat in [
        "Application",
        "Engine",
        "Fonts",
        "Icons",
        "Sounds",
        "Artwork",
        "Datasets",
    ]:
        items = [c for c in components if c["category"] == cat]
        if not items:
            continue
        add(f"## {cat}")
        add()
        for c in items:
            add(f"### {c['name']}")
            add()
            add(f"- Author: {c['author']}")
            add(f"- Licence: {c['license']}")
            add(f"- Link: <{c['link']}>")
            if c.get("license_link"):
                add(f"- Licence text: `{c['license_link']}`")
            if flag_labels(c):
                add(f"- Flags: {flag_labels(c)}")
            if c.get("note"):
                add(f"- Notes: {c['note']}")
            add()

    flagged = [c for c in components if c.get("nc") or c.get("sa") or c.get("restricted")]
    add("## Non-commercial, share-alike and restricted assets")
    add()
    add("These artwork or content entries carry non-commercial (NC), share-alike")
    add("(SA) or restricted/unknown terms. They are not sold separately and keep")
    add("their own terms; the GPLv3 does not override them.")
    add()
    add("| Component | Category | Author | Licence | Flags | Link |")
    add("|---|---|---|---|---|---|")
    for c in flagged:
        add(
            "| "
            + " | ".join(
                [
                    md_escape(c["name"]),
                    md_escape(c["category"]),
                    md_escape(c["author"]),
                    md_escape(c["license"]),
                    md_escape(flag_labels(c)),
                    f"<{c['link']}>",
                ]
            )
            + " |"
        )
    add()

    for cat in ["Lichess piece sets", "Lichess board themes"]:
        items = [c for c in components if c["category"] == cat]
        add(f"## {cat} ({len(items)})")
        add()
        add("Bundled from the Lichess lila project (`assets/lichess`), with the")
        add("full notice in `assets/lichess/COPYING.md`.")
        add()
        add("| Set | Author | Licence | Flags | Link |")
        add("|---|---|---|---|---|")
        for c in items:
            add(
                "| "
                + " | ".join(
                    [
                        md_escape(c["name"]),
                        md_escape(c["author"]),
                        md_escape(c["license"]),
                        md_escape(flag_labels(c) or "—"),
                        f"<{c['link']}>",
                    ]
                )
                + " |"
            )
        add()

    crates = [c for c in components if c["category"] == "Rust crates"]
    add(f"## Rust crates ({len(crates)})")
    add()
    add("Every third-party crate resolved in `Cargo.lock` (the root")
    add("`chess-trainer` package is listed under Application). Authors and")
    add("licences are taken from `cargo metadata`; where a crate does not list")
    add("authors, its repository is the contact point.")
    add()
    add("| Crate | Licence | Author | Link |")
    add("|---|---|---|---|")
    for c in crates:
        add(
            "| "
            + " | ".join(
                [
                    md_escape(c["name"]),
                    md_escape(c["license"]),
                    md_escape(c["author"]),
                    f"<{c['link']}>",
                ]
            )
            + " |"
        )
    add()
    return "\n".join(lines)


def main() -> int:
    manifest = build_manifest()
    MANIFEST_OUT.parent.mkdir(parents=True, exist_ok=True)
    MANIFEST_OUT.write_text(
        json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    CREDITS_OUT.write_text(render_markdown(manifest), encoding="utf-8")
    counts = manifest["counts"]
    total = len(manifest["components"])
    print(f"wrote {MANIFEST_OUT.relative_to(ROOT)} and {CREDITS_OUT.relative_to(ROOT)}")
    print(f"{total} components: " + ", ".join(f"{k}={v}" for k, v in counts.items()))
    return 0


if __name__ == "__main__":
    sys.exit(main())
