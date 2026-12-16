#!/usr/bin/env python3
"""Design lint for Chesstle.

Checks the visual-QA rules that are mechanically verifiable:

  * pictographs/emoji in UI code, bot data, README and docs
  * U+2014 em dashes anywhere in source, README or docs
  * pure-white surfaces/text (#FFFFFF / Color32::WHITE) in UI source
  * gradient, glow and sheen helpers (new helpers need an allow-list entry)
  * drop-shadow helpers (Shadow::NONE is the only permitted shadow use)
  * tick/check glyph bullets and sparkle/magic-wand copy
  * hover tween calls
  * neon tokens: HSV saturation >= 0.80 and value >= 0.85
  * corner radii outside the 0/2/4/6/8 px scale
  * an explicit native window clear colour tied to the theme background

Exit code 1 when any check fails; exit code 0 when clean. En dash sentence
use is reported as a warning (not a failure) so copy review can catch it.
"""

from __future__ import annotations

import colorsys
import pathlib
import re
import sys
import unicodedata

ROOT = pathlib.Path(__file__).resolve().parent.parent

# New gradient/glow/sheen helper names must be added here after review.
# Pattern 1 forbids gradients on large surfaces, buttons and text; the shipped
# UI therefore has no gradient helpers at all.
ALLOWED_GRADIENT_HELPERS: set[str] = set()

TICK_GLYPHS = "\u2713\u2714\u2611\u2705\u2717\u2718\u2715"
SPARKLE_GLYPHS = "\u2728\u2726\u2727\U0001fa84\U0001f4ab\u2b50\U0001f31f"
EM_DASH = "\u2014"
EN_DASH = "\u2013"
RADIUS_SCALE = {0, 2, 4, 6, 8}


def pictograph(ch: str) -> bool:
    cp = ord(ch)
    if cp in (0xFE0F, 0x200D):
        return True
    ranges = [
        (0x1F000, 0x1FAFF),  # emoji, pictographs, symbols
        (0x2300, 0x23FF),  # media/technical symbols (timers, previous/next)
        (0x2190, 0x21FF),  # arrows (->, swap, flip)
        (0x25A0, 0x25FF),  # geometric shapes (play, half-circle)
        (0x2600, 0x27BF),  # misc symbols + dingbats (star, check)
        (0x2B00, 0x2BFF),  # misc symbols and arrows
        (0x2654, 0x265F),  # chess glyphs; bundled fonts do not render them
    ]
    return any(lo <= cp <= hi for lo, hi in ranges)


def unicode_name(ch: str) -> str:
    try:
        return unicodedata.name(ch)
    except ValueError:
        return "UNKNOWN"


def code_files() -> list[pathlib.Path]:
    return sorted((ROOT / "src").rglob("*.rs"))


def doc_files() -> list[pathlib.Path]:
    files = [ROOT / "README.md"]
    docs = ROOT / "docs"
    if docs.is_dir():
        files.extend(sorted(docs.rglob("*.md")))
    return [p for p in files if p.is_file()]


def rel(path: pathlib.Path) -> str:
    return str(path.relative_to(ROOT))


def is_comment(line: str) -> bool:
    return line.lstrip().startswith("//")


def _strip_strings(line: str) -> str:
    return re.sub(r'"(?:\\.|[^"\\])*"', '""', line)


def scan_lines(path: pathlib.Path):
    """Yield (line_number, line), skipping Rust `#[cfg(test)] mod` blocks.

    Test modules intentionally contain fixtures and assertions with shapes,
    literals and helper colours that are not shipped UI. Other `#[cfg(test)]`
    annotations on small helpers are left in place so their code still has to
    pass the production rules.
    """
    text = path.read_text(encoding="utf-8", errors="replace")
    lines = text.splitlines()
    if path.suffix != ".rs":
        return list(enumerate(lines, 1))
    kept: list[tuple[int, str]] = []
    skip_depth: int | None = None
    i = 0
    while i < len(lines):
        line = lines[i]
        if skip_depth is not None:
            bare = _strip_strings(line)
            skip_depth += bare.count("{") - bare.count("}")
            i += 1
            if skip_depth <= 0:
                skip_depth = None
            continue
        if line.strip() == "#[cfg(test)]":
            j = i + 1
            while j < len(lines) and lines[j].strip().startswith("#["):
                j += 1
            if j < len(lines) and re.match(r"\s*(?:pub\s+)?mod\s+\w+", lines[j]):
                skip_depth = 0
                i += 1
                continue
        kept.append((i + 1, line))
        i += 1
    return kept


class Report:
    def __init__(self) -> None:
        self.sections: list[tuple[str, list[str], bool]] = []

    def add(self, name: str, hits: list[str], failure: bool = True) -> None:
        self.sections.append((name, hits, failure))

    def failed(self) -> bool:
        return any(failure and hits for _, hits, failure in self.sections)

    def render(self) -> str:
        lines: list[str] = []
        total = 0
        for name, hits, failure in self.sections:
            status = "FAIL" if hits and failure else "PASS"
            if hits and not failure:
                status = "WARN"
            lines.append(f"[{status}] {name}: {len(hits)}")
            for hit in hits[:80]:
                lines.append(f"    {hit}")
            if len(hits) > 80:
                lines.append(f"    ... and {len(hits) - 80} more")
            if hits and failure:
                total += len(hits)
        lines.append("")
        lines.append(f"TOTAL FAILURES: {total}")
        return "\n".join(lines)


