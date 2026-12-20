import { FONT, GLYPHS, KERNING, MISSING } from "../glyphs";
import { isObject, list, unknownKeys } from "../selectors";
import { runState } from "./state";
import { type FontTable, typefaces } from "./imports";
import { requireSizes } from "./primitives";
import { type SectionEntry } from "./section";
import { describeArgument } from "./selections";
import { Shape } from "./shape";
import { checkPlacement, placePieces, type Piece, type TextPlacement } from "./text-layout";

/**
 * Letters as a solid, flat in XY reading along +X; `.cut()` it to engrave,
 * `.union()` it to raise.
 *
 * - `size` is a capital's height in mm, `height` the thickness along Z;
 *   centred on the letters in X, the capitals in Y.
 * - Engrave `d` deep into a face at `z = t`: height `2 * d`, placed at `t`.
 *   Raise `r` proud: height `r`, placed at `t + r / 2`.
 * - `font`: a .ttf or .otf in the part's folder, or Overpass; `\n` starts a
 *   line; a missing glyph is refused by name.
 * - Strokes under `minStroke` (0.3 mm) are refused with the size that holds
 *   them; lower it for resin or laser.
 * - `on` lays it along a curve or round a solid (`TextPlacement`); cut right
 *   through, `stencil: true` keeps the middles of O, A and B.
 *
 * @example
 *     const plate = box(50, 24, 3).at(0, 0, 1.5);
 *     // engraved 0.6 deep in the top face (z = 3): 1.2 thick, centred on it
 *     const engraved = text("PWR", 6, 1.2).at(0, 5, 3);
 *     // raised 0.8 proud: 0.8 thick, standing on the face
 *     const raised = text("12 V", 5, 0.8).at(0, -6, 3 + 0.8 / 2);
 *     return plate.cut(engraved).union(raised);
 *
 * @remarks
 * Outlines are the font's own quadratic curves, built exactly: a smooth run
 * of them is one quadratic B-spline (a run's joins lie exactly in line with
 * their controls), which is what makes a word a few hundred milliseconds
 * rather than seconds. A counter (the hole in `o`) is cut from its letter.
 * The built-in font is read once at build time into `glyphs.ts`
 * (app/fonts/README.md). A part's own font is read by the host, in Rust
 * (crates/parcad-font), into a table of the same shape, cached by the file's
 * bytes; a CFF font's cubic outlines are built as cubic Béziers. Spacing is the
 * font's advances and kerning; each glyph's thinnest stroke is measured into
 * the table (the smallest disk touching both sides of a stroke, away from
 * corners). Outlines that cross each other — a variable font's, usually — are
 * refused: nesting is what tells a counter from a letter. Raised letters stand
 * on the face rather than sink into it: a sunk base is buried faces the
 * union has to check, twice the build.
 */
