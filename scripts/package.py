#!/usr/bin/env python3
"""Build Chesstle release artefacts for one platform.

The staged application directory holds the binary, the bundled Stockfish
engine(s) for the target platform (Stockfish 19 on Linux/macOS; three
microarchitecture variants from Stockfish 18 on Windows), the starter opening
and puzzle packs, the font, piece and icon assets, VERSION and the build-time
generated THIRD-PARTY-NOTICES.txt. Format builders then wrap that directory:

  linux   portable (.tar.gz), deb, appimage
  windows portable zip, NSIS installer (per-user, no admin)
  macos   app (.app bundle), dmg (needs hdiutil on macOS)
"""

from __future__ import annotations

import argparse
import os
import pathlib
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import urllib.request
import zipfile

try:
    import tomllib
except ModuleNotFoundError:  # Python 3.10 (the Ubuntu 22.04 release runner)
    import tomli as tomllib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import make_notices  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent

PLATFORMS = {
    "linux": {
        "engine_dir": "linux-x86-64",
        "exe": "chess-trainer",
        "engine_exe": "stockfish",
        "formats": ["portable", "deb", "appimage"],
        "arch": "amd64",
    },
    "windows": {
        "engine_dir": "windows-x86-64",
        "exe": "chess-trainer.exe",
        "engine_exe": "stockfish.exe",
        "required_engines": [
            "stockfish-avx2.exe",
            "stockfish-sse41-popcnt.exe",
            "stockfish-x86-64.exe",
        ],
        "formats": ["zip", "installer"],
        "arch": "x86_64",
    },
    "macos": {
        "engine_dir": "macos-universal",
        "exe": "chess-trainer",
        "engine_exe": "stockfish",
        "formats": ["app", "dmg"],
        "arch": "universal",
    },
}


def cargo_version() -> str:
    data = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    return data["package"]["version"]