def check_pictographs(rep: Report) -> None:
    hits: list[str] = []
    for path in code_files():
        for n, line in scan_lines(path):
            if is_comment(line):
                continue
            for ch in line:
                if ord(ch) > 127 and pictograph(ch):
                    hits.append(f"{rel(path)}:{n}: U+{ord(ch):04X} {ch!r} {unicode_name(ch)}")
                    break
    for path in doc_files():
        for n, line in scan_lines(path):
            for ch in line:
                if ord(ch) > 127 and pictograph(ch):
                    hits.append(f"{rel(path)}:{n}: U+{ord(ch):04X} {ch!r} {unicode_name(ch)}")
                    break
    rep.add("emoji and pictographs", hits)


def check_em_dash(rep: Report) -> None:
    hits: list[str] = []
    for path in code_files() + doc_files():
        for n, line in scan_lines(path):
            if EM_DASH in line:
                hits.append(f"{rel(path)}:{n}: {line.strip()[:110]}")
    rep.add("U+2014 em dash", hits)


def check_en_dash(rep: Report) -> None:
    hits: list[str] = []
    for path in code_files() + doc_files():
        for n, line in scan_lines(path):
            if EN_DASH not in line:
                continue
            stripped = line.strip()
            if path.suffix == ".rs" and is_comment(line):
                continue
            # Ranges like 16-32 are fine; sentence punctuation is not.
            sentence = re.search(rf"\s{EN_DASH}\s", stripped)
            label = "sentence use" if sentence else "range/compound"
            hits.append(f"{rel(path)}:{n} ({label}): {stripped[:100]}")
    rep.add("en dash flag (warning)", hits, failure=False)


def check_white(rep: Report) -> None:
    patterns = [
        re.compile(r"Color32::WHITE"),
        re.compile(r"from_rgb\(\s*255\s*,\s*255\s*,\s*255\s*\)"),
        re.compile(r"from_rgba(?:_unmultiplied)?\(\s*255\s*,\s*255\s*,\s*255"),
        re.compile(r"#FFFFFF|#ffffff"),
        re.compile(r"0xFF\s*,\s*0xFF\s*,\s*0xFF"),
    ]
    hits: list[str] = []
    for path in code_files():
        for n, line in scan_lines(path):
            if is_comment(line):
                continue
            if any(p.search(line) for p in patterns):
                hits.append(f"{rel(path)}:{n}: {line.strip()[:110]}")
    rep.add("pure white surface/text (#FFFFFF)", hits)


def check_gradients(rep: Report) -> None:
    def_re = re.compile(r"\bfn\s+(\w*(?:gradient|glow|sheen)\w*)\s*\(")
    mesh_re = re.compile(r"Shape::Mesh|\bMesh::")
    hits: list[str] = []
    for path in code_files() + doc_files():
        if path.suffix != ".rs":
            continue
        for n, line in scan_lines(path):
            if is_comment(line):
                continue
            for m in def_re.finditer(line):
                name = m.group(1)
                if name not in ALLOWED_GRADIENT_HELPERS:
                    hits.append(f"{rel(path)}:{n}: gradient helper `{name}` is not allow-listed")
            if mesh_re.search(line):
                hits.append(f"{rel(path)}:{n}: custom gradient mesh: {line.strip()[:100]}")
    rep.add("gradients/glow/sheen helpers", hits)


def check_shadows(rep: Report) -> None:
    def_re = re.compile(r"\bfn\s+(\w*shadow\w*)\s*\(")
    shadow_re = re.compile(r"Shadow::(?!NONE\b)\w+|\.shadow\(")
    hits: list[str] = []
    for path in code_files():
        for n, line in scan_lines(path):
            if is_comment(line):
                continue
            if def_re.search(line):
                hits.append(f"{rel(path)}:{n}: shadow helper: {line.strip()[:100]}")
            elif shadow_re.search(line):
                hits.append(f"{rel(path)}:{n}: shadow use: {line.strip()[:100]}")
    rep.add("drop-shadow helpers", hits)


def check_tick_glyphs(rep: Report) -> None:
    hits: list[str] = []
    for path in code_files() + doc_files():
        for n, line in scan_lines(path):
            if any(ch in TICK_GLYPHS for ch in line) and not is_comment(line):
                hits.append(f"{rel(path)}:{n}: {line.strip()[:100]}")
    rep.add("tick/check glyph bullets", hits)


