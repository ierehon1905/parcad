/**
 * Writes `app/src/glyphs.ts`, the one font `text()` lays out, from the TTF
 * beside this file. Nothing reads a font at run time: every runner — the
 * window, the QuickJS sandbox, `tools/run.ts`, ParCAD web — gets the same
 * outlines from the generated module, and `glyphs.test.ts` regenerates it and
 * fails when it differs.
 *
 *     bun app/fonts/glyph-table.ts            # rewrite app/src/glyphs.ts
 *
 * fonts/README.md says how the TTF itself was cut from the upstream release.
 */
import opentype from "opentype.js";
import { readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
export const FONT_FILE = join(here, "Overpass-SemiBold.ttf");
export const TABLE_FILE = join(here, "../src/glyphs.ts");

/** The characters the table carries: printable ASCII, Latin-1, Cyrillic, and the signs labels use. */
export const CHARACTERS = (() => {
  const codes: number[] = [];
  const span = (from: number, to: number) => {
    for (let c = from; c <= to; c++) codes.push(c);
  };
  span(0x20, 0x7e);
  span(0xa1, 0xac);
  span(0xae, 0xff);
  span(0x401, 0x401);
  span(0x410, 0x44f);
  span(0x451, 0x451);
  for (const c of "–—‘’‚“”„…•€№←↑→↓↔ΩΔπ≈≠≤≥∅⌀√∞") codes.push(c.codePointAt(0)!);
  return [...new Set(codes)].map((c) => String.fromCodePoint(c));
})();

type P = [number, number];
/** A contour as the table stores it: on-curve points, and off-curve controls of quadratic segments. */
type Point = { x: number; y: number; on: boolean };

function contours(path: opentype.Path): Point[][] {
  const out: Point[][] = [];
  let current: Point[] = [];
  const same = (a: Point, x: number, y: number) => a.x === x && a.y === y;
  for (const c of path.commands) {
    if (c.type === "M") {
      if (current.length) out.push(current);
      current = [{ x: c.x, y: c.y, on: true }];
    } else if (c.type === "L") {
      if (!same(current[current.length - 1], c.x, c.y)) current.push({ x: c.x, y: c.y, on: true });
    } else if (c.type === "Q") {
      current.push({ x: c.x1, y: c.y1, on: false }, { x: c.x, y: c.y, on: true });
    } else if (c.type === "C") {
      throw new Error("a cubic outline: the table takes TrueType (quadratic) fonts only");
    } else if (c.type === "Z") {
      if (current.length) out.push(current);
      current = [];
    }
  }
  if (current.length) out.push(current);
  return out
    .map((contour) => {
      // The path repeats the first point to close; the table closes implicitly.
      const last = contour[contour.length - 1];
      if (contour.length > 1 && last.on && same(contour[0], last.x, last.y)) contour.pop();
      return contour;
    })
    .filter((contour) => contour.filter((p) => p.on).length + contour.length > 2);
}

/** The contour flattened into a closed polyline, each quadratic in `steps` chords. */
function flatten(contour: Point[], steps = 16): P[] {
  const out: P[] = [];
  const n = contour.length;
  for (let i = 0; i < n; i++) {
    const p = contour[i];
    if (!p.on) continue;
    out.push([p.x, p.y]);
    const next = contour[(i + 1) % n];
    if (!next.on) {
      const end = contour[(i + 2) % n];
      for (let s = 1; s < steps; s++) {
        const t = s / steps;
        const u = 1 - t;
        out.push([u * u * p.x + 2 * u * t * next.x + t * t * end.x, u * u * p.y + 2 * u * t * next.y + t * t * end.y]);
      }
    }
  }
  return out;
}

function signedArea(poly: P[]): number {
  let a = 0;
  for (let i = 0; i < poly.length; i++) {
    const [x0, y0] = poly[i];
    const [x1, y1] = poly[(i + 1) % poly.length];
    a += x0 * y1 - x1 * y0;
  }
  return a / 2;
}

function inside(point: P, poly: P[]): boolean {
  let hit = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i];
    const [xj, yj] = poly[j];
    if (yi > point[1] !== yj > point[1] && point[0] < ((xj - xi) * (point[1] - yi)) / (yj - yi) + xi) hit = !hit;
  }
  return hit;
}

/** How many other contours enclose each one: even is material, odd is a hole. */
function depths(polys: P[][]): number[] {
  return polys.map((poly, i) => {
    // A point a hair inside the contour's own first chord, off every vertex.
    const [a, b] = [poly[0], poly[1]];
    const probe: P = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
    return polys.filter((other, j) => j !== i && inside(probe, other)).length;
  });
}

/**
 * The thinnest stroke of a glyph, in font units: the smallest disk, over
 * points sampled along the outline, that touches the outline at the point
 * and again on the far side of the stroke, the two sides facing each other.
 * A disk that reaches a corner on either side — wedged into one, or across
 * the notch where an arch meets a stem — measures a junction, not a stroke.
 */