def git_sha() -> str | None:
    try:
        out = subprocess.run(
            ["git", "rev-parse", "--short=7", "HEAD"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError:
        return None
    if out.returncode != 0:
        return None
    sha = out.stdout.strip()
    return sha or None


def resolve_stamp(explicit: str) -> str:
    if explicit.strip():
        return explicit.strip()
    env = os.environ.get("CHESSTLE_VERSION_STAMP", "").strip()
    if env:
        return env
    version = cargo_version()
    sha = git_sha()
    return f"{version}+{sha}" if sha else version


def copy_runtime_assets(stage: pathlib.Path, platform: str, engine_dir: pathlib.Path) -> None:
    spec = PLATFORMS[platform]
    assets = stage / "assets"
    assets.mkdir(parents=True, exist_ok=True)
    for name in ["openings", "puzzles", "fonts", "pieces", "icons"]:
        src = ROOT / "assets" / name
        if not src.is_dir():
            raise SystemExit(f"missing bundled asset directory: {src}")
        shutil.copytree(src, assets / name)
    required = spec.get("required_engines") or [spec["engine_exe"]]
    missing = [name for name in required if not (engine_dir / name).is_file()]
    if missing:
        raise SystemExit(
            f"missing bundled engine for {platform}: {', '.join(missing)} (looked in {engine_dir})"
        )
    if platform == "windows" and not (engine_dir / "Copying.txt").is_file():
        raise SystemExit(f"missing Stockfish licence in {engine_dir}: Copying.txt")
    dest_engine = assets / "engine" / spec["engine_dir"]
    dest_engine.mkdir(parents=True, exist_ok=True)
    for item in sorted(engine_dir.iterdir()):
        if item.is_file():
            shutil.copy2(item, dest_engine / item.name)
    for name in required:
        staged_engine = dest_engine / name
        mode = staged_engine.stat().st_mode
        staged_engine.chmod(mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def stage_app(
    platform: str,
    binary: pathlib.Path,
    engine_dir: pathlib.Path,
    stage: pathlib.Path,
    stamp: str,
) -> pathlib.Path:
    spec = PLATFORMS[platform]
    if not binary.is_file():
        raise SystemExit(f"missing binary: {binary}")
    if stage.exists():
        shutil.rmtree(stage)
    stage.mkdir(parents=True)
    target_bin = stage / spec["exe"]
    shutil.copy2(binary, target_bin)
    target_bin.chmod(target_bin.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    copy_runtime_assets(stage, platform, engine_dir)
    for name in ["LICENSE", "THIRD-PARTY.md"]:
        shutil.copy2(ROOT / name, stage / name)
    (stage / "content").mkdir()
    shutil.copy2(ROOT / "content" / "README.md", stage / "content" / "README.md")
    version = cargo_version()
    (stage / "VERSION").write_text(
        f"Chesstle {stamp}\nversion={version}\nplatform={platform}\n",
        encoding="utf-8",
    )
    notices = make_notices.render(stamp, [engine_dir])
    (stage / "THIRD-PARTY-NOTICES.txt").write_text(notices, encoding="utf-8")
    return stage


def make_tar_gz(src: pathlib.Path, archive: pathlib.Path) -> None:
    archive.parent.mkdir(parents=True, exist_ok=True)
    with tarfile.open(archive, "w:gz") as tar:
        tar.add(src, arcname=src.name)


def make_zip(src: pathlib.Path, archive: pathlib.Path) -> None:
    archive.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as zf:
        for path in sorted(src.rglob("*")):
            arc = path.relative_to(src.parent).as_posix()
            if path.is_dir():
                continue
            info = zipfile.ZipInfo.from_file(path, arc)
            if path.suffix in {".png"} and path.stat().st_size > 512:
                # Keep already compressed images near their original size.
                info.compress_type = zipfile.ZIP_STORED
            else:
                info.compress_type = zipfile.ZIP_DEFLATED
            with path.open("rb") as fh:
                zf.writestr(info, fh.read())


def build_portable(stage: pathlib.Path, out_dir: pathlib.Path, stamp: str, platform: str) -> pathlib.Path:
    ext = "zip" if platform == "windows" else "tar.gz"
    path = out_dir / f"Chesstle-{stamp}-{platform}-{PLATFORMS[platform]['arch']}.{ext}"
    if platform == "windows":
        make_zip(stage, path)
    else:
        make_tar_gz(stage, path)
    return path


def md5sums_for(root: pathlib.Path) -> str:
    import hashlib

    lines = []
    for path in sorted(root.rglob("*")):
        if not path.is_file() or path.is_symlink():
            continue
        rel = path.relative_to(root).as_posix()
        if rel.startswith("DEBIAN/"):
            continue
        digest = hashlib.md5(path.read_bytes()).hexdigest()
        lines.append(f"{digest}  {rel}")
    return "\n".join(lines) + "\n"


def build_deb(stage: pathlib.Path, out_dir: pathlib.Path, stamp: str) -> pathlib.Path:
    version = stamp.split("+", 1)[0]
    version = re.sub(r"[^A-Za-z0-9.+~-]", ".", version) or cargo_version()
    arch = "amd64"
    email = "maintainers@chesstle.invalid"
    pkg = out_dir / f"chesstle_{version}_{arch}.deb"
    if shutil.which("dpkg-deb") is None:
        raise SystemExit("dpkg-deb is required to build the deb package")
    deb_root = out_dir / f"deb-root-{arch}"
    if deb_root.exists():
        shutil.rmtree(deb_root)
    lib_dir = deb_root / "usr" / "lib" / "chesstle"
    shutil.copytree(stage, lib_dir)
    (deb_root / "usr" / "bin").mkdir(parents=True)
    link = deb_root / "usr" / "bin" / "chesstle"
    link.symlink_to("../lib/chesstle/chess-trainer")
    app_dir = deb_root / "usr" / "share" / "applications"
    app_dir.mkdir(parents=True)
    (app_dir / "chesstle.desktop").write_text(
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Name=Chesstle\n"
        "Comment=Local desktop chess trainer\n"
        "Exec=chesstle\n"
        "Icon=chesstle\n"
        "StartupWMClass=chesstle\n"
        "Terminal=false\n"
        "Categories=Game;BoardGame;\n",
        encoding="utf-8",
    )
    icon_dir = deb_root / "usr" / "share" / "icons" / "hicolor" / "256x256" / "apps"
    icon_dir.mkdir(parents=True)
    shutil.copy2(ROOT / "assets" / "icons" / "brand-256.png", icon_dir / "chesstle.png")
    total_kb = sum(
        p.stat().st_size for p in deb_root.rglob("*") if p.is_file() and not p.is_symlink()
    ) // 1024
    control_dir = deb_root / "DEBIAN"
    control_dir.mkdir()
    (control_dir / "control").write_text(
        f"Package: chesstle\n"
        f"Version: {version}\n"
        f"Section: games\n"
        f"Priority: optional\n"
        f"Architecture: {arch}\n"
        f"Maintainer: Chesstle <{email}>\n"
        f"Installed-Size: {total_kb}\n"
        f"Depends: libc6, libgcc-s1, libgl1, libgtk-3-0, libx11-6, libxcursor1, libxi6, "
        f"libxrandr2, libxinerama1, libxkbcommon0, libwayland-client0\n"
        f"Description: Local desktop chess trainer\n"
        f" Chesstle combines live games with a Stockfish coach, game review,\n"
        f" puzzles, openings, endgames and a daily plan. Bundles Stockfish 19 and\n"
        f" an offline starter content pack.\n",
        encoding="utf-8",
    )
    (control_dir / "md5sums").write_text(md5sums_for(deb_root), encoding="utf-8")
    (control_dir / "control").chmod(0o644)
    subprocess.run(
        ["dpkg-deb", "--root-owner-group", "--build", str(deb_root), str(pkg)],
        check=True,
    )
    shutil.rmtree(deb_root)
    return pkg


def appdir_for_linux(stage: pathlib.Path, out_dir: pathlib.Path) -> pathlib.Path:
    appdir = out_dir / "Chesstle.AppDir"
    if appdir.exists():
        shutil.rmtree(appdir)
    shutil.copytree(stage, appdir)
    shutil.copy2(ROOT / "assets" / "icons" / "brand-256.png", appdir / "chesstle.png")
    dir_icon = appdir / ".DirIcon"
    if dir_icon.exists() or dir_icon.is_symlink():
        dir_icon.unlink()
    dir_icon.symlink_to("chesstle.png")
    (appdir / "chesstle.desktop").write_text(
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Name=Chesstle\n"
        "Comment=Local desktop chess trainer\n"
        "Exec=chess-trainer\n"
        "Icon=chesstle\n"
        "StartupWMClass=chess-trainer\n"
        "Terminal=false\n"
        "Categories=Game;BoardGame;\n",
        encoding="utf-8",
    )
    apprun = appdir / "AppRun"
    apprun.write_text(
        "#!/bin/sh\n"
        'HERE="$(dirname "$(readlink -f "$0")")"\n'
        'exec "$HERE/chess-trainer" "$@"\n',
        encoding="utf-8",
    )
    apprun.chmod(0o755)
    return appdir


def build_appimage(
    stage: pathlib.Path, out_dir: pathlib.Path, stamp: str, tool: str | None
) -> pathlib.Path:
    appdir = appdir_for_linux(stage, out_dir)
    candidates = [tool, os.environ.get("APPIMAGETOOL"), shutil.which("appimagetool")]
    found = next((c for c in candidates if c and pathlib.Path(c).is_file()), None)
    if found is None:
        raise SystemExit(
            "appimagetool not found; pass --appimagetool PATH or set APPIMAGETOOL"
        )
    output = out_dir / f"Chesstle-{stamp}-linux-x86_64.AppImage"
    env = dict(os.environ)
    env["ARCH"] = "x86_64"
    env.setdefault("APPIMAGE_EXTRACT_AND_RUN", "1")
    pathlib.Path(found).chmod(0o755)
    subprocess.run(
        [found, "--no-appstream", str(appdir), str(output)],
        check=True,
        env=env,
    )
    return output


def make_icns(png: pathlib.Path, icns_path: pathlib.Path) -> None:
    iconutil = shutil.which("iconutil")
    sips = shutil.which("sips")
    if not iconutil or not sips:
        return
    iconset = icns_path.parent / "Chesstle.iconset"
    if iconset.exists():
        shutil.rmtree(iconset)
    iconset.mkdir(parents=True)
    sizes = [
        ("icon_16x16.png", 16),
        ("icon_16x16@2x.png", 32),
        ("icon_32x32.png", 32),
        ("icon_32x32@2x.png", 64),
        ("icon_128x128.png", 128),
        ("icon_128x128@2x.png", 256),
        ("icon_256x256.png", 256),
        ("icon_256x256@2x.png", 512),
        ("icon_512x512.png", 512),
        ("icon_512x512@2x.png", 1024),
    ]
    for name, px in sizes:
        subprocess.run(
            [sips, "-z", str(px), str(px), str(png), "--out", str(iconset / name)],
            check=True,
            capture_output=True,
        )
    subprocess.run([iconutil, "-c", "icns", str(iconset), "-o", str(icns_path)], check=True)
    shutil.rmtree(iconset)


def build_app_bundle(stage: pathlib.Path, out_dir: pathlib.Path, stamp: str) -> pathlib.Path:
    app = out_dir / "Chesstle.app"
    if app.exists():
        shutil.rmtree(app)
    contents = app / "Contents"
    macos = contents / "MacOS"
    resources = contents / "Resources"
    macos.mkdir(parents=True)
    resources.mkdir(parents=True)
    # Assets live next to the executable so runtime asset discovery finds them.
    for item in stage.iterdir():
        if item.is_dir():
            shutil.copytree(item, macos / item.name)
        else:
            shutil.copy2(item, macos / item.name)
    version = stamp.split("+", 1)[0]
    (contents / "Info.plist").write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" '
        '"http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n'
        "<plist version=\"1.0\">\n<dict>\n"
        "  <key>CFBundleName</key><string>Chesstle</string>\n"
        "  <key>CFBundleDisplayName</key><string>Chesstle</string>\n"
        "  <key>CFBundleIdentifier</key><string>org.chesstle.app</string>\n"
        f"  <key>CFBundleVersion</key><string>{version}</string>\n"
        f"  <key>CFBundleShortVersionString</key><string>{version}</string>\n"
        "  <key>CFBundleExecutable</key><string>chess-trainer</string>\n"
        "  <key>CFBundlePackageType</key><string>APPL</string>\n"
        "  <key>CFBundleIconFile</key><string>Chesstle</string>\n"
        "  <key>LSMinimumSystemVersion</key><string>11.0</string>\n"
        "  <key>NSHighResolutionCapable</key><true/>\n"
        "</dict>\n</plist>\n",
        encoding="utf-8",
    )
    icns_source = ROOT / "assets" / "icons" / "brand-1024.png"
    if not icns_source.is_file():
        icns_source = ROOT / "assets" / "icons" / "brand-256.png"
    make_icns(icns_source, resources / "Chesstle.icns")
    return app


def build_dmg(app: pathlib.Path, out_dir: pathlib.Path, stamp: str) -> pathlib.Path:
    hdiutil = shutil.which("hdiutil")
    if not hdiutil:
        raise SystemExit("hdiutil is required to build the macOS dmg; run on macOS")
    dmg = out_dir / f"Chesstle-{stamp}-macos-universal.dmg"
    stage_dir = out_dir / "dmg-stage"
    if stage_dir.exists():
        shutil.rmtree(stage_dir)
    stage_dir.mkdir()
    # Copy the bundle so the stage can be thrown away after hdiutil finishes.
    subprocess.run(["cp", "-R", str(app), str(stage_dir / "Chesstle.app")], check=True)
    (stage_dir / "Applications").symlink_to("/Applications")
    subprocess.run(
        [
            hdiutil,
            "create",
            "-volname",
            "Chesstle",
            "-srcfolder",
            str(stage_dir),
            "-ov",
            "-format",
            "UDZO",
            str(dmg),
        ],
        check=True,
    )
    shutil.rmtree(stage_dir)
    return dmg


def find_makensis() -> str | None:
    env = os.environ.get("MAKENSIS")
    if env and pathlib.Path(env).is_file():
        return env
    for name in ["makensis", "makensis.exe", "makensis"]:
        found = shutil.which(name)
        if found:
            return found
    for base in [
        pathlib.Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)")),
        pathlib.Path(os.environ.get("ProgramFiles", r"C:\Program Files")),
    ]:
        for sub in ["NSIS\\makensis.exe", "NSIS\\Bin\\makensis.exe"]:
            candidate = base / sub
            if candidate.is_file():
                return str(candidate)
    return None


def numeric_version(version: str) -> str:
    parts = [int(p) for p in re.findall(r"\d+", version)[:4]]
    while len(parts) < 4:
        parts.append(0)
    return ".".join(str(p) for p in parts)


def build_installer(stage: pathlib.Path, out_dir: pathlib.Path, stamp: str) -> pathlib.Path:
    makensis = find_makensis()
    if makensis is None:
        raise SystemExit(
            "NSIS (makensis) not found; install NSIS, set MAKENSIS, or build the zip only"
        )
    version = stamp.split("+", 1)[0]
    base_name = f"Chesstle-{version}-windows-x86-64-setup"
    nsi = ROOT / "packaging" / "windows" / "chesstle.nsi"
    cmd = [
        makensis,
        "/V2",
        f"/DAppVersion={version}",
        f"/DNumericVersion={numeric_version(version)}",
        f"/DSourceDir={stage.resolve()}",
        f"/DOutputDir={out_dir.resolve()}",
        f"/DOutputBaseFilename={base_name}",
        f"/DIconFile={(ROOT / 'assets' / 'icons' / 'brand.ico').resolve()}",
        str(nsi),
    ]
    subprocess.run(cmd, check=True)
    exe = out_dir / f"{base_name}.exe"
    if not exe.is_file():
        raise SystemExit(f"NSIS did not produce {exe}")
    return exe


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--platform", required=True, choices=sorted(PLATFORMS))
    parser.add_argument("--binary", required=True, help="path to the release binary")
    parser.add_argument(
        "--engine-dir",
        required=True,
        help="directory holding the target Stockfish binary and its AUTHORS/Copying.txt",
    )
    parser.add_argument("--out", required=True, help="output directory")
    parser.add_argument(
        "--formats",
        default="",
        help="comma separated formats; default is every format for the platform",
    )
    parser.add_argument(
        "--stamp",
        default="",
        help="version stamp; defaults to CHESSTLE_VERSION_STAMP or <version>+<git sha>",
    )
    parser.add_argument("--appimagetool", default="", help="path to appimagetool")
    args = parser.parse_args(argv)

    platform = args.platform
    spec = PLATFORMS[platform]
    formats = [f.strip() for f in args.formats.split(",") if f.strip()]
    if not formats:
        formats = list(spec["formats"])
    allowed = set(spec["formats"])
    for fmt in formats:
        if fmt not in allowed:
            parser.error(f"format {fmt!r} is not valid for {platform}; choose from {sorted(allowed)}")

    stamp = resolve_stamp(args.stamp)
    out_dir = pathlib.Path(args.out).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    stage = out_dir / platform / "Chesstle"
    stage_app(
        platform,
        pathlib.Path(args.binary).resolve(),
        pathlib.Path(args.engine_dir).resolve(),
        stage,
        stamp,
    )
    print(f"staged {stage} ({stamp})")

    artefacts: list[pathlib.Path] = []
    for fmt in formats:
        if fmt == "portable":
            artefacts.append(build_portable(stage, out_dir / platform, stamp, platform))
        elif fmt == "zip":
            artefacts.append(build_portable(stage, out_dir / platform, stamp, platform))
        elif fmt == "deb":
            artefacts.append(build_deb(stage, out_dir / platform, stamp))
        elif fmt == "appimage":
            artefacts.append(
                build_appimage(stage, out_dir / platform, stamp, args.appimagetool or None)
            )
        elif fmt == "app":
            artefacts.append(build_app_bundle(stage, out_dir / platform, stamp))
        elif fmt == "dmg":
            app = build_app_bundle(stage, out_dir / platform, stamp)
            artefacts.append(build_dmg(app, out_dir / platform, stamp))
        elif fmt == "installer":
            artefacts.append(build_installer(stage, out_dir / platform, stamp))
        else:
            raise SystemExit(f"unknown format {fmt}")
    for path in artefacts:
        if path.is_file():
            print(f"built {path} ({path.stat().st_size} bytes)")
        else:
            print(f"built {path} (directory)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
