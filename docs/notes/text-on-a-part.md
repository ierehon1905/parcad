# Text on a part (2026-12-13)

How `text()` and `svgPath()` are built, and why that font, that name and those
placements. What is left is in docs/NEXT.md, "Text on a part, what is left".

Wanted for labels, legends and model codes on instrument-like parts. Asked
again 2026-12-12, wider: text from a font or an SVG, the moves a section
already has, projection onto a face; and on 2026-12-13, at least what Fusion
and Inventor do (text on a path, wrap to a cylinder or cone, emboss, engrave)
plus a sphere.

**Landed, with no kernel change.** `text(content, size, height, options)` and
`svgPath(d, height, options)` in `dsl.ts`: a solid centred like a primitive, to
`.cut()` or `.union()`, flat along X or placed by `on`.
- *The font* is Overpass SemiBold (OFL), picked from a sheet of four built as
  parts for the thickest strokes (0.49 mm at 4 mm capitals) and Cyrillic;
  `app/fonts/README.md` says how it was cut and why. `app/fonts/glyph-table.ts`
  turns it into `app/src/glyphs.ts` (a string per glyph, parsed only when a
  script lays out text, so the sandbox pays nothing to load it), and
  `glyphs.test.ts` fails when the table is stale.
- *The name* is `text`, the word OpenSCAD, CadQuery and build123d all use; a
  part's own `const text` shadows it, which `__parcadShadowedBuiltinMessage`
  explains. `svgPath` rather than `svg`, which a script would name a string.
- *Minimum stroke:* each glyph's thinnest stroke is measured into the table —
  the smallest disk touching two sides of a stroke that face each other, away
  from corners, so the notch where an arch meets a stem is not a stroke. `text`
  refuses strokes under `minStroke`, 0.3 mm by default (the print check's
  floor), naming the size that holds it.
- *Placement* (`on`, the `TextPlacement` type): along a circle (`flip` for
  the bottom of a coin, `fit` all round), an Archimedean spiral, or a smooth
  curve through points; wrapped round a cylinder (with `pitch`, a helix), a
  cone or a sphere, each letter projected along the surface normal at its
  middle, or every letter along the text's middle normal with
  `project: "parallel"`. Every kind is one entry in `PLACEMENTS`: a flat kind
  says where each piece goes in XY (and is drawn there, no extra nodes), a
  solid kind gives a frame on its surface, its radius and a shell `height`
  thick about it; prisms deep enough for the sag, clipped to the shell, are
  shared. `text` and `svgPath` both hand it pieces, so a new source or a new
  surface changes neither.
- *Cut through:* `height` thicker than a wall cuts it; `stencil: true` keeps a
  bridge across every counter so O, A and B stay joined
  (`text-stencil-through`: one body, four without).
- *Speed:* a run of quadratics whose joins lie exactly in line with their
  controls is one quadratic B-spline, so an `o` is one wall face instead of
  eight: a 22-letter label went from 1.0 s to 0.2 s, a three-line plate from
  4.4 s to 1.2 s, the area held to the table to nine digits (`text.test.ts`).
  Raised letters stand on the face (height `r` at `t + r / 2`): sunk, the
  union's kept-input check classifies every buried face and the build doubles.
- *SVG:* the `d` of a `<path>` (every command; arcs exact when circular, a
  certified `curve` entry when elliptical), `nonzero` or `evenodd`, scaled by
  `scale` or `width`, flipped so it reads as drawn. Crossing subpaths and a
  whole `<svg>` file are refused with the fix.
- *Held by* `eval/cases/text-*` and `svg-ellipse`, each against a closed form
  (a glyph's area, a word's advances and kerning, a rectangle through an
  annulus for the cylinder), and `eval/field/engrave-a-label.md`.
- *A part's own font* (2026-12-13): `text("…", 5, 1, { font: "Label.ttf" })`
  lays out a .ttf or .otf in the folder of the part laying it out — an
  imported part's own. `crates/parcad-font` reads it in Rust with ttf-parser
  (MIT/Apache) into the `glyphs.ts` table: on Overpass all 300 lines, metrics
  and kerning come out byte for byte (`tests/built_in.rs`), the disk measure
  included; a grid around each sample keeps the result exact and cut
  Chalkduster's 10,000-point glyphs from 5.4 s to under one (Overpass's whole
  table 1.1 → 0.33 s; Georgia, Caslon, Luminari 0.04–0.12 s for 19
  characters). The host caches measured glyphs by the file's bytes; the sandbox
  (`readFont`), the window and ParCAD web (`/api/font`) and `tools/run.ts`
  (the `parcad-font` binary) all read through it, and a script's cached build
  is keyed by its part and dropped when a font it read changes. A medallion in
  Georgia Bold Italic and DIN Condensed built 20,835.706 mm³ and 391 faces in
  the window, through `parcad call` and from `tools/run.ts`'s graph alike. CFF
  cubics are `{ bezier }` entries; outlines that cross (Chalkduster, Bradley
  Hand, variable fonts) are refused naming `fontTools.ttLib.removeOverlaps`.
  Held by `text-own-font` (Overpass's `o` as cubics in
  `eval/scripts/cubic-fixture.otf`: 56.418 mm³ and 127.687 mm², the quadratic
  glyph's to the digit) and tests in `parcad-font`, `script.rs` and
  `text.test.ts`.

**The print check failed ordinary lettering, and no longer does.** The field case
found `PUMP 2` failing engraved and raised on its letters' own points; a plain
star failed the same way. The worker now tells a corner one outline drew from a
cut that grazed a feature: docs/GOTCHAS.md, "A sharp corner drawn in an outline
failed the print check".