export function text(content: string, size: number, height: number, options: TextOptions = {}): Shape {
  const call = `text(${[content, size, height].map(describeArgument).join(", ")})`;
  if (typeof content === "number") content = String(content);
  if (typeof content !== "string") {
    throw new Error(`text takes the words as a string first, then a cap height and a thickness in mm: text("PWR", 4, 1). Got ${call}.`);
  }
  requireSizes("text", 'text takes a string, then a cap height and a thickness in mm, both above zero: text("PWR", 4, 1)', [size, height], "above zero");
  if (!isObject(options)) throw new Error(`text's fourth argument is an options object, { align, letterSpacing, lineHeight, minStroke, on, stencil }`);
  const unknown = unknownKeys(options as Record<string, unknown>, TEXT_KEYS, (key) =>
    (TEXT_SYNONYMS as Record<string, string | undefined>)[key],
  );
  if (unknown) throw new Error(`text's options ${unknown}; it takes ${list(TEXT_KEYS.map((k) => `\`${k}\``))}`);
  const align = options.align ?? "center";
  if (!["left", "center", "right"].includes(align as string)) throw new Error(`text align is "left", "center" or "right"; got ${describeArgument(align)}`);
  const face = options.font === undefined ? builtInTypeface() : ownTypeface(options.font, content);
  const scale = size / face.font.capHeight;
  const letterSpacing = options.letterSpacing ?? 0;
  if (typeof letterSpacing !== "number" || !Number.isFinite(letterSpacing)) throw new Error(`text letterSpacing is mm added after each letter; got ${describeArgument(letterSpacing)}`);
  const naturalLine = (face.font.ascender - face.font.descender + face.font.lineGap) * scale;
  const lineHeight = options.lineHeight ?? Number(naturalLine.toFixed(3));
  if (!(typeof lineHeight === "number" && lineHeight >= size)) {
    throw new Error(`text lineHeight is mm from one baseline to the next, at least the size (${size}); got ${describeArgument(lineHeight)}. The font's own is ${naturalLine.toFixed(2)} mm at size ${size}`);
  }
  const stencil = options.stencil ?? false;
  if (!(stencil === false || stencil === true || (typeof stencil === "number" && stencil > 0 && stencil < size))) {
    throw new Error(`text stencil is true, or the bridges' width in mm under the size; got ${describeArgument(stencil)}`);
  }
  const bridge = stencil === true ? Math.max(0.8, 0.12 * size) : stencil === false ? 0 : stencil;
  const minStroke = options.minStroke ?? MIN_STROKE_MM;
  if (!(typeof minStroke === "number" && minStroke >= 0)) throw new Error(`text minStroke is mm, zero or more; got ${describeArgument(minStroke)}`);

  // Lay out every line in font units, baseline at y = 0, the line's first pen position at x = 0.
  type Placed = { glyph: Glyph; x: number; y: number; ch: string };
  const lines: { placed: Placed[]; min: number; max: number }[] = [];
  const missing = new Set<string>();
  content.split("\n").forEach((line, row) => {
    const placed: Placed[] = [];
    let pen = 0;
    let previous: string | undefined;
    let min = Infinity;
    let max = -Infinity;
    for (const ch of line) {
      const glyph = face.glyph(ch);
      if (!glyph) {
        missing.add(ch);
        continue;
      }
      if (previous !== undefined) pen += face.kerning(previous, ch);
      if (glyph.contours.length) {
        placed.push({ glyph, x: pen, y: -row * (lineHeight / scale), ch });
        min = Math.min(min, pen + glyph.xMin);
        max = Math.max(max, pen + glyph.xMax);
      }
      pen += glyph.advance + letterSpacing / scale;
      previous = ch;
    }
    lines.push({ placed, min, max });
  });
  const named = (chars: Iterable<string>) => list([...chars].map((ch) => `${JSON.stringify(ch)} (U+${ch.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")})`));
  if (missing.size) {
    throw new Error(
      face.file === undefined
        ? `text has no glyph for ${named(missing)}; its built-in font draws Latin, Cyrillic, digits and ${GLYPH_SIGNS}, and font: "MyFont.ttf" lays out a font file in the part's folder. Got ${call}.`
        : `text has no glyph for ${named(missing)} in ${face.file}; leave them out, or use a font that draws them. Got ${call}.`,
    );
  }
  const crossing = [...new Set(lines.flatMap((line) => line.placed.map((p) => p.ch)))].filter((ch) => face.overlapping.has(ch));
  if (crossing.length) {
    throw new Error(
      `text's font ${face.file} draws ${named(crossing)} with outlines that cross each other, which no solid is built from; ` +
        `remove the overlaps (python3 -m fontTools.ttLib.removeOverlaps ${face.file} Flat.ttf, which needs skia-pathops) or use a static, non-variable cut of the font. Got ${call}.`,
    );
  }
  const inked = lines.filter((line) => line.placed.length);
  if (!inked.length) throw new Error(`text needs at least one visible character; got ${call}`);

  const thinnest = Math.min(...inked.flatMap((line) => line.placed.map((p) => p.glyph.stroke))) * scale;
  if (thinnest < minStroke) {
    const worst = inked.flatMap((line) => line.placed).reduce((a, b) => (b.glyph.stroke < a.glyph.stroke ? b : a));
    const holds = Math.ceil(((minStroke / thinnest) * size) * 10) / 10;
    throw new Error(
      `text strokes are ${thinnest.toFixed(2)} mm at size ${size} (thinnest in ${JSON.stringify(worst.ch)}), under minStroke ${minStroke} mm` +
        `${options.minStroke === undefined ? ", the thinnest a 0.4 mm nozzle prints" : ""}. Size ${holds} holds it` +
        `${options.minStroke === undefined ? ", or pass { minStroke: 0.2 } for a finer process (resin, laser)" : ""}.`,
    );
  }

  const widest = Math.max(...inked.map((line) => line.max - line.min));
  const anchorX = align === "left" ? 0 : align === "right" ? widest : widest / 2;
  const lastBaseline = -(lines.length - 1) * (lineHeight / scale);
  const middleY = (face.font.capHeight + lastBaseline) / 2;
  const capMiddle = face.font.capHeight / 2;
  const pieces: Piece[] = [];
  for (const line of inked) {
    const lineWidth = line.max - line.min;
    const lead = align === "left" ? 0 : align === "right" ? widest - lineWidth : (widest - lineWidth) / 2;
    for (const p of line.placed) {
      // Each letter in a frame of its own: its ink's middle across, the capitals' middle up.
      const middle = (p.glyph.xMin + p.glyph.xMax) / 2;
      const glyph = p.glyph;
      pieces.push({
        contours: (at) => {
          const local = (x: number, y: number) => at((x - middle) * scale, (y - capMiddle) * scale);
          const drawn = glyph.contours.map((c) => ({ entries: glyphSection(c.points, local), depth: c.depth, solid: c.depth % 2 === 0 }));
          if (!bridge) return drawn;
          // A stencil keeps a strip of the material across each counter, top to bottom of the letter, so a cut through leaves the counter held.
          const half = bridge / 2 / scale;
          const strips = glyph.contours
            .filter((c) => c.depth === 1)
            .map((c) => {
              const xs = c.points.map((q) => q.x);
              const x = (Math.min(...xs) + Math.max(...xs)) / 2;
              const [y0, y1] = [glyph.yMin - 20, glyph.yMax + 20];
              return { entries: [local(x - half, y0), local(x + half, y0), local(x + half, y1), local(x - half, y1)], depth: 1, solid: false };
            });
          return [...drawn, ...strips];
        },
        s: (p.x + middle - line.min + lead - anchorX) * scale,
        v: (p.y + capMiddle - middleY) * scale,
        halfWidth: ((glyph.xMax - glyph.xMin) / 2) * scale,
        halfHeight: Math.max(glyph.yMax - capMiddle, capMiddle - glyph.yMin) * scale,
      });
    }
  }
  return placePieces(pieces, options.on === undefined ? undefined : checkPlacement(options.on, "text"), height, call, align as "left" | "center" | "right");
}

