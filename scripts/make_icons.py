#!/usr/bin/env python3
"""Regenerate the Chesstle app icons from the wordmark source image.

Reads assets/icons/brand-source.webp (or --source PATH), trims the off-white
margin around the lockup, centres it on a rounded-square canvas of the same
off-white (transparent outside the rounded corners) and writes the files the
packagers use:

  assets/icons/brand-1024.png   master (macOS .icns, future sizes)
  assets/icons/brand-256.png    Linux hicolor icon, AppImage icon, runtime icon
  assets/icons/brand.ico        Windows exe resource, NSIS installer, shortcuts

Run from the repository root:

  python3 scripts/make_icons.py
"""

from __future__ import annotations

import argparse
import pathlib
import sys

from PIL import Image, ImageDraw

ROOT = pathlib.Path(__file__).resolve().parent.parent
ICONS = ROOT / "assets" / "icons"

# Icon sizes packed into brand.ico: the same set the previous icon had.
ICO_SIZES = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
# Fraction of the square canvas the lockup spans horizontally.
LOCKUP_WIDTH_FRACTION = 0.86
# Corner radius of the rounded-square tile, as a fraction of the icon size.
CORNER_RADIUS_FRACTION = 0.2


def rounded_mask(size: int, radius_fraction: float, supersample: int = 8) -> Image.Image:
    """Anti-aliased rounded-square alpha mask (L mode); corners become transparent."""
    big = size * supersample
    radius = round(big * radius_fraction)
    mask = Image.new("L", (big, big), 0)
    ImageDraw.Draw(mask).rounded_rectangle(
        (0, 0, big - 1, big - 1), radius=radius, fill=255
    )
    return mask.resize((size, size), Image.LANCZOS)


def content_bbox(im: Image.Image, threshold: int = 48) -> tuple[int, int, int, int]:
    """Bounding box of everything that is not the flat background colour."""
    rgb = im.convert("RGB")
    w, h = rgb.size
    px = rgb.load()
    corners = [px[0, 0], px[w - 1, 0], px[0, h - 1], px[w - 1, h - 1]]
    bg = tuple(sorted(c[i] for c in corners)[len(corners) // 2] for i in range(3))
    min_x, min_y, max_x, max_y = w, h, -1, -1
    for y in range(h):
        for x in range(w):
            r, g, b = px[x, y]
            if abs(r - bg[0]) + abs(g - bg[1]) + abs(b - bg[2]) > threshold:
                if x < min_x:
                    min_x = x
                if x > max_x:
                    max_x = x
                if y < min_y:
                    min_y = y
                if y > max_y:
                    max_y = y
    if max_x < 0:
        raise SystemExit("source image appears to be blank")
    return min_x, min_y, max_x + 1, max_y + 1


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--source",
        default=str(ICONS / "brand-source.webp"),
        help="wordmark source image (webp/png)",
    )
    parser.add_argument(
        "--size", type=int, default=1024, help="master canvas size in pixels"
    )
    args = parser.parse_args(argv)

    src = Image.open(args.source).convert("RGBA")
    w, h = src.size
    px = src.load()
    corners = [px[0, 0], px[w - 1, 0], px[0, h - 1], px[w - 1, h - 1]]
    bg = tuple(sorted(c[i] for c in corners)[len(corners) // 2] for i in range(3)) + (255,)

    box = content_bbox(src)
    lockup = src.crop(box)
    lw, lh = lockup.size
    print(f"source {src.size}, content box {box}, lockup {lw}x{lh}")

    size = args.size
    target_w = round(size * LOCKUP_WIDTH_FRACTION)
    target_h = max(1, round(lh * target_w / lw))
    resized = lockup.resize((target_w, target_h), Image.LANCZOS)

    master = Image.new("RGBA", (size, size), bg)
    master.alpha_composite(resized, ((size - target_w) // 2, (size - target_h) // 2))
    master.putalpha(rounded_mask(size, CORNER_RADIUS_FRACTION))
    master.save(ICONS / "brand-1024.png", optimize=True)

    master.resize((256, 256), Image.LANCZOS).save(ICONS / "brand-256.png", optimize=True)

    # ICO frames are resampled from the master so every size matches.
    ico_frames = [master.resize(s, Image.LANCZOS) for s in ICO_SIZES]
    ico_frames[-1].save(
        ICONS / "brand.ico",
        format="ICO",
        sizes=ICO_SIZES,
        append_images=ico_frames[:-1],
    )
    print("wrote brand-1024.png, brand-256.png, brand.ico")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
