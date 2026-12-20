import { isObject, list, unknownKeys } from "../selectors";
import { apply as applyAffine, isSimilarity, readSvg } from "../svg-file";
import { extrude, requireSizes, union } from "./primitives";
import { type SectionEntry } from "./section";
import { describeArgument } from "./selections";
import { Shape } from "./shape";
import { svgCovering, svgFlattenWithin, svgRegion, type SvgRegion } from "./svg-cover";
import { checkPlacement, placePieces, type Piece, type TextPlacement } from "./text-layout";

/**
 * An SVG path as a solid, for an icon, a logo or an outline drawn elsewhere:
 * flat in XY as a viewer shows it from above, centred on its outline and on
 * its thickness; `.cut()` or `.union()` it like `text`.
 *
 * - `d` is a `<path>`'s `d`, or a list of them; a whole `<svg>` file is refused.
 * - One SVG unit is `scale` mm (1 by default), or `width` sets the width in mm.
 * - `viewBox: [x, y, w, h]` centres it on the drawing's viewBox instead, and
 *   `width` is then the viewBox's: paths given the same `viewBox` and `width`
 *   line up as drawn.
 * - `height` is the full thickness along Z.
 * - Filled by `fillRule`, `"nonzero"` (SVG's default) or `"evenodd"`;
 *   subpaths may nest but not cross.
 *
 * @example
 *     // a 24-unit heart icon, 20 mm wide, raised 1 mm on a 3 mm plate, with a dot of a second colour on it
 *     const drawing = { viewBox: [0, 0, 24, 24], width: 20 };
 *     const heart = svgPath("M12 21 L3.5 12.5 A5 5 0 0 1 12 6 A5 5 0 0 1 20.5 12.5 Z", 1, drawing);
 *     const dot = svgPath("M10 11 A2 2 0 1 0 14 11 A2 2 0 1 0 10 11 Z", 1, drawing);
 *     return { plate: box(30, 30, 3).at(0, 0, 1.5).union(heart.at(0, 0, 3.5)), dot: dot.at(0, 0, 4.5) };
 *
 * @remarks
 * A whole `<svg>` file is refused because its transforms and other elements
 * are not read. Lines, quadratic and cubic Béziers are built exactly as
 * section entries; a circular arc is an exact arc, and an elliptical one a `curve` entry
 * certified within 0.001 mm. A stroke's width is not read: only the filled
 * outline is built, so a line icon must be converted to outlines first
 * (Inkscape: Path › Stroke to Path).
 */
