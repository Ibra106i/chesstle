#!/usr/bin/env python3
"""Download official Stockfish builds for one release platform.

Linux and macOS fetch the universal archive from release `sf_19`. Windows
fetches three per-microarchitecture builds from release `sf_18` so the app can
pick the fastest usable binary on the current CPU (AVX2+BMI2, SSE4.1+POPCNT,
or generic x86-64) and still run on older machines. Every download is checked
against the SHA-256 digest published by GitHub before extraction.

The extracted files live in an output directory named after the platform:

  stockfish (or stockfish-*.exe)
  AUTHORS
  Copying.txt
  SOURCE.txt   engine version, licence and upstream source link
"""

from __future__ import annotations

import argparse
import hashlib
import pathlib
import shutil
import stat
import sys
import tarfile
import tempfile
import urllib.request
import zipfile

PLATFORMS = {
    "linux-x86-64": {
        "tag": "sf_19",
        "kind": "tar.gz",
        "assets": [
            {
                "archive": "stockfish-linux-x86-64-universal.tar.gz",
                "exe": "stockfish",
                "sha256": "9defc0d4e55d49c65a6d042f3e571a39fcea499ade6dbe741b53b8c65e03611f",
            },
        ],
    },
    "windows-x86-64": {
        "tag": "sf_18",
        "kind": "zip",
        "assets": [
            {
                "archive": "stockfish-windows-x86-64-avx2.zip",
                "exe": "stockfish-avx2.exe",
                "sha256": "6f6c272ebd6ea594377715235c8a7326f75940ef4f4f856f45106028fe6ae900",
            },
            {
                "archive": "stockfish-windows-x86-64-sse41-popcnt.zip",
                "exe": "stockfish-sse41-popcnt.exe",
                "sha256": "f25830a4567e2bac843d029d3113e6e34ba0cd2f95b9c0bb49afc871fe722a10",
            },
            {
                "archive": "stockfish-windows-x86-64.zip",
                "exe": "stockfish-x86-64.exe",
                "sha256": "40cc975817e7eee270b03f354810d20956df565420d320f6dd37d454dc81a139",
            },
        ],
    },
    "macos-universal": {
        "tag": "sf_19",
        "kind": "tar.gz",
        "assets": [
            {
                "archive": "stockfish-macos-universal.tar.gz",
                "exe": "stockfish",
                "sha256": "a1f0e3bcc5a6927a11fe6fc8e54a779754645f3c2bae2cf13420fd1957adaa77",
            },
        ],
    },
}

SOURCE_URL = "https://github.com/official-stockfish/Stockfish"


def base_url(tag: str) -> str:
    return f"https://github.com/official-stockfish/Stockfish/releases/download/{tag}"


def download(url: str, dest: pathlib.Path) -> None:
    req = urllib.request.Request(url, headers={"User-Agent": "chesstle-release-builder"})
    with urllib.request.urlopen(req, timeout=300) as response, dest.open("wb") as fh:
        shutil.copyfileobj(response, fh)


def sha256_of(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def pick_binary(files: list[pathlib.Path], kind: str) -> pathlib.Path:
    candidates = []
    for path in files:
        name = path.name.lower()
        if path.is_dir():
            continue
        if name in {"authors", "copying.txt", "citation.cff"} or name.endswith(".md"):
            continue
        if name.endswith(".txt"):
            continue
        if kind == "zip":
            if not name.endswith(".exe"):
                continue
        else:
            if path.stat().st_size < 1024 * 1024:
                continue
        candidates.append(path)
    if not candidates:
        raise SystemExit("no Stockfish executable found in archive")
    candidates.sort(key=lambda p: -p.stat().st_size)
    return candidates[0]


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--platform", required=True, choices=sorted(PLATFORMS))
    parser.add_argument("--out-dir", required=True)
    args = parser.parse_args(argv)
    spec = PLATFORMS[args.platform]
    out_dir = pathlib.Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    licence_copied = False

    for asset in spec["assets"]:
        url = f"{base_url(spec['tag'])}/{asset['archive']}"
        print(f"fetching {url}")
        with tempfile.TemporaryDirectory() as tmp_name:
            tmp = pathlib.Path(tmp_name)
            archive = tmp / asset["archive"]
            download(url, archive)
            got = sha256_of(archive)
            if got.lower() != asset["sha256"].lower():
                raise SystemExit(
                    f"SHA-256 mismatch for {asset['archive']}: expected {asset['sha256']}, got {got}"
                )
            extract = tmp / "extract"
            extract.mkdir()
            if spec["kind"] == "tar.gz":
                with tarfile.open(archive, "r:gz") as tar:
                    tar.extractall(extract, filter="data")
            else:
                with zipfile.ZipFile(archive) as zf:
                    zf.extractall(extract)
            files = [p for p in extract.rglob("*") if p.is_file()]
            binary = pick_binary(files, spec["kind"])
            target = out_dir / asset["exe"]
            shutil.copy2(binary, target)
            target.chmod(target.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
            if not licence_copied:
                for wanted, dest_name in [("AUTHORS", "AUTHORS"), ("Copying.txt", "Copying.txt")]:
                    source = next((p for p in files if p.name == wanted), None)
                    if source is not None:
                        shutil.copy2(source, out_dir / dest_name)
                if not (out_dir / "Copying.txt").is_file():
                    raise SystemExit("Stockfish archive did not contain Copying.txt")
                licence_copied = True
            print(f"wrote {target} ({target.stat().st_size} bytes)")

    (out_dir / "SOURCE.txt").write_text(
        "Stockfish\n"
        f"Release tag: {spec['tag']}\n"
        f"Upstream source: {SOURCE_URL}\n"
        f"Release page: {SOURCE_URL}/releases/tag/{spec['tag']}\n"
        "Licensed under the GNU General Public License v3 (see Copying.txt).\n"
        "Builds bundled in this package:\n"
        + "".join(f"  - {asset['exe']} ({asset['archive']})\n" for asset in spec["assets"])
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