function thinnestStroke(polys: P[][], solid: boolean[]): number {
  type Seg = { a: P; b: P; n: P; cornerA: boolean; minX: number; maxX: number; minY: number; maxY: number };
  const segs: Seg[] = [];
  const CORNER = Math.cos((25 * Math.PI) / 180);
  polys.forEach((poly, k) => {
    // Material is left of an anticlockwise solid contour and right of an anticlockwise hole.
    const ccw = signedArea(poly) > 0;
    const left = ccw === solid[k];
    const m = poly.length;
    const direction = (i: number): P => {
      const a = poly[i % m];
      const b = poly[(i + 1) % m];
      const len = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
      return [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
    };
    const corner = (i: number) => {
      const before = direction((i - 1 + m) % m);
      const after = direction(i);
      return before[0] * after[0] + before[1] * after[1] < CORNER;
    };
    for (let i = 0; i < m; i++) {
      const a = poly[i];
      const b = poly[(i + 1) % m];
      const [dx, dy] = direction(i);
      if (a[0] === b[0] && a[1] === b[1]) continue;
      segs.push({ a, b, n: left ? [-dy, dx] : [dy, -dx], cornerA: corner(i), minX: Math.min(a[0], b[0]), maxX: Math.max(a[0], b[0]), minY: Math.min(a[1], b[1]), maxY: Math.max(a[1], b[1]) });
    }
  });
  const corners = segs.filter((seg) => seg.cornerA).map((seg) => seg.a);
  const nearCorner = (point: P, within: number) => corners.some((c) => Math.hypot(c[0] - point[0], c[1] - point[1]) < within);
  /**
   * The largest disk tangent at `p` on the material side, `n` pointing in,
   * that holds no point of the outline: over every segment, the least
   * |q − p|² / (2 n·(q − p)) for points q on it with n·(q − p) > 0, which is a
   * quadratic over a linear function of where q is along the segment.
   */
  const touching = (p: P, n: P): { r: number; q: P; seg: Seg } | undefined => {
    let best: { r: number; q: P; seg: Seg } | undefined;
    for (const seg of segs) {
      // r ≥ |q − p| / 2, so a segment whose box is 2r away cannot beat the best so far.
      if (best) {
        const gx = Math.max(seg.minX - p[0], 0, p[0] - seg.maxX);
        const gy = Math.max(seg.minY - p[1], 0, p[1] - seg.maxY);
        if (gx * gx + gy * gy >= 4 * best.r * best.r) continue;
      }
      const d: P = [seg.b[0] - seg.a[0], seg.b[1] - seg.a[1]];
      const w: P = [seg.a[0] - p[0], seg.a[1] - p[1]];
      const A = d[0] * d[0] + d[1] * d[1];
      const B = 2 * (w[0] * d[0] + w[1] * d[1]);
      const C = w[0] * w[0] + w[1] * w[1];
      const D = n[0] * d[0] + n[1] * d[1];
      const E = n[0] * w[0] + n[1] * w[1];
      const candidates = [0, 1];
      // Where the derivative of (A t² + B t + C) / (D t + E) vanishes: A D t² + 2 A E t + (B E − D C) = 0.
      const qa = A * D;
      const qb = 2 * A * E;
      const qc = B * E - D * C;
      if (Math.abs(qa) > 1e-12) {
        const disc = qb * qb - 4 * qa * qc;
        if (disc >= 0) candidates.push((-qb + Math.sqrt(disc)) / (2 * qa), (-qb - Math.sqrt(disc)) / (2 * qa));
      } else if (Math.abs(qb) > 1e-12) candidates.push(-qc / qb);
      for (const t of candidates) {
        if (!(t >= 0 && t <= 1)) continue;
        const along = D * t + E;
        if (along <= 1e-9) continue;
        const r = (A * t * t + B * t + C) / (2 * along);
        if (!best || r < best.r) best = { r, q: [seg.a[0] + t * d[0], seg.a[1] + t * d[1]], seg };
      }
    }
    return best;
  };
  let thinnest = Infinity;
  for (const seg of segs) {
    const length = Math.hypot(seg.b[0] - seg.a[0], seg.b[1] - seg.a[1]);
    const samples = Math.max(1, Math.ceil(length / 16));
    for (let s = 0; s < samples; s++) {
      const f = (s + 0.5) / samples;
      const p: P = [seg.a[0] + f * (seg.b[0] - seg.a[0]), seg.a[1] + f * (seg.b[1] - seg.a[1])];
      const contact = touching(p, seg.n);
      if (!contact || nearCorner(p, contact.r) || nearCorner(contact.q, contact.r)) continue;
      const facing = contact.seg.n[0] * seg.n[0] + contact.seg.n[1] * seg.n[1];
      // Within 25° of facing each other: two sides of one stroke, not the two sides of a corner.
      if (facing < -CORNER) thinnest = Math.min(thinnest, 2 * contact.r);
    }
  }
  return thinnest;
}

const number = (n: number) => String(Math.round(n * 2) / 2);

export function generate(fontBytes: Uint8Array): string {
  const font = opentype.parse(fontBytes.buffer.slice(fontBytes.byteOffset, fontBytes.byteOffset + fontBytes.byteLength) as ArrayBuffer);
  const os2 = font.tables.os2;
  const glyphs: string[] = [];
  const kept: string[] = [];
  const glyphOf = new Map<string, opentype.Glyph>();
  for (const ch of CHARACTERS) {
    const glyph = font.charToGlyph(ch);
    if (glyph.index === 0) continue;
    glyphOf.set(ch, glyph);
    const shape = contours(glyph.path);
    const polys = shape.map((c) => flatten(c));
    const depth = depths(polys);
    const stroke = shape.length ? thinnestStroke(polys, depth.map((d) => d % 2 === 0)) : 0;
    const encoded = shape
      .map((contour, k) => `${depth[k]}:${contour.map((p) => `${p.on ? "" : "~"}${number(p.x)},${number(p.y)}`).join(" ")}`)
      .join("|");
    kept.push(ch);
    glyphs.push(`  ${JSON.stringify(`${ch}${glyph.advanceWidth} ${Number.isFinite(stroke) ? Math.round(stroke) : 0}${encoded ? `|${encoded}` : ""}`)},`);
  }
  // Kerning as classes: characters with the same row (as a left neighbour)
  // share a left class, and with the same column a right class; the table
  // keeps one value per pair of classes that kern.
  const row = (left: string) => kept.map((right) => font.getKerningValue(glyphOf.get(left)!, glyphOf.get(right)!));
  const leftClasses = new Map<string, { chars: string; row: number[] }>();
  for (const left of kept) {
    const r = row(left);
    if (r.every((k) => k === 0)) continue;
    const key = r.join(",");
    const known = leftClasses.get(key);
    if (known) known.chars += left;
    else leftClasses.set(key, { chars: left, row: r });
  }
  const lefts = [...leftClasses.values()];
  const rightClasses = new Map<string, { chars: string; column: number[] }>();
  kept.forEach((right, j) => {
    const column = lefts.map((l) => l.row[j]);
    if (column.every((k) => k === 0)) return;
    const key = column.join(",");
    const known = rightClasses.get(key);
    if (known) known.chars += right;
    else rightClasses.set(key, { chars: right, column });
  });
  const rights = [...rightClasses.values()];
  const values: string[] = [];
  lefts.forEach((_, i) => rights.forEach((r, j) => r.column[i] && values.push(`${i} ${j} ${r.column[i]}`)));
  const missing = CHARACTERS.filter((ch) => !glyphOf.has(ch));
  const hash = createHash("sha256").update(fontBytes).digest("hex").slice(0, 16);
  const name = font.names.fullName?.en ?? "";
  const version = (font.names.version?.en ?? "").replace(/;.*/, "");
  return [
    `// Generated by app/fonts/glyph-table.ts from ${FONT_FILE.split("/").pop()} (sha256 ${hash}). Do not edit.`,
    `// ${font.names.copyright?.en ?? ""} SIL Open Font License 1.1: app/fonts/OFL.txt.`,
    `// Each glyph: "<character>advance thinnestStroke|depth:contour|…", font units; a contour's points are on-curve, "~" marks a quadratic control.`,
    ``,
    `/** The font, in its own units. */`,
    `export const FONT = ${JSON.stringify({ name, version, unitsPerEm: font.unitsPerEm, capHeight: os2.sCapHeight, xHeight: os2.sxHeight, ascender: font.ascender, descender: font.descender, lineGap: font.tables.hhea.lineGap })} as const;`,
    ``,
    `/** Characters the font has no glyph for, of those the table asked for. */`,
    `export const MISSING: string = ${JSON.stringify(missing.join(""))};`,
    ``,
    `/** One glyph a string, its character first; a list of strings costs a script almost nothing to load. */`,
    `export const GLYPHS: string[] = [`,
    ...glyphs,
    `];`,
    ``,
    `/** Kerning: \`left\` and \`right\` are classes of characters, and each of \`pairs\` is "leftClass rightClass adjustment", font units. */`,
    `export const KERNING = {`,
    `  left: ${JSON.stringify(lefts.map((l) => l.chars))} as string[],`,
    `  right: ${JSON.stringify(rights.map((r) => r.chars))} as string[],`,
    `  pairs: ${JSON.stringify(values.join(","))} as string,`,
    `};`,
    ``,
  ].join("\n");
}

if (import.meta.main) {
  const font = process.argv[2] ?? FONT_FILE;
  const out = process.argv[3] ?? TABLE_FILE;
  writeFileSync(out, generate(readFileSync(font)));
  console.log(`wrote ${out}`);
}
