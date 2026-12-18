import { describe, expect, test } from "bun:test";
import { afterEach } from "bun:test";
import * as dsl from "./dsl";
import { __parcadReadFontsWith, __parcadReadPartsWith, box, build, importPart, svgPath, text, type FontTable } from "./dsl";
import { FONT, GLYPHS, KERNING } from "./glyphs";

type P = [number, number];
type Node = Record<string, unknown> & { op: string };

/** A glyph's line of the table. */
const line = (ch: string) => GLYPHS.find((g) => String.fromCodePoint(g.codePointAt(0)!) === ch)!.slice(ch.length);

/** A glyph's filled area in font units², closed form: each contour's polygon of on-curve points plus 2/3 of each quadratic's control triangle. */
function tableArea(ch: string): number {
  const [, ...contours] = line(ch).split("|");
  let total = 0;
  for (const contour of contours) {
    const depth = Number(contour.slice(0, contour.indexOf(":")));
    const points = contour
      .slice(contour.indexOf(":") + 1)
      .split(" ")
      .map((t) => ({ on: t[0] !== "~", p: (t[0] === "~" ? t.slice(1) : t).split(",").map(Number) as P }));
    let area = 0;
    const on = points.filter((q) => q.on).map((q) => q.p);
    on.forEach((p, i) => {
      const q = on[(i + 1) % on.length];
      area += (p[0] * q[1] - q[0] * p[1]) / 2;
    });
    points.forEach((q, i) => {
      if (q.on) return;
      const a = points[(i - 1 + points.length) % points.length].p;
      const b = points[(i + 1) % points.length].p;
      area += ((2 / 3) * ((q.p[0] - a[0]) * (b[1] - a[1]) - (q.p[1] - a[1]) * (b[0] - a[0]))) / 2;
    });
    total += (depth % 2 === 0 ? 1 : -1) * Math.abs(area);
  }
  return total;
}

