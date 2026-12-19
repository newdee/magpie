"""Check subsetting with synthetic name records on the existing site font."""
import runpy
import tempfile
from pathlib import Path

from fontTools.ttLib import TTFont

tools = runpy.run_path(str(Path(__file__).resolve().parents[1] / "site-fonts.py"))
with tempfile.TemporaryDirectory(dir=tools["DOCS"].parent) as work:
    src = Path(work) / "source.ttf"
    out = Path(work) / "subset.woff2"
    font = TTFont(tools["FONTS"] / "Caveat.woff2")
    font.flavor = None
    for key in tools["KEPT_IDS"]:
        font["name"].setName(f"fixture-{key}", key, 3, 1, 1033)
    font.save(src)
    tools["cut"](src, out, text="A", rename="TestFamily")
    names = TTFont(out)["name"]
    for key in tools["KEPT_IDS"]:
        assert names.getName(key, 3, 1, 1033).toUnicode() == f"fixture-{key}"
    assert names.getDebugName(1) == "TestFamily"
