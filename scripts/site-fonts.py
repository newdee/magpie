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
  Kaiti, which still reads but no longer matches. It also exits 1 if MagpieKai
  still carries one of LXGW WenKai's Reserved Font Names in a name record.
- The cut MagpieKai is renamed inside (KAI_RENAMED_IDS), not only in CSS. LXGW
  WenKai reserves 霞鹜, 落霞孤鹜 and LXGW (OFL 1.1 §3). Its README lets web-font
  subsets keep the name on Google Fonts or ZSFT and asks other platforms to
  confirm with the author; a renamed subset needs no confirmation. The
  copyright and licence records stay.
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
KAI_NAME = "MagpieKai"
# name records that carry the font's name: family, unique ID, full name,
# PostScript name, typographic family
KAI_RENAMED_IDS = (1, 3, 4, 6, 16)
# LXGW WenKai's Reserved Font Names, as its README lists them
RESERVED_NAMES = ("霞鹜", "霞鶩", "落霞孤鹜", "落霞孤鶩", "LXGW")
# records that must keep the original names: copyright, licence, licence URL
KEPT_IDS = (0, 13, 14)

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


def cut(
    src: Path, out: Path, *, text: str | None = None, unicodes: str | None = None, rename: str | None = None
) -> None:
    opts = subset.Options()
    opts.name_IDs = sorted(set(opts.name_IDs).union(KEPT_IDS))
    opts.flavor = "woff2"
    opts.layout_features = ["*"]
    # keep the source's head.modified, so the same sources always give the same bytes
    font = TTFont(src, recalcTimestamp=False)
    subsetter = subset.Subsetter(opts)
    subsetter.populate(text=text or "", unicodes=subset.parse_unicodes(unicodes) if unicodes else [])
    subsetter.subset(font)
    if rename:
        for record in font["name"].names:
            if record.nameID in KAI_RENAMED_IDS:
                record.string = rename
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
    cut(sources["WenKai-Medium.ttf"], KAI_OUT, text="".join(sorted(copy_chars())), rename=KAI_NAME)


def missing_chars() -> list[str]:
    covered = set(TTFont(KAI_OUT).getBestCmap())
    return sorted(ch for ch in copy_chars() if ord(ch) not in covered)


def reserved_name_records() -> list[str]:
    """MagpieKai's name records, other than copyright and licence, that use a Reserved Font Name."""
    return [
        f"name {r.nameID}: {r.toUnicode()}"
        for r in TTFont(KAI_OUT)["name"].names
        if r.nameID not in KEPT_IDS and any(n in r.toUnicode() for n in RESERVED_NAMES)
    ]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--src", type=Path, help="folder with the full source fonts")
    mode.add_argument("--check", action="store_true", help="report copy characters MagpieKai lacks")
    args = parser.parse_args()
    if args.src:
        build(args.src)
    gaps = missing_chars()
    reserved = reserved_name_records()
    if gaps:
        print(f"MagpieKai lacks {len(gaps)} character(s) the copy uses: {''.join(gaps)}", file=sys.stderr)
    if reserved:
        print(f"MagpieKai still uses a Reserved Font Name: {'; '.join(reserved)}", file=sys.stderr)
    if gaps or reserved:
        return 1
    print(f"MagpieKai covers all {len(copy_chars())} Chinese characters of the copy, and is renamed {KAI_NAME}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
