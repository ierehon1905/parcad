#!/usr/bin/env python3
"""Writes eval/scripts/cubic-fixture.otf: a few glyphs of the built-in font with
CFF (cubic) outlines, for the tests and the eval case of a part's own font.

Every quadratic is raised to the cubic that traces the same curve, kept to
1/65536 of a unit, and the kerning comes along, so the fixture's areas and
advances are the built-in table's closed forms. Needs fontTools:

    python3 app/fonts/cubic-fixture.py

Overpass is under the SIL Open Font License 1.1, which allows a modified copy;
the fixture keeps the copyright and licence in its name table and takes a name
of its own (fonts/README.md).
"""
from pathlib import Path

from fontTools import subset
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.t2CharStringPen import T2CharStringPen
from fontTools.ttLib import TTFont

HERE = Path(__file__).resolve().parent
SOURCE = HERE / "Overpass-SemiBold.ttf"
FIXTURE = HERE.parent.parent / "eval" / "scripts" / "cubic-fixture.otf"
CHARACTERS = "AVo10 "
FAMILY = "ParCAD Cubic Fixture"

source = TTFont(SOURCE)
names = {record.nameID: record.toUnicode() for record in source["name"].names if record.platformID == 3}
options = subset.Options()
options.layout_features = ["kern"]
options.hinting = False
options.notdef_outline = True
options.glyph_names = True
subsetter = subset.Subsetter(options)
subsetter.populate(text=CHARACTERS)
subsetter.subset(source)

order = source.getGlyphOrder()
glyphs = source.getGlyphSet()
metrics = {name: source["hmtx"][name] for name in order}
char_strings = {}
for name in order:
    pen = T2CharStringPen(metrics[name][0], glyphs, roundTolerance=0)
    glyphs[name].draw(pen)
    char_strings[name] = pen.getCharString()

builder = FontBuilder(source["head"].unitsPerEm, isTTF=False)
builder.setupGlyphOrder(order)
builder.setupCharacterMap(source.getBestCmap())
builder.setupCFF(FAMILY.replace(" ", ""), {"FullName": FAMILY, "FamilyName": FAMILY, "Weight": "Regular"}, char_strings, {})
builder.setupHorizontalMetrics(metrics)
builder.setupHorizontalHeader(ascent=source["hhea"].ascent, descent=source["hhea"].descent)
builder.font["hhea"].lineGap = source["hhea"].lineGap
builder.setupNameTable(
    {
        "copyright": names[0],
        "familyName": FAMILY,
        "styleName": "Regular",
        "uniqueFontIdentifier": f"{FAMILY} 1.0",
        "fullName": FAMILY,
        "version": "Version 1.000",
        "psName": FAMILY.replace(" ", ""),
        "licenseDescription": names[13],
        "licenseInfoURL": names[14],
    }
)
builder.font["OS/2"] = source["OS/2"]
builder.setupPost()
for tag in ("GDEF", "GPOS"):
    builder.font[tag] = source[tag]
builder.save(FIXTURE)
print(f"wrote {FIXTURE}")
