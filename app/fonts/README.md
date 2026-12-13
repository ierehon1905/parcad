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