/** How `text` lays its letters out; every length is in mm. */
export interface TextOptions {
  /** Where x = 0 is, and how lines line up: `"center"` (the default), `"left"` or `"right"`. */
  align?: "left" | "center" | "right";
  /** Added after every letter, on top of the font's own spacing; negative closes letters up. */
  letterSpacing?: number;
  /** From one baseline to the next; the font's own by default, 1.66 × size for Overpass. */
  lineHeight?: number;
  /** The thinnest stroke allowed, 0.3 by default; lower it for resin or a laser. */
  minStroke?: number;
  /** Along a circle, a spiral or a curve, or wrapped round a cylinder, cone or sphere: see `TextPlacement`. */
  on?: TextPlacement;
  /** Bridges across every counter, so letters cut right through keep the middles of O, A and B: `true` (0.8 mm or 0.12 × size), or a width in mm. */
  stencil?: boolean | number;
  /** A .ttf or .otf file in the part's own folder, laid out instead of Overpass: `"Label.ttf"`, or `"fonts/Label.otf"` below it. */
  font?: string;
}

const TEXT_KEYS = ["align", "letterSpacing", "lineHeight", "minStroke", "on", "stencil", "font"];

const TEXT_SYNONYMS = { typeface: "font", fontFamily: "font", fontFile: "font", spacing: "letterSpacing", tracking: "letterSpacing", lineSpacing: "lineHeight", leading: "lineHeight", halign: "align", path: "on: { path }", wrap: "on", around: "on" };

