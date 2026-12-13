# The font `text()` draws

One typeface for every part, so every machine and ParCAD web build the same
letters. `Overpass-SemiBold.ttf` is Overpass SemiBold, cut from the upstream variable font
and released under the SIL Open Font License 1.1 (`OFL.txt` beside it; the
licence names no Reserved Font Name, so the cut copy may keep the name).

Nothing reads the TTF at run time. `glyph-table.ts` turns it into
`app/src/glyphs.ts` — outlines, advances, kerning and each glyph's thinnest
stroke — which every runner imports, the QuickJS sandbox included.
`app/src/glyphs.test.ts` regenerates the table and fails when it differs, so
changing the font, the character set or the generator means running:

```bash
bun app/fonts/glyph-table.ts
```

## How the TTF was cut

From `ofl/overpass/Overpass[wght].ttf` in [google/fonts](https://github.com/google/fonts), with
fontTools 4.x and skia-pathops (overlaps removed, so every contour either
encloses or is enclosed, never crosses):

```bash
fonttools varLib.instancer --remove-overlaps "ofl/overpass/Overpass[wght].ttf" wght=600 -o instance.ttf
bun -e 'import { CHARACTERS } from "./app/fonts/glyph-table.ts"; console.log(CHARACTERS.map((c) => "U+" + c.codePointAt(0).toString(16).padStart(4, "0")).join(","))' > unicodes.txt
pyftsubset instance.ttf --unicodes-file=unicodes.txt --layout-features=kern --no-hinting --output-file=app/fonts/Overpass-SemiBold.ttf
```

The subset keeps only the characters the table carries and their kerning; the
table it generates is the same, byte for byte, as the uncut instance's.

## Why this face

Four OFL candidates were built as real parts, the same label engraved and
raised at 4 mm capitals (docs/NEXT.md, "Text on a part"). Cyrillic ruled out
Atkinson Hyperlegible Next; IBM Plex was not a candidate because its licence
reserves the name "Plex" for unmodified copies. Overpass, a sign face in the line of Highway Gothic, had the thickest
thinnest stroke of the four — 0.49 mm at 4 mm capitals, against 0.35 for Inter,
0.39 for Noto Sans and 0.40 for Atkinson — open counters, and Cyrillic, which
is what a printed label needs: a stroke a 0.4 mm nozzle lays, and a counter
that stays open. SemiBold rather than Bold keeps the counters of `e` and `a`
open at small sizes.

## A part's own font

`text("…", 5, 1, { font: "Label.ttf" })` lays out a .ttf or .otf file in the
part's own folder instead. `crates/parcad-font` reads it at run time, in Rust,
into a table of the same shape — the same encoding, the same disk measuring
each stroke, kerning read as opentype.js reads it — and
`crates/parcad-font/tests/built_in.rs` holds it to `app/src/glyphs.ts` byte for
byte on Overpass, so the two can never measure differently. A CFF font's cubics
are marked `^` in a glyph line (two controls in a row) where TrueType's
quadratic controls are `~`.

`cubic-fixture.py` writes `eval/scripts/cubic-fixture.otf`: a few of
Overpass's glyphs with every quadratic raised to the cubic of the same curve,
for the tests and the `text-own-font` eval case. It is a modified copy under
the same licence, with the copyright and the OFL in its name table and a name
of its own, ParCAD Cubic Fixture.

```bash
python3 app/fonts/cubic-fixture.py
```