export function svgPath(d: string | string[], height: number, options: SvgOptions = {}): Shape {
  const paths = typeof d === "string" ? [d] : d;
  const call = `svgPath(${describeArgument(typeof d === "string" && d.length > 40 ? `${d.slice(0, 40)}…` : d)}, ${describeArgument(height)})`;
  if (!Array.isArray(paths) || !paths.length || paths.some((p) => typeof p !== "string")) {
    throw new Error(`svgPath takes a path's d attribute as a string, or a list of them, then a thickness in mm: svgPath("M0 0 L10 0 L5 8 Z", 2). Got ${call}.`);
  }
  if (paths.some((p) => p.includes("<"))) {
    throw new Error(`svgPath takes the d attribute of each <path>, not the SVG file: copy what is inside d="…". Transforms, <circle> and <rect> are not read; Inkscape's Path › Object to Path makes everything a path.`);
  }
  requireSizes("svgPath", 'svgPath takes a path d string, then a thickness in mm above zero: svgPath("M0 0 L10 0 L5 8 Z", 2)', [height], "above zero");
  if (!isObject(options)) throw new Error("svgPath's third argument is an options object, { scale, width, viewBox, fillRule, on }");
  const unknown = unknownKeys(options as Record<string, unknown>, SVG_KEYS, (key) => (key === "size" ? "width" : undefined));
  if (unknown) throw new Error(`svgPath's options ${unknown}; it takes ${list(SVG_KEYS.map((k) => `\`${k}\``))}`);
  const fillRule = options.fillRule ?? "nonzero";
  if (fillRule !== "nonzero" && fillRule !== "evenodd") throw new Error(`svgPath fillRule is "nonzero" or "evenodd"; got ${describeArgument(fillRule)}`);
  if (options.scale !== undefined && options.width !== undefined) throw new Error("svgPath takes scale or width, not both: width sets the scale");
  if (options.viewBox !== undefined && options.on !== undefined) {
    throw new Error("svgPath takes viewBox or on, not both: viewBox places a path where the drawing has it, on places it along a curve or surface. Drop viewBox and give the one path its own width");
  }

  const subpaths = paths.flatMap((p) => parseSvgPath(p));
  if (!subpaths.length) throw new Error(`svgPath found no closed outline in ${call}; a path starts with M`);
  const box = options.viewBox === undefined ? svgBounds(subpaths) : viewBoxBounds(options.viewBox);
  const drawnWidth = box.maxX - box.minX;
  let scale = options.scale ?? 1;
  if (options.width !== undefined) {
    if (!(typeof options.width === "number" && options.width > 0)) throw new Error(`svgPath width is mm, above zero; got ${describeArgument(options.width)}`);
    if (!(drawnWidth > 0)) throw new Error("svgPath cannot set the width of an outline with no width");
    scale = options.width / drawnWidth;
  }
  if (!(typeof scale === "number" && scale > 0 && Number.isFinite(scale))) throw new Error(`svgPath scale is mm per SVG unit, above zero; got ${describeArgument(scale)}`);
  const cx = (box.minX + box.maxX) / 2;
  const cy = (box.minY + box.maxY) / 2;
  const polys = subpaths.map(svgFlatten);
  svgCrossings(polys);
  const fills = svgFills(polys, fillRule);
  const piece: Piece = {
    // SVG's y points down the page; flipped, the outline reads as drawn when seen from +Z.
    contours: (at) =>
      subpaths.flatMap((segments, i) => {
        const { depth, solid } = fills[i];
        return solid === undefined ? [] : [{ depth, solid, entries: svgSection(segments, polys[i], (x, y) => at((x - cx) * scale, (cy - y) * scale)) }];
      }),
    s: 0,
    v: 0,
    halfWidth: (drawnWidth * scale) / 2,
    halfHeight: ((box.maxY - box.minY) * scale) / 2,
  };
  if (fills.every((f) => !f.solid)) throw new Error(`${call} fills nothing: every outline is a hole`);
  return placePieces([piece], options.on === undefined ? undefined : checkPlacement(options.on, "svgPath"), height, call, "center");
}

/** A `viewBox` as the box `svgPath` centres on, refused unless it is four numbers with a width and height above zero. */
function viewBoxBounds(viewBox: unknown): { minX: number; maxX: number; minY: number; maxY: number } {
  const numbers = Array.isArray(viewBox) && viewBox.length === 4 && viewBox.every((n) => typeof n === "number" && Number.isFinite(n));
  if (!numbers || !(viewBox[2] > 0 && viewBox[3] > 0)) {
    throw new Error(`svgPath viewBox is [x, y, width, height] in SVG units, as the <svg> tag writes it, width and height above zero: { viewBox: [0, 0, 600, 900] }; got ${describeArgument(viewBox)}`);
  }
  const [x, y, w, h] = viewBox as number[];
  return { minX: x, maxX: x + w, minY: y, maxY: y + h };
}

/** How deep each subpath nests and whether it is material, by the fill rule; `solid` undefined draws no edge at all. */
function svgFills(polys: SvgPoint[][], fillRule: "nonzero" | "evenodd"): { depth: number; solid: boolean | undefined }[] {
  return polys.map((poly, i) => {
    const depth = polys.filter((other, j) => j !== i && pointInPolygon(poly[0], other)).length;
    if (fillRule === "evenodd") return { depth, solid: depth % 2 === 0 };
    const outside = polys.reduce((w, other, j) => (j !== i && pointInPolygon(poly[0], other) ? w + Math.sign(polygonArea(other)) : w), 0);
    const inside = outside + Math.sign(polygonArea(poly));
    // A contour with fill on both sides, or neither, draws no edge at all.
    return { depth, solid: (outside === 0) !== (inside === 0) ? inside !== 0 : undefined };
  });
}

/**
 * A whole SVG drawing as one solid per colour, each where it shows: a
 * logo, an icon or traced art in several colours, for `printedTogether`.
 * Returns `{ "#rrggbb": Shape }`, each wearing its colour.
 *
 * - `source` is the file's text, from `<svg` to `</svg>`; paste it in a template string.
 * - Later shapes cover earlier ones, as a viewer paints them; colours never overlap.
 * - Reads `<path>`, `<rect>`, `<circle>`, `<ellipse>`, `<polygon>`, groups,
 *   `transform`, `fill` and `fill-rule`; text, clones, gradients and strokes
 *   are refused with the fix.
 * - Centred on the `viewBox`, `height` thick; `width` is the drawing's width
 *   in mm, else its own mm, else one unit per mm.
 *
 * @example
 *     const logo = `<svg viewBox="0 0 40 20"><rect width="40" height="20" fill="#202020"/><circle cx="20" cy="10" r="6" fill="#f2f2ef"/></svg>`;
 *     const layers = svg(logo, 0.6, { width: 50 });
 *     const base = box(54, 29, 3).at(0, 0, 1.5);
 *     const on = Object.fromEntries(Object.entries(layers).map(([c, s]) => [c, s.at(0, 0, 3.3)]));
 *     return { tag: printedTogether({ base, ...on }) };
 *
 * @remarks
 * Fill opacity is ignored unless it is 0, and a stroke on a filled shape is
 * not built. Each colour is the union of its shapes less every later shape of
 * another colour that covers some of it, so a drawing of hundreds of
 * overlapping traced paths builds slowly. Arcs under a transform that stretches or mirrors them stay exact:
 * an ellipse is a certified curve entry, as `svgPath` builds one.
 */
export function svg(source: string, height: number, options: { width?: number; scale?: number } = {}): Record<string, Shape> {
  if (typeof source !== "string" || !source.includes("<svg")) {
    throw new Error("svg takes the SVG file's whole text, from <svg to </svg>, then a thickness in mm: svg(`<svg viewBox=\"0 0 40 20\">…</svg>`, 0.6); for one path's d, use svgPath");
  }
  requireSizes("svg", "svg takes the file's text, then a thickness in mm above zero: svg(text, 0.6)", [height], "above zero");
  if (!isObject(options)) throw new Error("svg's third argument is an options object, { width } or { scale }");
  const unknown = unknownKeys(options as Record<string, unknown>, ["width", "scale"], (key) => (key === "size" ? "width" : undefined));
  if (unknown) throw new Error(`svg's options ${unknown}; it takes \`width\` or \`scale\``);
  if (options.scale !== undefined && options.width !== undefined) throw new Error("svg takes scale or width, not both: width sets the scale");
  const drawing = readSvg(source);
  if (!drawing.shapes.length) throw new Error("svg found no filled shape in the file: every element is hidden, unfilled or a definition");
  const parsed = drawing.shapes.map((shape) => {
    let subpaths: SvgSegment[][];
    try {
      subpaths = parseSvgPath(shape.d);
    } catch (e) {
      throw new Error(`svg could not read ${shape.element}: ${(e as Error).message}`);
    }
    const polys = subpaths.map(svgFlatten);
    try {
      svgCrossings(polys);
    } catch (e) {
      throw new Error(`svg could not read ${shape.element}: ${(e as Error).message}`);
    }
    return { shape, subpaths, polys };
  });
  const corners = parsed.flatMap(({ shape, polys }) => polys.flat().map(([x, y]) => applyAffine(shape.transform, x, y)));
  const box = drawing.viewBox
    ? { minX: drawing.viewBox[0], minY: drawing.viewBox[1], maxX: drawing.viewBox[0] + drawing.viewBox[2], maxY: drawing.viewBox[1] + drawing.viewBox[3] }
    : drawing.size
      ? { minX: 0, minY: 0, maxX: drawing.size[0], maxY: drawing.size[1] }
      : {
          minX: Math.min(...corners.map((p) => p[0])),
          minY: Math.min(...corners.map((p) => p[1])),
          maxX: Math.max(...corners.map((p) => p[0])),
          maxY: Math.max(...corners.map((p) => p[1])),
        };
  const drawnWidth = box.maxX - box.minX;
  let scale = options.scale ?? drawing.mmPerUnit ?? 1;
  if (options.width !== undefined) {
    if (!(typeof options.width === "number" && options.width > 0)) throw new Error(`svg width is mm, above zero; got ${describeArgument(options.width)}`);
    scale = options.width / drawnWidth;
  }
  if (!(typeof scale === "number" && scale > 0 && Number.isFinite(scale))) throw new Error(`svg scale is mm per SVG unit, above zero; got ${describeArgument(scale)}`);
  const cx = (box.minX + box.maxX) / 2;
  const cy = (box.minY + box.maxY) / 2;
  const call = "svg(…)";
  const drawn = parsed.map(({ shape, subpaths, polys }) => {
    const m = shape.transform;
    const at = (x: number, y: number): [number, number] => {
      const [u, v] = applyAffine(m, x, y);
      // SVG's y points down the page; flipped, the drawing reads as seen from +Z.
      return [(u - cx) * scale, (cy - v) * scale];
    };
    const affine = { similar: isSimilarity(m), mirrored: m[0] * m[3] - m[1] * m[2] < 0 };
    const fills = svgFills(polys, shape.fillRule);
    const contours = subpaths.flatMap((segments, i) => {
      const { depth, solid } = fills[i];
      return solid === undefined ? [] : [{ depth, solid, entries: svgSection(segments, polys[i], at, affine) }];
    });
    if (!contours.some((c) => c.solid)) return undefined;
    const placed = polys.flat().map(([x, y]) => at(x, y));
    const bounds = {
      minX: Math.min(...placed.map((p) => p[0])),
      maxX: Math.max(...placed.map((p) => p[0])),
      minY: Math.min(...placed.map((p) => p[1])),
      maxY: Math.max(...placed.map((p) => p[1])),
    };
    const regions = new Map<number, SvgRegion>();
    const region = (sag: number): SvgRegion => {
      const known = regions.get(sag);
      if (known) return known;
      const flattened = svgRegion(subpaths.map((segments) => svgFlattenWithin(segments, at, sag)), shape.fillRule);
      regions.set(sag, flattened);
      return flattened;
    };
    let tall: Shape | undefined;
    return {
      color: shape.color,
      solid: outlineSolid(contours, height, `${call} ${shape.element}`),
      // Taller than the layer it cuts: with its ends in the layer's own planes the kernel loses cuts and leaves meshes open.
      cutter: () => (tall ??= outlineSolid(contours, height * 2, `${call} ${shape.element}`)),
      bounds,
      region,
    };
  });
  const overlap = (a: { minX: number; maxX: number; minY: number; maxY: number }, b: typeof a) =>
    a.minX < b.maxX && b.minX < a.maxX && a.minY < b.maxY && b.minY < a.maxY;
  const layers: Record<string, Shape[]> = {};
  drawn.forEach((shape, i) => {
    if (!shape) return;
    const covering: NonNullable<typeof shape>[] = [];
    for (const later of drawn.slice(i + 1)) {
      if (!later || later.color === shape.color || !overlap(shape.bounds, later.bounds)) continue;
      // Boxes that overlap say little of real art; the kernel refuses a cut that takes nothing, and one that leaves nothing.
      const over = svgCovering(shape.region, later.region);
      if (over === "whole") return;
      if (over === "part") covering.push(later);
    }
    const shown = covering.length ? shape.solid.cut(...covering.map((later) => later.cutter())) : shape.solid;
    (layers[shape.color] ??= []).push(shown);
  });
  return Object.fromEntries(
    Object.entries(layers).map(([color, shapes]) => [color, (shapes.length === 1 ? shapes[0] : union(...shapes)).material({ color })]),
  );
}

