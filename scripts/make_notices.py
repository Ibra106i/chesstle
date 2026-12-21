#!/usr/bin/env python3
"""Generate the release THIRD-PARTY-NOTICES.txt at build time.

The generated file combines the maintained notices (THIRD-PARTY.md), the
starter content manifest (content/README.md), the GPL licence text, the
bundled fonts and Stockfish licence texts, and the crate list from Cargo.lock.
Packages call this script so every release artefact carries the same file.
"""

from __future__ import annotations

import argparse
import pathlib
import sys

try:
    import tomllib
except ModuleNotFoundError:  # Python 3.10 (the Ubuntu 22.04 release runner)
    import tomli as tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent


def read_text(path: pathlib.Path) -> str | None:
    if path.is_file():
        return path.read_text(encoding="utf-8")
    return None


def cargo_packages() -> list[tuple[str, str, str | None]]:
    lock = ROOT / "Cargo.lock"
    if not lock.is_file():
        return []
    data = tomllib.loads(lock.read_text(encoding="utf-8"))
    packages = []
    for pkg in data.get("package", []):
        name = pkg.get("name", "")
        version = pkg.get("version", "")
        checksum = pkg.get("checksum")
        if name and version:
            packages.append((name, version, checksum))
    packages.sort(key=lambda item: (item[0].lower(), item[1]))
    return packages


def sections(extra_engine_dirs: list[pathlib.Path] | None = None) -> list[tuple[str, str]]:
    out: list[tuple[str, str]] = []
    for title, path in [
        ("Third-party notices", ROOT / "THIRD-PARTY.md"),
        ("Starter content pack", ROOT / "content" / "README.md"),
        ("Chesstle licence", ROOT / "LICENSE"),
        ("SIL Open Font License 1.1", ROOT / "assets" / "fonts" / "licenses" / "OFL-1.1.txt"),
    ]:
        text = read_text(path)
        if text:
            out.append((title, text.strip()))
    engine_dirs: list[pathlib.Path] = []
    engine = ROOT / "assets" / "engine"
    if engine.is_dir():
        engine_dirs.extend(sorted(p for p in engine.iterdir() if p.is_dir()))
    for extra in extra_engine_dirs or []:
        path = pathlib.Path(extra)
        if path.is_dir() and all(path.resolve() != p.resolve() for p in engine_dirs):
            engine_dirs.append(path)
    for platform in engine_dirs:
        supplied = (platform / "SOURCE.txt").is_file()
        for name, title in [
            ("AUTHORS", f"Stockfish AUTHORS ({platform.name})"),
            ("Copying.txt", f"Stockfish licence ({platform.name})"),
            ("SOURCE.txt", f"Stockfish source and version ({platform.name})"),
        ]:
            if name == "SOURCE.txt" and not supplied:
                continue
            text = read_text(platform / name)
            if text:
                out.append((title, text.strip()))
    out.append(("Cargo.lock packages", packages_table()))
    return out


def packages_table() -> str:
    lines = [
        "Rust crates compiled into this build, from Cargo.lock. Their source",
        "and licence texts are published on crates.io and by their authors;",
        "Chesstle is GPL-3.0 and ships the corresponding source.",
        "",
        f"{'crate':<32} {'version':<16} checksum",
        f"{'-' * 32} {'-' * 16} {'-' * 16}",
    ]
    for name, version, checksum in cargo_packages():
        short = (checksum or "path")[:16]
        lines.append(f"{name:<32} {version:<16} {short}")
    return "\n".join(lines)


def render(stamp: str | None, extra_engine_dirs: list[pathlib.Path] | None = None) -> str:
    header = [
        "Chesstle release notices",
        "========================",
        "",
    ]
    if stamp:
        header.append(f"Version: {stamp}")
        header.append("")
    header.append(
        "Generated at build time by scripts/make_notices.py from the repository"
    )
    header.append(
        "documents below. Do not edit this generated file; edit THIRD-PARTY.md,"
    )
    header.append("content/README.md or Cargo.lock instead.")
    header.append("")
    parts = ["\n".join(header)]
    for title, body in sections(extra_engine_dirs):
        bar = "=" * len(title)
        parts.append(f"{title}\n{bar}\n\n{body}\n")
    return "\n\n".join(parts)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, help="output text file")
    parser.add_argument("--stamp", default="", help="version stamp to record")
    args = parser.parse_args(argv)
    stamp = args.stamp.strip() or None
    text = render(stamp)
    out = pathlib.Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(text, encoding="utf-8")
    print(f"wrote {out} ({len(text)} bytes, {len(cargo_packages())} crates)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