/** A section's signed area in mm², by Green's theorem: exact on lines, and Gauss–Legendre on each polynomial span (exact for these degrees). */
function sectionArea(profile: unknown[]): number {
  const corners: { at: P; then?: Record<string, unknown> }[] = [];
  for (const entry of profile) {
    if (Array.isArray(entry)) corners.push({ at: entry as P });
    else corners[corners.length - 1].then = entry as Record<string, unknown>;
  }
  const gauss = [-Math.sqrt(3 / 5), 0, Math.sqrt(3 / 5)].map((x, i) => ({ x, w: [5 / 9, 8 / 9, 5 / 9][i] }));
  let area = 0;
  corners.forEach(({ at: a, then }, i) => {
    const b = corners[(i + 1) % corners.length].at;
    if (!then) {
      area += (a[0] * b[1] - b[0] * a[1]) / 2;
      return;
    }
    if (then.through) {
      // The circle through three points, and the signed angle swept from a past m to b.
      const m = then.through as P;
      const d = 2 * (a[0] * (m[1] - b[1]) + m[0] * (b[1] - a[1]) + b[0] * (a[1] - m[1]));
      const sq = (p: P) => p[0] * p[0] + p[1] * p[1];
      const cx = (sq(a) * (m[1] - b[1]) + sq(m) * (b[1] - a[1]) + sq(b) * (a[1] - m[1])) / d;
      const cy = (sq(a) * (b[0] - m[0]) + sq(m) * (a[0] - b[0]) + sq(b) * (m[0] - a[0])) / d;
      const r2 = (a[0] - cx) ** 2 + (a[1] - cy) ** 2;
      const angle = (p: P) => Math.atan2(p[1] - cy, p[0] - cx);
      const turn = (x: number) => ((x % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI);
      const ccw = turn(angle(m) - angle(a)) < turn(angle(b) - angle(a));
      const sweep = ccw ? turn(angle(b) - angle(a)) : -turn(angle(a) - angle(b));
      area += (cx * (b[1] - a[1]) - cy * (b[0] - a[0])) / 2 + (r2 / 2) * sweep;
      return;
    }
    const poles: P[] = [a, ...((then.bezier ?? then.bspline) as P[]), b];
    const degree = then.bezier ? poles.length - 1 : (then.degree as number);
    const knots = (then.knots as number[] | undefined) ?? [...Array(degree + 1).fill(0), ...Array(degree + 1).fill(1)];
    // de Boor at u, with the derivative from the last two points of the pyramid.
    const at = (u: number): { p: P; d: P } => {
      let k = degree;
      while (k < knots.length - degree - 2 && u >= knots[k + 1]) k++;
      const d = poles.slice(k - degree, k + 1).map((p) => [...p]) as P[];
      let derivative: P = [0, 0];
      for (let r = 1; r <= degree; r++) {
        for (let j = degree; j >= r; j--) {
          const left = knots[j + k - degree];
          const right = knots[j + 1 + k - r];
          const alpha = (u - left) / (right - left);
          if (r === degree) derivative = [(degree * (d[j][0] - d[j - 1][0])) / (right - left), (degree * (d[j][1] - d[j - 1][1])) / (right - left)];
          d[j] = [(1 - alpha) * d[j - 1][0] + alpha * d[j][0], (1 - alpha) * d[j - 1][1] + alpha * d[j][1]];
        }
      }
      return { p: d[degree], d: derivative };
    };
    for (let k = degree; k < knots.length - degree - 1; k++) {
      const [u0, u1] = [knots[k], knots[k + 1]];
      if (u1 <= u0) continue;
      for (const { x, w } of gauss) {
        const { p, d } = at(u0 + ((x + 1) / 2) * (u1 - u0));
        area += ((w * (u1 - u0)) / 2) * ((p[0] * d[1] - p[1] * d[0]) / 2);
      }
    }
  });
  return area;
}

/** A point of the plane moved by the turns about Z and moves above it, innermost first. */
type Place = (p: P) => P;
type V3 = { x: number; y: number; z: number };

/** Every `[x, y]` inside a profile entry, placed. */
function placed(entry: unknown, place: Place): unknown {
  if (Array.isArray(entry)) {
    if (entry.length === 2 && entry.every((n) => typeof n === "number")) return place(entry as P);
    return entry.map((e) => placed(e, place));
  }
  if (entry && typeof entry === "object") return Object.fromEntries(Object.entries(entry).map(([k, v]) => [k, placed(v, place)]));
  return entry;
}

/** Every extrude of a built part, its profile where it stands, with whether a cut takes it away. */
function extrusions(doc: { nodes: Node[]; root: number }): { profile: unknown[]; height: number; sign: number }[] {
  const out: { profile: unknown[]; height: number; sign: number }[] = [];
  const walk = (id: number, sign: number, place: Place) => {
    const node = doc.nodes[id];
    if (node.op === "extrude") out.push({ profile: (node.profile as unknown[]).map((e) => placed(e, place)), height: node.height as number, sign });
    else if (node.op === "difference") {
      walk(node.base as number, sign, place);
      (node.tools as number[]).forEach((c) => walk(c, -sign, place));
    } else if (node.op === "translate") {
      const by = node.by as { x: number; y: number };
      walk(node.child as number, sign, ([x, y]) => place([x + by.x, y + by.y]));
    } else if (node.op === "rotate" && (node.axis as V3).x === 0 && (node.axis as V3).y === 0) {
      const turn = (Math.sign((node.axis as V3).z) * (node.degrees as number) * Math.PI) / 180;
      const [c, s] = [Math.cos(turn), Math.sin(turn)];
      walk(node.child as number, sign, ([x, y]) => place([x * c - y * s, x * s + y * c]));
    } else if (Array.isArray(node.children)) (node.children as number[]).forEach((c) => walk(c, sign, place));
    else if (typeof node.child === "number") walk(node.child, sign, place);
  };
  walk(doc.root, 1, (p) => p);
  return out;
}

const docOf = (shape: ReturnType<typeof text>) => build(shape) as unknown as { nodes: Node[]; root: number };

describe("text", () => {
  test("a glyph's sections enclose the table's own area: smooth runs merged into B-splines lose nothing", () => {
    const size = 10;
    const scale = size / FONT.capHeight;
    for (const ch of ["o", "e", "a", "g", "S", "8", "@", "Ж", "ф", "&"]) {
      const area = extrusions(docOf(text(ch, size, 1, { minStroke: 0 }))).reduce((sum, e) => sum + e.sign * sectionArea(e.profile), 0);
      expect(area).toBeCloseTo(tableArea(ch) * scale * scale, 9);
    }
  });

  test("merging smooth runs makes fewer section entries than the table has curves", () => {
    const [outer] = extrusions(docOf(text("o", 10, 1)));
    expect(outer.profile.length).toBeLessThan(4);
  });

  test("a word spans its advances and kerning, first glyph's ink to last glyph's ink", () => {
    // Letters of straight strokes only, so the ink's ends are corners of the sections.
    const word = "AVATAX";
    const glyph = (ch: string) => {
      const [head, ...contours] = line(ch).split("|");
      const xs = contours.flatMap((c) =>
        c
          .slice(c.indexOf(":") + 1)
          .split(" ")
          .filter((t) => t[0] !== "~")
          .map((t) => Number(t.split(",")[0])),
      );
      return { advance: Number(head.split(" ")[0]), xMin: Math.min(...xs), xMax: Math.max(...xs) };
    };
    const kern = (a: string, b: string) => {
      const l = KERNING.left.findIndex((c) => c.includes(a));
      const r = KERNING.right.findIndex((c) => c.includes(b));
      const hit = KERNING.pairs.split(",").find((p) => p.startsWith(`${l} ${r} `));
      return hit ? Number(hit.split(" ")[2]) : 0;
    };
    let pen = 0;
    for (let i = 0; i < word.length - 1; i++) pen += glyph(word[i]).advance + kern(word[i], word[i + 1]);
    const width = (pen + glyph(word[word.length - 1]).xMax - glyph(word[0]).xMin) * (8 / FONT.capHeight);
    const xs = extrusions(docOf(text(word, 8, 1))).flatMap((e) => e.profile.filter(Array.isArray).map((p) => (p as P)[0]));
    expect(Math.max(...xs) - Math.min(...xs)).toBeCloseTo(width, 9);
    expect(Math.max(...xs) + Math.min(...xs)).toBeCloseTo(0, 9);
  });

  test("a character the font lacks is refused by name", () => {
    expect(() => text("PWR ★", 4, 1)).toThrow('text has no glyph for "★" (U+2605)');
  });

  test("a stroke under the floor is refused with the size that holds it", () => {
    expect(() => text("mama", 2, 1)).toThrow(/text strokes are 0\.\d+ mm at size 2 \(thinnest in "[ma]"\), under minStroke 0\.3 mm.*Size \d+(\.\d)? holds it/);
    expect(() => text("mama", 2, 1, { minStroke: 0.1 })).not.toThrow();
  });

  test("options the function does not take name the one it does", () => {
    expect(() => text("A", 4, 1, { spacing: 1 } as never)).toThrow('"spacing" (write letterSpacing instead)');
    expect(() => text("A", 4, 1, { typeface: "Arial.ttf" } as never)).toThrow('"typeface" (write font instead)');
    expect(() => text("A", { size: 4 } as never, 1)).toThrow("OpenSCAD form");
  });

  test("lines are centred together on the capitals", () => {
    const xs = extrusions(docOf(text("AB\nCDEF", 5, 1))).flatMap((e) => e.profile.filter(Array.isArray).map((p) => p as P));
    const ys = xs.map((p) => p[1]);
    // Two lines: the top capital at +h, the last baseline at −h, h = (cap + line pitch) / 2.
    const pitch = Number((((FONT.ascender - FONT.descender + FONT.lineGap) * 5) / FONT.capHeight).toFixed(3));
    expect(Math.max(...ys)).toBeCloseTo((5 + pitch) / 2, 2);
  });
});

describe("a part's own font", () => {
  afterEach(() => {
    __parcadReadFontsWith(undefined);
    __parcadReadPartsWith(undefined, {});
  });

  /** A reader handing out the built-in table for the characters asked, as the Rust reader does for Overpass. */
  const builtInReader = (asked: [string, string, string | undefined][]) => (file: string, characters: string, part: string | undefined): FontTable => {
    asked.push([file, characters, part]);
    const has = new Set(GLYPHS.map((g) => String.fromCodePoint(g.codePointAt(0)!)));
    return {
      font: FONT,
      missing: [...characters].filter((ch) => !has.has(ch)).join(""),
      glyphs: GLYPHS.filter((g) => characters.includes(String.fromCodePoint(g.codePointAt(0)!))),
      kerning: KERNING,
    };
  };

  test("laid out exactly as the built-in font when its table is the same, layout and placements unchanged", () => {
    __parcadReadFontsWith(builtInReader([]));
    expect(build(text("AVo 10", 8, 1, { font: "Same.ttf" }))).toEqual(build(text("AVo 10", 8, 1)));
    const on = { on: { circle: 20 } } as const;
    expect(build(text("AVo", 4, 1, { font: "Same.ttf", ...on }))).toEqual(build(text("AVo", 4, 1, on)));
    expect(build(text("OB", 8, 3, { font: "Same.ttf", stencil: true }))).toEqual(build(text("OB", 8, 3, { stencil: true })));
  });

  test("the runner is asked once per new character, again with every character so far", () => {
    const asked: [string, string, string | undefined][] = [];
    __parcadReadFontsWith(builtInReader(asked));
    text("AV\nAV", 5, 1, { font: "Label.ttf" });
    text("VA", 5, 1, { font: "Label.ttf" });
    text("Ao", 5, 1, { font: "Label.ttf" });
    expect(asked).toEqual([
      ["Label.ttf", "AV", undefined],
      ["Label.ttf", "AVo", undefined],
    ]);
  });

  test("an imported part's font is read from that part's folder", () => {
    const asked: [string, string, string | undefined][] = [];
    __parcadReadFontsWith(builtInReader(asked));
    __parcadReadPartsWith(() => 'return text("TAG", 5, 1, { font: "Tag.otf" });', dsl as Record<string, unknown>);
    importPart("Labels/tag");
    expect(asked).toEqual([["Tag.otf", "TAG", "Labels/tag"]]);
  });

  test("a CFF font's cubics are cubic bezier entries, enclosing the area the curves do", () => {
    // A ring of four cubics, each a quarter circle of radius 500 by the usual 0.5523 handle.
    const k = 0.5523 * 500;
    const ring = (r: number, h: number) =>
      [`${r},0`, `^${r},${h}`, `^${h},${r}`, `0,${r}`, `^${-h},${r}`, `^${-r},${h}`, `${-r},0`, `^${-r},${-h}`, `^${-h},${-r}`, `0,${-r}`, `^${h},${-r}`, `^${r},${-h}`].join(" ");
    const table: FontTable = {
      font: { ...FONT },
      missing: "",
      glyphs: [`O1100 300|0:${ring(500, k)}|1:${ring(300, 0.5523 * 300)}`],
      kerning: { left: [], right: [], pairs: "" },
    };
    __parcadReadFontsWith(() => table);
    const [outer, inner] = extrusions(docOf(text("O", 14, 1, { font: "Ring.otf" })));
    const beziers = outer.profile.filter((e) => !Array.isArray(e)) as { bezier: P[] }[];
    expect(beziers.length).toBe(4);
    expect(beziers.every((e) => e.bezier.length === 2)).toBe(true);
    // Four of one cubic quarter's area, by Green's theorem over 20,000 chords.
    const cubicArea = (r: number, h: number) => {
      const poles: P[] = [[r, 0], [r, h], [h, r], [0, r]];
      let area = 0;
      let prev = poles[0];
      for (let i = 1; i <= 20000; i++) {
        const t = i / 20000;
        const u = 1 - t;
        const p: P = [0, 1].map((c) => u * u * u * poles[0][c] + 3 * u * u * t * poles[1][c] + 3 * u * t * t * poles[2][c] + t * t * t * poles[3][c]) as P;
        area += (prev[0] * p[1] - p[0] * prev[1]) / 2;
        prev = p;
      }
      return 4 * area;
    };
    const scale = 14 / FONT.capHeight;
    const area = sectionArea(outer.profile) * outer.sign + sectionArea(inner.profile) * inner.sign;
    expect(area).toBeCloseTo((cubicArea(500, k) - cubicArea(300, 0.5523 * 300)) * scale * scale, 6);
  });

  test("a character the font lacks is refused naming the font", () => {
    __parcadReadFontsWith(builtInReader([]));
    expect(() => text("A★", 4, 1, { font: "Label.ttf" })).toThrow('text has no glyph for "★" (U+2605) in Label.ttf');
  });

  test("outlines that cross are refused, naming how to remove the overlaps", () => {
    __parcadReadFontsWith((file, characters) => ({ ...builtInReader([])(file, characters, undefined), overlapping: "A" }));
    expect(() => text("VA", 4, 1, { font: "Variable.ttf" })).toThrow(/draws "A" \(U\+0041\) with outlines that cross.*removeOverlaps/);
    expect(() => text("V", 4, 1, { font: "Variable.ttf" })).not.toThrow();
  });

  test("a runner that reads no fonts, and a font that is not a name, are refused", () => {
    expect(() => text("A", 4, 1, { font: "Label.ttf" })).toThrow("where parts are saved");
    __parcadReadFontsWith(builtInReader([]));
    expect(() => text("A", 4, 1, { font: 12 } as never)).toThrow('like font: "Label.ttf"');
  });

  test("the reader's own refusal reaches the script unchanged", () => {
    __parcadReadFontsWith((file) => {
      throw new Error(`text's font ${JSON.stringify(file)} is not in the part's folder`);
    });
    expect(() => text("A", 4, 1, { font: "Gone.ttf" })).toThrow(`text's font "Gone.ttf" is not in the part's folder`);
  });
});

describe("svgPath", () => {
  const areaOf = (shape: ReturnType<typeof svgPath>) => extrusions(docOf(shape)).reduce((sum, e) => sum + e.sign * sectionArea(e.profile), 0);

  test("a square with a hole drawn the other way is a frame, and drawn the same way is filled unless evenodd", () => {
    expect(areaOf(svgPath("M0 0 h20 v20 h-20 z M5 5 v10 h10 v-10 z", 1))).toBeCloseTo(300, 9);
    expect(areaOf(svgPath("M0 0 h20 v20 h-20 z M5 5 h10 v10 h-10 z", 1))).toBeCloseTo(400, 9);
    expect(areaOf(svgPath("M0 0 h20 v20 h-20 z M5 5 h10 v10 h-10 z", 1, { fillRule: "evenodd" }))).toBeCloseTo(300, 9);
  });

  test("a circle of two arcs, written with flags run together, is an exact circle", () => {
    const shape = svgPath("M0 10a10 10 0 1020 0a10 10 0 10-20 0z", 1);
    const [only] = extrusions(docOf(shape));
    expect(only.profile.filter((e) => !Array.isArray(e))).toEqual([{ through: expect.any(Array) }, { through: expect.any(Array) }]);
    expect(areaOf(shape)).toBeCloseTo(100 * Math.PI, 9);
  });

  test("cubic and quadratic shorthands reflect the previous control", () => {
    // A smooth S-curve band and its reflected twin enclose the same area as written out in full.
    const short = svgPath("M0 0 C 5 10, 15 10, 20 0 S 35 -10, 40 0 L 40 5 L 0 5 Z", 1);
    const full = svgPath("M0 0 C 5 10, 15 10, 20 0 C 25 -10, 35 -10, 40 0 L 40 5 L 0 5 Z", 1);
    expect(areaOf(short)).toBeCloseTo(areaOf(full), 9);
    const q = svgPath("M0 0 Q 10 10 20 0 T 40 0 L 40 -5 L 0 -5 Z", 1);
    const qFull = svgPath("M0 0 Q 10 10 20 0 Q 30 -10 40 0 L 40 -5 L 0 -5 Z", 1);
    expect(areaOf(q)).toBeCloseTo(areaOf(qFull), 9);
  });

  test("width scales the outline, and y is flipped so it reads as drawn", () => {
    const shape = svgPath("M0 0 L 10 0 L 10 2 L 0 20 Z", 1, { width: 5 });
    const pts = extrusions(docOf(shape))[0].profile.filter(Array.isArray) as P[];
    expect(Math.max(...pts.map((p) => p[0])) - Math.min(...pts.map((p) => p[0]))).toBeCloseTo(5, 9);
    // The point at SVG y = 20 (bottom of the page) ends lowest.
    expect(Math.min(...pts.map((p) => p[1]))).toBeCloseTo(-5, 9);
  });

  test("paths given one viewBox keep where they stand in the drawing", () => {
    const drawing = { viewBox: [0, 0, 100, 50] as [number, number, number, number], width: 50 };
    const corner = (d: string) => extrusions(docOf(svgPath(d, 1, drawing)))[0].profile.filter(Array.isArray) as P[];
    // 0.5 mm per unit, centred on the viewBox's middle (50, 25), y flipped.
    const topLeft = corner("M0 0 h10 v10 h-10 z");
    const bottomRight = corner("M90 40 h10 v10 h-10 z");
    expect(Math.min(...topLeft.map((p) => p[0]))).toBeCloseTo(-25, 9);
    expect(Math.max(...topLeft.map((p) => p[1]))).toBeCloseTo(12.5, 9);
    expect(Math.max(...bottomRight.map((p) => p[0]))).toBeCloseTo(25, 9);
    expect(Math.min(...bottomRight.map((p) => p[1]))).toBeCloseTo(-12.5, 9);
  });

  test("a viewBox that is not four numbers with a size is refused, naming its form", () => {
    expect(() => svgPath("M0 0 h1 v1 z", 1, { viewBox: [0, 0, 10] as never })).toThrow("[x, y, width, height]");
    expect(() => svgPath("M0 0 h1 v1 z", 1, { viewBox: [0, 0, 10, 0] })).toThrow("above zero");
    expect(() => svgPath("M0 0 h1 v1 z", 1, { viewBox: [0, 0, 10, 10], on: { circle: 20 } })).toThrow("viewBox or on, not both");
  });

  test("an SVG file is refused, naming what to copy", () => {
    expect(() => svgPath('<svg><path d="M0 0 L1 0 L0 1 Z"/></svg>', 1)).toThrow('copy what is inside d="…"');
  });

  test("subpaths that cross are refused", () => {
    expect(() => svgPath("M0 0 h10 v10 h-10 z M5 5 h10 v10 h-10 z", 1)).toThrow("cross each other");
  });

  test("a bad path names where it stopped reading", () => {
    expect(() => svgPath("M0 0 L 10 Q", 1)).toThrow(/at character \d+/);
  });

  test("an engraving builds a cut of the plate", () => {
    const doc = docOf(box(30, 30, 3).cut(svgPath("M0 0 h10 v10 h-10 z", 2)));
    expect(doc.nodes[doc.root].op).not.toBe("extrude");
  });
});

describe("text on a path or a solid", () => {
  // "I" is one rectangle, so its four corners say where the letter went.
  const corners = (shape: ReturnType<typeof text>) => extrusions(docOf(shape))[0].profile.filter(Array.isArray) as P[];
  const middle = (pts: P[]) => [pts.reduce((a, p) => a + p[0], 0) / pts.length, pts.reduce((a, p) => a + p[1], 0) / pts.length];

  test("on a circle the letter's middle is on the circle, over the top, and under the bottom flipped", () => {
    const [x, y] = middle(corners(text("I", 5, 1, { on: { circle: 20 } })));
    expect(x).toBeCloseTo(0, 9);
    expect(y).toBeCloseTo(20, 9);
    const [fx, fy] = middle(corners(text("I", 5, 1, { on: { circle: 20, flip: true } })));
    expect(fx).toBeCloseTo(0, 9);
    expect(fy).toBeCloseTo(-20, 9);
  });

  test("along a straight path, align puts the text at its start or middle", () => {
    const left = corners(text("I", 5, 1, { align: "left", on: { path: [[0, 0], [50, 0]] } }));
    expect(Math.min(...left.map((p) => p[0]))).toBeCloseTo(0, 9);
    const [cx] = middle(corners(text("I", 5, 1, { on: { path: [[0, 0], [50, 0]] } })));
    expect(cx).toBeCloseTo(25, 9);
  });

  test("on a solid the letters are kept between two copies of the surface, height apart", () => {
    const doc = docOf(text("AB", 5, 2, { on: { cylinder: 20 } }));
    const root = doc.nodes[doc.root];
    expect(root.op).toBe("difference");
    const inner = doc.nodes[(root.tools as number[])[0]];
    const innerCylinder = doc.nodes[inner.child as number];
    expect(innerCylinder).toMatchObject({ op: "cylinder", r: 19 });
    const kept = doc.nodes[root.base as number];
    expect(kept.op).toBe("intersection");
  });

  test("placements refuse what they do not take, naming the fix", () => {
    expect(() => text("A", 5, 1, { on: { cylinder: 20, sphere: 20 } as never })).toThrow("on names one of");
    expect(() => text("A", 5, 1, { on: { cylinder: 20, latitude: 10 } as never })).toThrow('"latitude"');
    expect(() => text("A", 5, 1, { on: { sphere: 20, latitude: 100 } })).toThrow("latitude is -90 to 90");
    expect(() => text("A", 5, 1, { on: { spiral: 20 } as never })).toThrow("needs pitch");
    expect(() => text("LONG WORDS", 5, 1, { on: { path: [[0, 0], [10, 0]] } })).toThrow("more than the path's");
    expect(() => text("A", 5, 50, { on: { sphere: 20 } })).toThrow("thicker than the sphere's radius");
    expect(() => text("A", 5, 1, { wrap: { cylinder: 20 } } as never)).toThrow('"wrap" (write on instead)');
  });

  test("a stencil keeps a strip across each counter", () => {
    const plain = extrusions(docOf(text("O", 10, 1))).length;
    const stencilled = extrusions(docOf(text("O", 10, 1, { stencil: true })));
    expect(stencilled.length).toBe(plain + 1);
    const strip = stencilled[stencilled.length - 1].profile as P[];
    expect(Math.max(...strip.map((p) => p[0])) - Math.min(...strip.map((p) => p[0]))).toBeCloseTo(1.2, 9);
    expect(() => text("O", 10, 1, { stencil: 12 })).toThrow("bridges' width");
  });

  test("svgPath takes the same placements", () => {
    const doc = docOf(svgPath("M0 0 h10 v10 h-10 z", 1, { on: { sphere: 30 } }));
    expect(doc.nodes[doc.root].op).toBe("difference");
  });
});