/** The thinnest stroke `text` builds unasked: the print check's floor, below which a 0.4 mm nozzle lays nothing. */
const MIN_STROKE_MM = 0.3;

const GLYPH_SIGNS = "° ± × ÷ µ Ω ← → ↑ ↓ € № and common punctuation";

/** A point of a glyph's contour: on the curve, or a control of a quadratic or of a cubic (two in a row). */
type GlyphPoint = { x: number; y: number; on: boolean; cubic?: boolean };

type Glyph = { advance: number; stroke: number; xMin: number; xMax: number; yMin: number; yMax: number; contours: { depth: number; points: GlyphPoint[] }[] };

/** A font's table, decoded a glyph at a time as text asks for it. */
class Typeface {
  readonly font: FontTable["font"];
  readonly overlapping: Set<string>;
  /** Every character this table was read for, the missing ones included. */
  readonly asked: Set<string>;
  private lines: Map<string, string> | undefined;
  private readonly decoded = new Map<string, Glyph | undefined>();
  private pairs: Map<string, number> | undefined;

  /** `file` is the part's own font the table was read from; the built-in one has none. */
  constructor(
    private readonly table: FontTable,
    readonly file?: string,
  ) {
    this.font = table.font;
    this.overlapping = new Set(table.overlapping ?? "");
    this.asked = new Set([...table.glyphs.map((line) => String.fromCodePoint(line.codePointAt(0)!)), ...table.missing]);
  }

  glyph(ch: string): Glyph | undefined {
    if (this.decoded.has(ch)) return this.decoded.get(ch);
    if (!this.lines) {
      this.lines = new Map();
      for (const line of this.table.glyphs) {
        const first = String.fromCodePoint(line.codePointAt(0)!);
        this.lines.set(first, line.slice(first.length));
      }
    }
    const encoded = this.lines.get(ch);
    const glyph = encoded === undefined ? undefined : decodeGlyph(encoded);
    this.decoded.set(ch, glyph);
    return glyph;
  }

  kerning(left: string, right: string): number {
    if (!this.pairs) {
      this.pairs = new Map();
      const { left: lefts, right: rights, pairs } = this.table.kerning;
      for (const pair of pairs ? pairs.split(",") : []) {
        const [l, r, value] = pair.split(" ").map(Number);
        for (const a of lefts[l]) for (const b of rights[r]) this.pairs.set(a + b, value);
      }
    }
    return this.pairs.get(left + right) ?? 0;
  }
}

function builtInTypeface(): Typeface {
  return (runState.builtIn ??= new Typeface({ font: FONT, missing: MISSING, glyphs: GLYPHS, kerning: KERNING }));
}

/** The part's own font `file`, read for every character of `content` and those asked of it before. */
function ownTypeface(file: unknown, content: string): Typeface {
  if (typeof file !== "string" || !file.trim()) {
    throw new Error(`text's font is the name of a .ttf or .otf file in the part's folder, like font: "Label.ttf"; got ${describeArgument(file)}`);
  }
  if (!runState.fontReader) throw new Error("text's font can only be read where parts are saved; build the part in parcad, with the font in its folder");
  const part = runState.importing.length ? runState.importing[runState.importing.length - 1].name : undefined;
  const key = `${part ?? ""}\n${file}`;
  const known = typefaces.get(key);
  const wanted = [...new Set(content.replace(/\n/g, ""))];
  if (known && wanted.every((ch) => known.asked.has(ch))) return known;
  // Asked again with every character so far, so kerning between old and new ones is in the table.
  const characters = [...new Set([...(known?.asked ?? []), ...wanted])].join("");
  const face = new Typeface(runState.fontReader(file, characters, part), file);
  typefaces.set(key, face);
  return face;
}

