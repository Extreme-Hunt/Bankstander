#!/usr/bin/env bash
# Writes the bundled fonts (crates/bankstander/assets/fonts/*.ttf) as subsets of the full
# ones in assets/fonts/full/, to keep the APK small. Run it again after the sources start
# using a new symbol: tests/glyph_coverage.rs fails until then.
#
#   Noto Sans: U+0020-007E, U+00A0-024F (Latin-1 and Latin Extended, for folder paths
#              and OS messages), the code points of Windows-1252's 0x80-0x9F,
#              U+2000-206F (punctuation), U+2190-21FF (arrows), and the sources' symbols.
#   Noto Emoji, emoji-icon-font: the sources' symbols only, and egui's replacement "◻".
#
# The sources' symbols: every character above U+007F in crates/bankstander/src/**/*.rs,
# written as itself or as a \u{...} escape (glyph_coverage.rs reads them the same way).
#
# Needs Python with fontTools: py -m pip install --user fonttools
set -euo pipefail
cd "$(dirname "$0")/.."

py="${PYTHON:-}"
if [ -z "$py" ]; then
    for p in py python3 python; do
        if command -v "$p" >/dev/null 2>&1 && "$p" -c 'import fontTools' 2>/dev/null; then py="$p"; break; fi
    done
fi
[ -n "$py" ] || { echo "No Python with fontTools: py -m pip install --user fonttools" >&2; exit 1; }

"$py" - crates/bankstander/src crates/bankstander/assets/fonts <<'PY'
import os, re, sys
from fontTools import subset
from fontTools.ttLib import TTFont

src, fonts = sys.argv[1], sys.argv[2]
used = set()
for root, _, files in os.walk(src):
    for name in files:
        if name.endswith(".rs"):
            text = open(os.path.join(root, name), encoding="utf-8").read()
            used.update(ord(c) for c in text if ord(c) > 0x7F)
            used.update(int(h, 16) for h in re.findall(r"\\u\{([0-9a-fA-F]+)\}", text))
used = {c for c in used if c > 0x7F}

cp1252 = {ord(bytes([b]).decode("cp1252")) for b in range(0x80, 0xA0) if b not in (0x81, 0x8D, 0x8F, 0x90, 0x9D)}
latin = set(range(0x20, 0x7F)) | set(range(0xA0, 0x250)) | cp1252
latin |= set(range(0x2000, 0x2070)) | set(range(0x2190, 0x2200))
replacement = {0x25FB}  # egui draws it for a character no font has

for name, keep in [
    ("NotoSans-Regular.ttf", latin | used),
    ("NotoEmoji-Regular.ttf", used | replacement),
    ("emoji-icon-font.ttf", used | replacement),
]:
    full, out = os.path.join(fonts, "full", name), os.path.join(fonts, name)
    options = subset.Options()
    options.layout_features = ["*"]
    options.name_IDs = ["*"]  # copyright and licence kept
    options.notdef_outline = True
    font = TTFont(full, recalcTimestamp=False)  # the same bytes on every run
    sub = subset.Subsetter(options)
    sub.populate(unicodes=keep)
    sub.subset(font)
    font.save(out)
    print(f"{name}: {len(font.getBestCmap())} code points, {os.path.getsize(full)} -> {os.path.getsize(out)} bytes")
PY