def check_sparkles(rep: Report) -> None:
    spark_re = re.compile(r"sparkle|magic[ -]?wand|ai[ -]?magic|\bwand\b", re.IGNORECASE)
    hits: list[str] = []
    for path in code_files() + doc_files():
        for n, line in scan_lines(path):
            if not is_comment(line) and any(ch in SPARKLE_GLYPHS for ch in line):
                hits.append(f"{rel(path)}:{n}: sparkle glyph: {line.strip()[:100]}")
            elif (
                spark_re.search(line)
                and not line.strip().startswith("//")
                and not (
                    path.suffix == ".md"
                    and line.lstrip().startswith(("|", "[PASS]", "[FAIL]", "[WARN]"))
                )
            ):
                hits.append(f"{rel(path)}:{n}: magic/sparkle copy: {line.strip()[:100]}")
    rep.add("sparkle/magic-wand glyphs and copy", hits)


def check_hover_tween(rep: Report) -> None:
    tween_re = re.compile(
        r"\b(?:hover_tween|animate_bool_responsive|animate_bool|animate_value_with_time|tween_\w+)\s*\("
    )
    hits: list[str] = []
    for path in code_files():
        if not (rel(path).startswith("src/ui") or rel(path).startswith("src/app")):
            continue
        for n, line in scan_lines(path):
            if is_comment(line):
                continue
            if tween_re.search(line):
                hits.append(f"{rel(path)}:{n}: {line.strip()[:110]}")
    rep.add("hover tween calls", hits)


def check_clear_color(rep: Report) -> None:
    app_mod = ROOT / "src/app/mod.rs"
    text = app_mod.read_text(encoding="utf-8", errors="replace")
    has_impl = "fn clear_color" in text
    # eframe's default clear colour is a translucent grey; the app must set it
    # to the active theme background instead.
    uses_theme_bg = bool(
        re.search(r"fn\s+clear_color[\s\S]{0,300}?theme\(\)\.bg\.c\(\)", text)
    )
    hits: list[str] = []
    if not has_impl:
        hits.append("src/app/mod.rs: eframe::App has no clear_color override")
    elif not uses_theme_bg:
        hits.append("src/app/mod.rs: clear_color is not derived from theme().bg")
    rep.add("native window clear_color", hits)


def parse_numeric(token: str) -> int:
    token = token.strip()
    return int(token, 0)


def check_neon_tokens(rep: Report) -> None:
    files = [ROOT / "src/theme/mod.rs", ROOT / "src/review/mod.rs"]
    triple_re = re.compile(
        r"(?:rgb|class)\(\s*\(?\s*(0x[0-9A-Fa-f]+|\d+)\s*,\s*(0x[0-9A-Fa-f]+|\d+)\s*,\s*(0x[0-9A-Fa-f]+|\d+)"
    )
    bracket_re = re.compile(
        r"\[\s*(0x[0-9A-Fa-f]{2})\s*,\s*(0x[0-9A-Fa-f]{2})\s*,\s*(0x[0-9A-Fa-f]{2})\s*\]"
    )
    hits: list[str] = []
    for path in files:
        text = path.read_text(encoding="utf-8", errors="replace")
        for m in list(triple_re.finditer(text)) + list(bracket_re.finditer(text)):
            try:
                r, g, b = (parse_numeric(x) for x in m.groups())
            except ValueError:
                continue
            if not all(0 <= v <= 255 for v in (r, g, b)):
                continue
            _h, s, v = colorsys.rgb_to_hsv(r / 255.0, g / 255.0, b / 255.0)
            if s >= 0.80 and v >= 0.85:
                line = text.count("\n", 0, m.start()) + 1
                hits.append(
                    f"{rel(path)}:{line}: RGB({r},{g},{b}) sat={s:.3f} val={v:.3f}"
                )
    rep.add("neon tokens (HSV sat>=0.80 & val>=0.85)", hits)


def check_radius(rep: Report) -> None:
    literal_re = re.compile(r"CornerRadius::same\((\d+)\)")
    theme_re = re.compile(r"\bradius:\s*(\d+(?:\.\d+)?)")
    hits: list[str] = []
    for path in code_files():
        for n, line in scan_lines(path):
            if is_comment(line):
                continue
            # Test modules may assert intermediate values; skip those.
            if "#[cfg(test)]" in line or "lint-allow: toggle capsule" in line:
                continue
            for m in literal_re.finditer(line):
                value = int(m.group(1))
                if value not in RADIUS_SCALE:
                    hits.append(
                        f"{rel(path)}:{n}: CornerRadius::same({value}) outside scale 0/2/4/6/8"
                    )
            if rel(path) == "src/theme/mod.rs":
                for m in theme_re.finditer(line):
                    value = float(m.group(1))
                    if value not in {0.0, 2.0, 4.0, 6.0, 8.0}:
                        hits.append(
                            f"{rel(path)}:{n}: theme radius token {value} outside scale 0/2/4/6/8"
                        )
    rep.add("corner radius scale 0/2/4/6/8", hits)


def main() -> int:
    rep = Report()
    check_pictographs(rep)
    check_em_dash(rep)
    check_en_dash(rep)
    check_white(rep)
    check_gradients(rep)
    check_shadows(rep)
    check_tick_glyphs(rep)
    check_sparkles(rep)
    check_hover_tween(rep)
    check_clear_color(rep)
    check_neon_tokens(rep)
    check_radius(rep)
    print(rep.render())
    return 1 if rep.failed() else 0


if __name__ == "__main__":
    sys.exit(main())
