#!/usr/bin/env python3
"""Download Stockfish 19 for one release platform.

Fetches the official universal archive from the `official-stockfish/Stockfish`
release `sf_19`, extracts the executable and the AUTHORS/Copying.txt licence
files into an output directory named after the target platform. The Linux
launch uses the committed assets/engine/linux-x86-64 directory; the Windows and
macOS CI jobs call this script before packaging.
"""

from __future__ import annotations

import argparse
import pathlib
import shutil
import stat
import sys
import tarfile
import tempfile
import urllib.request
import zipfile

TAG = "sf_19"
BASE = f"https://github.com/official-stockfish/Stockfish/releases/download/{TAG}"
PLATFORMS = {
    "linux-x86-64": {
        "asset": "stockfish-linux-x86-64-universal.tar.gz",
        "exe": "stockfish",
        "kind": "tar.gz",
    },
    "windows-x86-64": {
        "asset": "stockfish-windows-x86-64-universal.zip",
        "exe": "stockfish.exe",
        "kind": "zip",
    },
    "macos-universal": {
        "asset": "stockfish-macos-universal.tar.gz",
        "exe": "stockfish",
        "kind": "tar.gz",
    },
}


def download(url: str, dest: pathlib.Path) -> None:
    req = urllib.request.Request(url, headers={"User-Agent": "chesstle-release-builder"})
    with urllib.request.urlopen(req, timeout=300) as response, dest.open("wb") as fh:
        shutil.copyfileobj(response, fh)


def pick_binary(files: list[pathlib.Path], platform: str) -> pathlib.Path:
    spec = PLATFORMS[platform]
    candidates = []
    for path in files:
        name = path.name.lower()
        if path.is_dir():
            continue
        if name in {"authors", "copying.txt", "citation.cff"} or name.endswith(".md"):
            continue
        if name.endswith(".txt"):
            continue
        if spec["kind"] == "zip":
            if not name.endswith(".exe"):
                continue
        else:
            if path.stat().st_size < 1024 * 1024:
                continue
        candidates.append(path)
    if not candidates:
        raise SystemExit(f"no Stockfish executable found for {platform}")
    candidates.sort(key=lambda p: (("universal" not in p.name.lower()), -p.stat().st_size))
    return candidates[0]


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--platform", required=True, choices=sorted(PLATFORMS))
    parser.add_argument("--out-dir", required=True)
    args = parser.parse_args(argv)
    spec = PLATFORMS[args.platform]
    out_dir = pathlib.Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    url = f"{BASE}/{spec['asset']}"
    print(f"fetching {url}")
    with tempfile.TemporaryDirectory() as tmp_name:
        tmp = pathlib.Path(tmp_name)
        archive = tmp / spec["asset"]
        download(url, archive)
        extract = tmp / "extract"
        extract.mkdir()
        if spec["kind"] == "tar.gz":
            with tarfile.open(archive, "r:gz") as tar:
                tar.extractall(extract, filter="data")
        else:
            with zipfile.ZipFile(archive) as zf:
                zf.extractall(extract)
        files = [p for p in extract.rglob("*") if p.is_file()]
        binary = pick_binary(files, args.platform)
        target = out_dir / spec["exe"]
        shutil.copy2(binary, target)
        target.chmod(target.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
        for wanted, dest_name in [("AUTHORS", "AUTHORS"), ("Copying.txt", "Copying.txt")]:
            source = next((p for p in files if p.name == wanted), None)
            if source is not None:
                shutil.copy2(source, out_dir / dest_name)
        if not (out_dir / "Copying.txt").is_file():
            raise SystemExit("Stockfish archive did not contain Copying.txt")
    print(f"wrote {target} ({target.stat().st_size} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
