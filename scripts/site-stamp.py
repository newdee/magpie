# /// script
# requires-python = ">=3.10"
# ///
"""Stamp the website's CSS and JS links with a hash of each file's content.

Contract:
- GitHub Pages lets browsers cache style.css, content.js and site.js for ten
  minutes. A new index.html served with a cached old stylesheet or script
  renders broken, so every such link in docs/index.html carries `?v=<hash>`,
  the first 8 hex digits of the SHA-256 of its LF-normalised content: a
  changed file gets a new URL.
- `uv run scripts/site-stamp.py` rewrites the stamps in docs/index.html.
- `uv run scripts/site-stamp.py --check` changes nothing and exits 1 if any
  stamp is missing or stale. Run it (or the stamp itself) before pushing a
  change to the site.
"""

import argparse
import hashlib
import re
import sys
from pathlib import Path

DOCS = Path(__file__).resolve().parent.parent / "docs"
INDEX = DOCS / "index.html"
ASSETS = ("style.css", "content.js", "site.js")
STAMP_LEN = 8


def stamp_of(name: str) -> str:
    # line ends normalised: git may check the file out with CRLF while the site serves LF
    data = (DOCS / name).read_bytes().replace(b"\r\n", b"\n")
    return hashlib.sha256(data).hexdigest()[:STAMP_LEN]


def link_pattern(name: str) -> re.Pattern[str]:
    """The asset's link in index.html, with or without a stamp."""
    return re.compile(r'((?:href|src)=")' + re.escape(name) + r'(?:\?v=[0-9a-f]*)?(")')


def stamped(html: str) -> str:
    for name in ASSETS:
        pattern = link_pattern(name)
        if len(pattern.findall(html)) != 1:
            raise ValueError(f"index.html must link {name} exactly once")
        html = pattern.sub(lambda m, n=name: f"{m.group(1)}{n}?v={stamp_of(n)}{m.group(2)}", html)
    return html


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--check", action="store_true", help="report stale stamps, change nothing")
    args = parser.parse_args()
    html = INDEX.read_text(encoding="utf-8")
    new = stamped(html)
    if new == html:
        print("index.html stamps are current: " + ", ".join(f"{n}?v={stamp_of(n)}" for n in ASSETS))
        return 0
    if args.check:
        print("index.html stamps are stale: run `uv run scripts/site-stamp.py`", file=sys.stderr)
        return 1
    INDEX.write_text(new, encoding="utf-8", newline="")
    print("stamped: " + ", ".join(f"{n}?v={stamp_of(n)}" for n in ASSETS))
    return 0


if __name__ == "__main__":
    sys.exit(main())