/** How `svgPath` reads its path. */
export interface SvgOptions {
  /** Millimetres per SVG unit; 1 by default. */
  scale?: number;
  /** The outline's width in mm, which sets the scale; the viewBox's width when there is one. */
  width?: number;
  /** The drawing's `viewBox`, `[x, y, w, h]`: the path is centred on it, not on itself, so paths sharing it line up as drawn. */
  viewBox?: [number, number, number, number];
  /** Which regions are filled: `"nonzero"` (SVG's default) or `"evenodd"`. */
  fillRule?: "nonzero" | "evenodd";
  /** Along a circle or a curve, or wrapped round a cylinder, cone or sphere: see `TextPlacement`. */
  on?: TextPlacement;
}

const SVG_KEYS = ["scale", "width", "viewBox", "fillRule", "on"];

type SvgPoint = [number, number];

type SvgSegment =
  | { kind: "line"; from: SvgPoint; to: SvgPoint }
  | { kind: "bezier"; from: SvgPoint; controls: SvgPoint[]; to: SvgPoint }
  | { kind: "arc"; from: SvgPoint; to: SvgPoint; cx: number; cy: number; rx: number; ry: number; phi: number; start: number; sweep: number };

/** Every closed subpath of an SVG path's `d`, in SVG coordinates. An open subpath is closed, as SVG fills it. */
function parseSvgPath(d: string): SvgSegment[][] {
  let i = 0;
  const fail = (what: string): never => {
    throw new Error(`svgPath could not read the path at character ${i}: ${what} (near ${JSON.stringify(d.slice(Math.max(0, i - 10), i + 10))})`);
  };
  const skip = () => {
    while (i < d.length && /[\s,]/.test(d[i])) i++;
  };
  const number = (): number => {
    skip();
    const match = /^[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?/.exec(d.slice(i));
    if (!match) return fail("a number was expected");
    i += match[0].length;
    return Number(match[0]);
  };
  const flag = (): boolean => {
    skip();
    if (d[i] !== "0" && d[i] !== "1") return fail("an arc flag is 0 or 1");
    return d[i++] === "1";
  };
  const more = () => {
    skip();
    return i < d.length && /[-+.\d]/.test(d[i]);
  };
  const subpaths: SvgSegment[][] = [];
  let current: SvgSegment[] = [];
  let pen: SvgPoint = [0, 0];
  let start: SvgPoint = [0, 0];
  let lastControl: SvgPoint | undefined;
  let lastKind = "";
  const close = () => {
    if (current.length && (pen[0] !== start[0] || pen[1] !== start[1])) current.push({ kind: "line", from: pen, to: start });
    if (current.length) subpaths.push(current);
    current = [];
    pen = start;
  };
  const add = (segment: SvgSegment) => {
    const same = segment.from[0] === segment.to[0] && segment.from[1] === segment.to[1];
    if (!(segment.kind === "line" && same)) current.push(segment);
    pen = segment.to;
  };
  skip();
  while (i < d.length) {
    const command = d[i];
    if (!/[MmZzLlHhVvCcSsQqTtAa]/.test(command)) fail(`${JSON.stringify(command)} is not a path command`);
    i++;
    const relative = command === command.toLowerCase();
    const point = (): SvgPoint => {
      const x = number();
      const y = number();
      return relative ? [pen[0] + x, pen[1] + y] : [x, y];
    };
    let first = true;
    do {
      switch (command.toUpperCase()) {
        case "M":
          if (first) {
            close();
            pen = point();
            start = pen;
          } else add({ kind: "line", from: pen, to: point() });
          lastControl = undefined;
          break;
        case "Z":
          close();
          lastControl = undefined;
          break;
        case "L":
          add({ kind: "line", from: pen, to: point() });
          lastControl = undefined;
          break;
        case "H": {
          const x = number();
          add({ kind: "line", from: pen, to: [relative ? pen[0] + x : x, pen[1]] });
          lastControl = undefined;
          break;
        }
        case "V": {
          const y = number();
          add({ kind: "line", from: pen, to: [pen[0], relative ? pen[1] + y : y] });
          lastControl = undefined;
          break;
        }
        case "C": {
          const c1 = point();
          const c2 = point();
          const to = point();
          add({ kind: "bezier", from: pen, controls: [c1, c2], to });
          lastControl = c2;
          break;
        }
        case "S": {
          const c1: SvgPoint = lastControl && /[CS]/i.test(lastKind) ? [2 * pen[0] - lastControl[0], 2 * pen[1] - lastControl[1]] : pen;
          const c2 = point();
          const to = point();
          add({ kind: "bezier", from: pen, controls: [c1, c2], to });
          lastControl = c2;
          break;
        }
        case "Q": {
          const c = point();
          const to = point();
          add({ kind: "bezier", from: pen, controls: [c], to });
          lastControl = c;
          break;
        }
        case "T": {
          const c: SvgPoint = lastControl && /[QT]/i.test(lastKind) ? [2 * pen[0] - lastControl[0], 2 * pen[1] - lastControl[1]] : pen;
          add({ kind: "bezier", from: pen, controls: [c], to: point() });
          lastControl = c;
          break;
        }
        case "A": {
          const rx = Math.abs(number());
          const ry = Math.abs(number());
          const phi = (number() * Math.PI) / 180;
          const large = flag();
          const sweep = flag();
          const to = point();
          const arc = svgArc(pen, to, rx, ry, phi, large, sweep);
          if (arc) add(arc);
          else add({ kind: "line", from: pen, to });
          lastControl = undefined;
          break;
        }
      }
      lastKind = command;
      first = false;
    } while (command.toUpperCase() !== "Z" && more());
    skip();
  }
  close();
  return subpaths;
}

/** SVG's endpoint arc as centre, radii and angles (SVG 1.1, appendix F.6.5), radii grown if too small to reach. */
function svgArc(from: SvgPoint, to: SvgPoint, rx: number, ry: number, phi: number, large: boolean, sweep: boolean): SvgSegment | undefined {
  if (rx === 0 || ry === 0 || (from[0] === to[0] && from[1] === to[1])) return undefined;
  const cos = Math.cos(phi);
  const sin = Math.sin(phi);
  const hx = (from[0] - to[0]) / 2;
  const hy = (from[1] - to[1]) / 2;
  const x1 = cos * hx + sin * hy;
  const y1 = -sin * hx + cos * hy;
  const grow = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
  if (grow > 1) {
    rx *= Math.sqrt(grow);
    ry *= Math.sqrt(grow);
  }
  const numerator = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
  const factor = (large === sweep ? -1 : 1) * Math.sqrt(Math.max(0, numerator / (rx * rx * y1 * y1 + ry * ry * x1 * x1)));
  const cxp = (factor * rx * y1) / ry;
  const cyp = (-factor * ry * x1) / rx;
  const cx = cos * cxp - sin * cyp + (from[0] + to[0]) / 2;
  const cy = sin * cxp + cos * cyp + (from[1] + to[1]) / 2;
  const angle = (ux: number, uy: number, vx: number, vy: number) => Math.atan2(ux * vy - uy * vx, ux * vx + uy * vy);
  const start = angle(1, 0, (x1 - cxp) / rx, (y1 - cyp) / ry);
  let delta = angle((x1 - cxp) / rx, (y1 - cyp) / ry, (-x1 - cxp) / rx, (-y1 - cyp) / ry);
  if (!sweep && delta > 0) delta -= 2 * Math.PI;
  if (sweep && delta < 0) delta += 2 * Math.PI;
  return { kind: "arc", from, to, cx, cy, rx, ry, phi, start, sweep: delta };
}

function arcPoint(s: Extract<SvgSegment, { kind: "arc" }>, t: number): SvgPoint {
  const x = s.rx * Math.cos(t);
  const y = s.ry * Math.sin(t);
  return [s.cx + Math.cos(s.phi) * x - Math.sin(s.phi) * y, s.cy + Math.sin(s.phi) * x + Math.cos(s.phi) * y];
}

function bezierPoint(points: SvgPoint[], t: number): SvgPoint {
  let level = points;
  while (level.length > 1) level = level.slice(1).map((p, k) => [level[k][0] + (p[0] - level[k][0]) * t, level[k][1] + (p[1] - level[k][1]) * t]);
  return level[0];
}

/** The outline's bounding box, from each segment's ends and the exact extremes of its curves. */
function svgBounds(subpaths: SvgSegment[][]): { minX: number; maxX: number; minY: number; maxY: number } {
  const xs: number[] = [];
  const ys: number[] = [];
  const take = ([x, y]: SvgPoint) => {
    xs.push(x);
    ys.push(y);
  };
  for (const segment of subpaths.flat()) {
    take(segment.from);
    take(segment.to);
    if (segment.kind === "bezier") {
      const points = [segment.from, ...segment.controls, segment.to];
      for (const axis of [0, 1]) {
        const v = points.map((p) => p[axis]);
        // Roots of the derivative: linear for a quadratic, quadratic for a cubic.
        const roots: number[] = [];
        if (v.length === 3) {
          const den = v[0] - 2 * v[1] + v[2];
          if (den !== 0) roots.push((v[0] - v[1]) / den);
        } else {
          const a = -v[0] + 3 * v[1] - 3 * v[2] + v[3];
          const b = 2 * (v[0] - 2 * v[1] + v[2]);
          const c = v[1] - v[0];
          if (Math.abs(a) < 1e-12) {
            if (b !== 0) roots.push(-c / b);
          } else {
            const disc = b * b - 4 * a * c;
            if (disc >= 0) roots.push((-b + Math.sqrt(disc)) / (2 * a), (-b - Math.sqrt(disc)) / (2 * a));
          }
        }
        for (const t of roots) if (t > 0 && t < 1) take(bezierPoint(points, t));
      }
    } else if (segment.kind === "arc") {
      // Extremes of a rotated ellipse: where each coordinate's derivative in t is zero.
      const tx = Math.atan2(-segment.ry * Math.sin(segment.phi), segment.rx * Math.cos(segment.phi));
      const ty = Math.atan2(segment.ry * Math.cos(segment.phi), segment.rx * Math.sin(segment.phi));
      for (const base of [tx, ty]) {
        for (let k = -4; k <= 4; k++) {
          const t = base + k * Math.PI;
          const along = segment.sweep > 0 ? t - segment.start : segment.start - t;
          const span = Math.abs(segment.sweep);
          const wrapped = ((along % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI);
          if (wrapped > 0 && wrapped < span) take(arcPoint(segment, t));
        }
      }
    }
  }
  return { minX: Math.min(...xs), maxX: Math.max(...xs), minY: Math.min(...ys), maxY: Math.max(...ys) };
}

/** A subpath as a closed polyline, for which side of it things lie: 24 chords a curve. */
function svgFlatten(segments: SvgSegment[]): SvgPoint[] {
  const out: SvgPoint[] = [];
  for (const segment of segments) {
    out.push(segment.from);
    if (segment.kind === "line") continue;
    for (let s = 1; s < 24; s++) {
      const t = s / 24;
      out.push(segment.kind === "bezier" ? bezierPoint([segment.from, ...segment.controls, segment.to], t) : arcPoint(segment, segment.start + t * segment.sweep));
    }
  }
  return out;
}

function polygonArea(poly: SvgPoint[]): number {
  let area = 0;
  poly.forEach((p, i) => {
    const q = poly[(i + 1) % poly.length];
    area += p[0] * q[1] - q[0] * p[1];
  });
  return area / 2;
}

function pointInPolygon(point: SvgPoint, poly: SvgPoint[]): boolean {
  let hit = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i];
    const [xj, yj] = poly[j];
    if (yi > point[1] !== yj > point[1] && point[0] < ((xj - xi) * (point[1] - yi)) / (yj - yi) + xi) hit = !hit;
  }
  return hit;
}