/** One glyph's line of the table, after its character: "advance stroke|depth:contour|…". */
function decodeGlyph(encoded: string): Glyph {
  const [head, ...contourText] = encoded.split("|");
  const [advance, stroke] = head.split(" ").map(Number);
  let xMin = Infinity;
  let xMax = -Infinity;
  let yMin = Infinity;
  let yMax = -Infinity;
  const contours = contourText.map((text) => {
    const colon = text.indexOf(":");
    const points = text
      .slice(colon + 1)
      .split(" ")
      .map((token): GlyphPoint => {
        const mark = token[0];
        const on = mark !== "~" && mark !== "^";
        const [x, y] = (on ? token : token.slice(1)).split(",").map(Number);
        return mark === "^" ? { x, y, on, cubic: true } : { x, y, on };
      });
    const n = points.length;
    points.forEach((p, i) => {
      // Controls bound the curve, which is all the height is used for: how deep to project.
      yMin = Math.min(yMin, p.y);
      yMax = Math.max(yMax, p.y);
      if (p.on) {
        xMin = Math.min(xMin, p.x);
        xMax = Math.max(xMax, p.x);
        return;
      }
      // A curve's own extremes in x, where it bulges past its ends: once per segment, at its first control.
      const a = points[(i - 1 + n) % n];
      if (!a.on) return;
      const poles = p.cubic ? [a.x, p.x, points[(i + 1) % n].x, points[(i + 2) % n].x] : [a.x, p.x, points[(i + 1) % n].x];
      for (const t of bulges(poles)) {
        const x = bernstein(poles, t);
        xMin = Math.min(xMin, x);
        xMax = Math.max(xMax, x);
      }
    });
    return { depth: Number(text.slice(0, colon)), points };
  });
  return { advance, stroke, xMin, xMax, yMin, yMax, contours };
}

/** A Bézier's value at `t`, from its poles along one axis. */
function bernstein(poles: number[], t: number): number {
  let row = poles;
  while (row.length > 1) row = row.slice(1).map((b, i) => row[i] + t * (b - row[i]));
  return row[0];
}

/** Where, strictly inside, a quadratic's or cubic's derivative along one axis vanishes. */
function bulges(poles: number[]): number[] {
  const inside = (t: number) => t > 0 && t < 1;
  if (poles.length === 3) {
    const [a, b, c] = poles;
    const denominator = a - 2 * b + c;
    return denominator === 0 ? [] : [(a - b) / denominator].filter(inside);
  }
  const [a, b, c, d] = poles;
  // The derivative over 3, (b − a)(1 − t)² + 2(c − b)(1 − t)t + (d − c)t², as qa t² + qb t + qc.
  const qa = -a + 3 * b - 3 * c + d;
  const qb = 2 * (a - 2 * b + c);
  const qc = b - a;
  if (Math.abs(qa) < 1e-12) return Math.abs(qb) < 1e-12 ? [] : [-qc / qb].filter(inside);
  const disc = qb * qb - 4 * qa * qc;
  if (disc < 0) return [];
  return [(-qb + Math.sqrt(disc)) / (2 * qa), (-qb - Math.sqrt(disc)) / (2 * qa)].filter(inside);
}

