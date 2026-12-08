# /// script
# requires-python = ">=3.10"
# dependencies = ["fonttools==4.60.1", "brotli==1.1.0"]
# ///
"""Cut the website's fonts (docs/fonts/) from their full sources, or check them.

Contract:
- `uv run scripts/site-fonts.py --src DIR` reads Caveat.ttf, Newsreader.ttf and
  LXGW WenKai Medium (WenKai-Medium.ttf) from DIR and writes Caveat.woff2,
  Newsreader.woff2 and MagpieKai.woff2 to docs/fonts/. Caveat and Newsreader keep
  the Latin range; MagpieKai keeps exactly the Chinese characters that occur in
  the site's copy (docs/index.html, docs/content.js, docs/site.js).
- `uv run scripts/site-fonts.py --check` needs no sources: it exits 1 and lists
  the characters if the copy uses a Chinese character MagpieKai lacks. Run it
  after changing Chinese copy; a missing character falls back to the system's
  Kaiti, which still reads but no longer matches.
- Sources (all SIL OFL 1.1): Caveat and Newsreader from Google Fonts' GitHub,
  LXGW WenKai from github.com/lxgw/LxgwWenKai releases.
"""

import argparse
import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

DOCS = Path(__file__).resolve().parent.parent / "docs"
FONTS = DOCS / "fonts"
COPY_FILES = ("index.html", "content.js", "site.js")
KAI_OUT = FONTS / "MagpieKai.woff2"

# The unicode-range MagpieKai is declared with in style.css: CJK punctuation,
# unified ideographs, full-width forms.
CJK_RANGES = ((0x3000, 0x303F), (0x4E00, 0x9FFF), (0xFF00, 0xFFEF))
LATIN = "U+0020-007E,U+00A0-00FF,U+2010-2027,U+2030-205E,U+2190-2193,U+2022,U+00B7"


def is_cjk(ch: str) -> bool:
    return any(lo <= ord(ch) <= hi for lo, hi in CJK_RANGES)


def copy_chars() -> set[str]:
    """Every Chinese character in the site's copy, in either language."""
    text = "".join((DOCS / name).read_text(encoding="utf-8") for name in COPY_FILES)
    return {ch for ch in text if is_cjk(ch)}


def cut(src: Path, out: Path, *, text: str | None = None, unicodes: str | None = None) -> None:
    opts = subset.Options()
    opts.flavor = "woff2"
    opts.layout_features = ["*"]
    # keep the source's head.modified, so the same sources always give the same bytes
    font = TTFont(src, recalcTimestamp=False)
    subsetter = subset.Subsetter(opts)
    subsetter.populate(text=text or "", unicodes=subset.parse_unicodes(unicodes) if unicodes else [])
    subsetter.subset(font)
    font.flavor = "woff2"
    font.save(out)
    print(f"{out.relative_to(DOCS.parent)}: {out.stat().st_size:,} bytes")


def build(src_dir: Path) -> None:
    sources = {name: src_dir / name for name in ("Caveat.ttf", "Newsreader.ttf", "WenKai-Medium.ttf")}
    missing = [str(p) for p in sources.values() if not p.is_file()]
    if missing:
        raise FileNotFoundError(f"font sources missing: {missing}")
    FONTS.mkdir(exist_ok=True)
    cut(sources["Caveat.ttf"], FONTS / "Caveat.woff2", unicodes=LATIN)
    cut(sources["Newsreader.ttf"], FONTS / "Newsreader.woff2", unicodes=LATIN)
    cut(sources["WenKai-Medium.ttf"], KAI_OUT, text="".join(sorted(copy_chars())))


def missing_chars() -> list[str]:
    covered = set(TTFont(KAI_OUT).getBestCmap())
    return sorted(ch for ch in copy_chars() if ord(ch) not in covered)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--src", type=Path, help="folder with the full source fonts")
    mode.add_argument("--check", action="store_true", help="report copy characters MagpieKai lacks")
    args = parser.parse_args()
    if args.src:
        build(args.src)
    gaps = missing_chars()
    if gaps:
        print(f"MagpieKai lacks {len(gaps)} character(s) the copy uses: {''.join(gaps)}", file=sys.stderr)
        return 1
    print(f"MagpieKai covers all {len(copy_chars())} Chinese characters of the copy")
    return 0


if __name__ == "__main__":
    sys.exit(main())