/** Refuses subpaths that cross each other: which one is the hole would depend on where it was asked. */
function svgCrossings(polys: SvgPoint[][]): void {
  const boxes = polys.map((poly) => ({
    minX: Math.min(...poly.map((p) => p[0])),
    maxX: Math.max(...poly.map((p) => p[0])),
    minY: Math.min(...poly.map((p) => p[1])),
    maxY: Math.max(...poly.map((p) => p[1])),
  }));
  const cross = (a: SvgPoint, b: SvgPoint, c: SvgPoint, d: SvgPoint) => {
    const o = (p: SvgPoint, q: SvgPoint, r: SvgPoint) => (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    return o(a, b, c) * o(a, b, d) < 0 && o(c, d, a) * o(c, d, b) < 0;
  };
  for (let i = 0; i < polys.length; i++) {
    for (let j = i + 1; j < polys.length; j++) {
      const [p, q] = [boxes[i], boxes[j]];
      if (p.maxX < q.minX || q.maxX < p.minX || p.maxY < q.minY || q.maxY < p.minY) continue;
      for (let a = 0; a < polys[i].length; a++) {
        for (let b = 0; b < polys[j].length; b++) {
          if (cross(polys[i][a], polys[i][(a + 1) % polys[i].length], polys[j][b], polys[j][(b + 1) % polys[j].length])) {
            throw new Error(`svgPath's subpaths ${i + 1} and ${j + 1} cross each other near (${polys[i][a].map((v) => +v.toFixed(2)).join(", ")}); outlines may nest but not cross. Inkscape's Path › Union merges them.`);
          }
        }
      }
    }
  }
}

/** A subpath as an anticlockwise section, in mm. */
function svgSection(
  segments: SvgSegment[],
  poly: SvgPoint[],
  at: (x: number, y: number) => [number, number],
  affine: { similar: boolean; mirrored: boolean } = { similar: true, mirrored: false },
): SectionEntry[] {
  // The y flip in `at` turns an SVG anticlockwise subpath clockwise, and a mirror in it turns it back.
  const reversed = polygonArea(poly) > 0 !== affine.mirrored;
  const ordered: SvgSegment[] = reversed
    ? segments
        .slice()
        .reverse()
        .map((s) =>
          s.kind === "line"
            ? { kind: "line", from: s.to, to: s.from }
            : s.kind === "bezier"
              ? { kind: "bezier", from: s.to, controls: s.controls.slice().reverse(), to: s.from }
              : { ...s, from: s.to, to: s.from, start: s.start + s.sweep, sweep: -s.sweep },
        )
    : segments;
  const entries: SectionEntry[] = [];
  for (const segment of ordered) {
    if (segment.kind === "arc" && (!affine.similar || Math.abs(segment.rx - segment.ry) > 1e-9 * Math.max(segment.rx, segment.ry))) {
      // An ellipse, or a circle `at` stretches into one: a curve entry whose ends are the arc's own, so no corner before it.
      const { cx, cy, rx, ry, phi } = segment;
      const c = Math.cos(phi);
      const s = Math.sin(phi);
      const [ox, oy] = at(cx, cy);
      const [ux, uy] = at(cx + c, cy + s).map((v, k) => v - [ox, oy][k]);
      const [vx, vy] = at(cx - s, cy + c).map((v, k) => v - [ox, oy][k]);
      entries.push({
        curve: (t: number) => [ox + ux * rx * Math.cos(t) + vx * ry * Math.sin(t), oy + uy * rx * Math.cos(t) + vy * ry * Math.sin(t)],
        derivative: (t: number) => [-ux * rx * Math.sin(t) + vx * ry * Math.cos(t), -uy * rx * Math.sin(t) + vy * ry * Math.cos(t)],
        // The fourth derivative of a point on an ellipse is the point itself, about the centre.
        fourth: () => Math.hypot(ux, uy) * Math.max(rx, ry),
        from: segment.start,
        to: segment.start + segment.sweep,
        tolerance: 0.001,
      });
      continue;
    }
    entries.push(at(segment.from[0], segment.from[1]));
    if (segment.kind === "bezier") entries.push({ bezier: segment.controls.map(([x, y]) => at(x, y)) });
    else if (segment.kind === "arc") {
      const middle = arcPoint(segment, segment.start + segment.sweep / 2);
      entries.push({ through: at(middle[0], middle[1]) });
    }
  }
  return entries;
}

/**
 * Regions as one solid: each contour extruded, in order of how deeply it is
 * nested, the material ones unioned and the holes cut.
 */
function outlineSolid(contours: { entries: SectionEntry[]; depth: number; solid: boolean }[], height: number, call: string): Shape {
  const byDepth: { solid: Shape[]; hole: Shape[] }[] = [];
  for (const contour of contours) {
    const level = (byDepth[contour.depth] ??= { solid: [], hole: [] });
    (contour.solid ? level.solid : level.hole).push(extrude(contour.entries, height));
  }
  let shape: Shape | undefined;
  for (const level of byDepth) {
    if (!level) continue;
    if (level.solid.length) shape = shape ? shape.union(...level.solid) : level.solid.length === 1 ? level.solid[0] : union(...level.solid);
    if (level.hole.length && shape) shape = shape.cut(...level.hole);
  }
  if (!shape) throw new Error(`${call} fills nothing: every outline is a hole`);
  return shape;
}

export { arcPoint, bezierPoint, outlineSolid, type SvgPoint, type SvgSegment };