function glyphSection(points: GlyphPoint[], at: (x: number, y: number) => [number, number]): SectionEntry[] {
  // The table's contours start on-curve; anticlockwise is what a section takes.
  let area = 0;
  points.forEach((p, i) => {
    const q = points[(i + 1) % points.length];
    area += p.x * q.y - q.x * p.y;
  });
  const ordered = area >= 0 ? points : [points[0], ...points.slice(1).reverse()];
  // Each stretch from one on-curve point to the next: straight, a quadratic with its control, or a cubic with its two.
  type Stretch = { from: GlyphPoint; control?: GlyphPoint; cubic?: [GlyphPoint, GlyphPoint] };
  const stretches: Stretch[] = [];
  const n = ordered.length;
  for (let i = 0; i < n; i++) {
    const p = ordered[i];
    if (!p.on) continue;
    const next = ordered[(i + 1) % n];
    const controls = next.on ? [] : next.cubic ? [next, ordered[(i + 2) % n]] : [next];
    const end = ordered[(i + 1 + controls.length) % n];
    if (end.x === p.x && end.y === p.y) continue;
    // A control on the chord is a straight edge; the kernel would build a flat B-spline face.
    const chord = Math.hypot(end.x - p.x, end.y - p.y);
    const off = Math.max(0, ...controls.map((c) => Math.abs((end.x - p.x) * (c.y - p.y) - (end.y - p.y) * (c.x - p.x)) / chord));
    if (!(off > 0.01)) stretches.push({ from: p });
    else if (controls.length === 2) stretches.push({ from: p, cubic: [controls[0], controls[1]] });
    else stretches.push({ from: p, control: next });
  }
  const m = stretches.length;
  const ahead = (a: GlyphPoint, b: GlyphPoint, c: GlyphPoint) =>
    (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x) === 0 && (b.x - a.x) * (c.x - b.x) + (b.y - a.y) * (c.y - b.y) > 0;
  // Where stretch i begins, does the outline run straight on (no corner to draw)?
  // Two quadratics whose controls lie exactly in line through the point are one
  // curve there, which a single quadratic B-spline draws exactly; two collinear
  // lines are one line.
  // A cubic is always an entry of its own.
  const straight = (s: Stretch) => !s.control && !s.cubic;
  const through = (i: number) => {
    const before = stretches[(i - 1 + m) % m];
    const after = stretches[i];
    const p = after.from;
    if (before.control && after.control) return ahead(before.control, p, after.control);
    if (straight(before) && straight(after)) return ahead(before.from, p, stretches[(i + 1) % m].from);
    return false;
  };
  let first = 0;
  while (first < m && through(first)) first++;
  if (first === m) first = 0;
  const entries: SectionEntry[] = [];
  for (let k = 0; k < m; ) {
    const i = (first + k) % m;
    entries.push(at(stretches[i].from.x, stretches[i].from.y));
    const cubic = stretches[i].cubic;
    if (cubic) {
      entries.push({ bezier: cubic.map((c) => at(c.x, c.y)) });
      k++;
      continue;
    }
    if (!stretches[i].control) {
      k++;
      while (k < m && straight(stretches[(first + k) % m]) && through((first + k) % m)) k++;
      continue;
    }
    const run = [stretches[i]];
    k++;
    while (k < m && stretches[(first + k) % m].control && through((first + k) % m)) run.push(stretches[(first + k++) % m]);
    if (run.length === 1) {
      entries.push({ bezier: [at(run[0].control!.x, run[0].control!.y)] });
      continue;
    }
    // Knot spans in the ratio each joining point divides its two controls, so the B-spline passes through it.
    const knots = [0, 0, 0];
    let span = 1;
    let u = 0;
    for (let j = 1; j < run.length; j++) {
      u += span;
      knots.push(u);
      const p = run[j].from;
      const c0 = run[j - 1].control!;
      const c1 = run[j].control!;
      span *= Math.hypot(c1.x - p.x, c1.y - p.y) / Math.hypot(p.x - c0.x, p.y - c0.y);
    }
    u += span;
    knots.push(u, u, u);
    entries.push({ bspline: run.map((s) => at(s.control!.x, s.control!.y)), degree: 2, knots: knots.map((t) => t / u) });
  }
  return entries;
}

export { Typeface };
