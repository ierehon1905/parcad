import { isObject, list, unknownKeys } from "../selectors";
import { planeFrame } from "./drawing-plane";
import { Frame } from "./frames";
import { cone, cylinder, sphere, union } from "./primitives";
import { isPair, type SectionEntry } from "./section";
import { describeArgument } from "./selections";
import { Shape } from "./shape";
import { outlineSolid } from "./svg";

/**
 * Where `text` or `svgPath` goes instead of flat along X: `on: { … }`, one
 * kind per call. A solid kind wraps round the primitive of that name centred
 * on the origin, `height` thick about its surface.
 *
 * - `at` is where the middle sits, in degrees from +X anticlockwise: 90 (the
 *   top) on a circle, the start of a spiral, -90 (the front view) on a solid.
 * - On a solid each letter is projected along the surface normal at its
 *   middle; `project: "parallel"` projects all along the text's middle one.
 *
 * @example
 *     // engraved 0.6 deep round a cylinder of radius 20, facing the front
 *     return cylinder(20, 30).cut(text("PARCAD", 6, 1.2, { on: { cylinder: 20 } }));
 */
export type TextPlacement =
  /** Round a circle in XY, clockwise over the top; `flip` reads under the bottom, upright; `fit` spreads it all round. */
  | { circle: number; at?: number; flip?: boolean; fit?: boolean }
  /** From radius `spiral`, clockwise, the radius growing `pitch` mm a turn (negative winds in). */
  | { spiral: number; pitch: number; at?: number }
  /** Along a smooth curve through the points (a polyline with `smooth: false`), letters on its left; `align` puts it at the start, middle or end, `fit` along all of it. */
  | { path: [number, number][]; smooth?: boolean; flip?: boolean; fit?: boolean }
  /** Round a cylinder on Z at z = 0, reading left to right from outside; `pitch` winds the line into a helix. */
  | { cylinder: number; at?: number; pitch?: number; project?: "radial" | "parallel" }
  /** Round `cone(r1, r2, h)` at mid-height, the letters up its slope. */
  | { cone: [number, number, number]; at?: number; project?: "radial" | "parallel" }
  /** Round a sphere on the equator, or at `latitude` degrees; `latitude: 90` with `project: "parallel"` lays it across the top. */
  | { sphere: number; at?: number; latitude?: number; project?: "radial" | "parallel" }
  /** Flat on a frame, centred on its origin and reading along its x: `on: plate.face("+z")` engraves `height / 2` deep. */
  | Frame
  /** The same on a plane of two axes, as in `extrude`: `"XZ"` reads along x, upright, from the front. */
  | "XY"
  | "XZ"
  | "YZ";

/** A placement as checked: a plane given by name is its frame by then. */
type Placed = Exclude<TextPlacement, string>;

type V3 = [number, number, number];

type Contour = { entries: SectionEntry[]; depth: number; solid: boolean };

/** One letter (or one whole outline) to place: its contours drawn through a map from its own frame, in mm. */
type Piece = {
  contours: (at: (x: number, y: number) => [number, number]) => Contour[];
  /** Along the line from the text's anchor to the piece's middle, and up from the block's middle, mm. */
  s: number;
  v: number;
  /** How far the piece reaches from its middle, along the line and across it, mm. */
  halfWidth: number;
  halfHeight: number;
};

type PlacementKind = "circle" | "spiral" | "path" | "cylinder" | "cone" | "sphere";

/** A place in XY: where a piece's middle lands, and the angle its line runs at there. */
type Spot = { x: number; y: number; angle: number };

/** What every kind is handed: the pieces, and how the caller asked for them. */
type Layout = { pieces: Piece[]; height: number; call: string; align: "left" | "center" | "right" };

type Surface = {
  /** The frame at `s` mm along the line from the text's middle and `v` mm up from it: x along the line, y up the letters, z out of the surface. */
  frame: (s: number, v: number) => Frame;
  /** How sharply the surface bends at a frame: the radius a piece's sag is measured on. */
  radius: (f: Frame) => number;
  /** The surface runs straight up a piece (a cylinder's or cone's side), so only its width bends round it. */
  straightUp?: boolean;
  /** The solids between which the letters are kept: `height` thick about the surface, over z from `lo` to `hi`. */
  shell: (lo: number, hi: number) => { outer: Shape; inner: Shape };
};

/**
 * One way to lay pieces out: its keys, the checks its own numbers need, and
 * either where each piece goes in XY (`flat`) or the surface it wraps (`solid`).
 * Projection, the shell and the clipping are the same for every solid, so a
 * new kind is one entry here and one member of `TextPlacement`; `text` and
 * `svgPath` take it without a change.
 */
type Placement<O> = { keys: string[]; check: (on: O, say: (rule: string) => never) => void } & (
  | { flat: (on: O, layout: Layout) => (piece: Piece) => Spot }
  | { solid: (on: O, layout: Layout) => Surface }
);

const DEG = Math.PI / 180;

const positive = (value: unknown) => typeof value === "number" && value > 0 && Number.isFinite(value);

/** Middles spaced in proportion to how they were set, over `length`: the first and last at the ends, or a gap apart round a closed path. */
function spread(pieces: Piece[], length: number, closed: boolean): (p: Piece) => number {
  if (pieces.length < 2) return () => (closed ? 0 : length / 2);
  const first = pieces.reduce((a, b) => (b.s < a.s ? b : a));
  const last = pieces.reduce((a, b) => (b.s > a.s ? b : a));
  const span = last.s - first.s;
  const k = closed ? (length * (pieces.length - 1)) / pieces.length / span : (length - first.halfWidth - last.halfWidth) / span;
  const start = closed ? -(span * k) / 2 : first.halfWidth;
  return (p) => start + (p.s - first.s) * k;
}

const lineSpan = (pieces: Piece[]) => {
  const lo = Math.min(...pieces.map((p) => p.s - p.halfWidth));
  const hi = Math.max(...pieces.map((p) => p.s + p.halfWidth));
  return { lo, hi, width: hi - lo };
};

const PLACEMENTS: { [K in PlacementKind]: Placement<Extract<TextPlacement, Record<K, unknown>>> } = {
  circle: {
    keys: ["circle", "at", "flip", "fit"],
    check: (on, say) => positive(on.circle) || say("needs circle, the radius in mm above zero"),
    flat: (on, { pieces, call }) => {
      const r = on.circle;
      const flip = on.flip ?? false;
      const at = (on.at ?? (flip ? -90 : 90)) * DEG;
      const { width } = lineSpan(pieces);
      if (!on.fit && width > 2 * Math.PI * r * 0.98) throw new Error(`${call} is ${width.toFixed(1)} mm long, more than the circle's ${(2 * Math.PI * r).toFixed(1)} mm round; a smaller size or a larger circle, or fit: true`);
      const along = on.fit ? spread(pieces, 2 * Math.PI * r, true) : (p: Piece) => p.s;
      return (p) => {
        const radius = flip ? r - p.v : r + p.v;
        if (!(radius > p.halfHeight)) throw new Error(`${call} reaches past the circle's centre: a larger circle or a smaller size`);
        const theta = flip ? at + along(p) / radius : at - along(p) / radius;
        return { x: radius * Math.cos(theta), y: radius * Math.sin(theta), angle: flip ? theta + Math.PI / 2 : theta - Math.PI / 2 };
      };
    },
  },

  spiral: {
    keys: ["spiral", "pitch", "at"],
    check: (on, say) => {
      if (!positive(on.spiral)) say("needs spiral, the start radius in mm above zero");
      if (!(typeof on.pitch === "number" && Number.isFinite(on.pitch))) say("needs pitch, mm the radius grows a turn: on: { spiral: 10, pitch: 6 }");
    },
    flat: (on, { pieces, call }) => {
      const r0 = on.spiral;
      const b = on.pitch / (2 * Math.PI);
      const at = (on.at ?? 90) * DEG;
      const { lo, hi } = lineSpan(pieces);
      // Arc length along r = r0 + b·t, turning clockwise from `at`, tabulated in small steps.
      const dt = 0.25 * DEG;
      const table: { t: number; s: number }[] = [{ t: 0, s: 0 }];
      while (table[table.length - 1].s < hi - lo + 1) {
        const t = table[table.length - 1].t;
        const r = r0 + b * (t + dt / 2);
        if (!(r > 0)) throw new Error(`${call} winds into the spiral's centre: a larger start radius, a smaller pitch or a smaller size`);
        if (table.length > 400000) throw new Error(`${call}: the spiral is too long to lay out; a larger pitch`);
        table.push({ t: t + dt, s: table[table.length - 1].s + Math.hypot(r, b) * dt });
      }
      return (p) => {
        const s = p.s - lo;
        let k = 1;
        while (table[k].s < s) k++;
        const t = table[k - 1].t + ((s - table[k - 1].s) / (table[k].s - table[k - 1].s)) * dt;
        const phi = at - t;
        const r = r0 + b * t;
        const dir = Math.atan2(b * Math.sin(phi) - r * Math.cos(phi), b * Math.cos(phi) + r * Math.sin(phi));
        return { x: r * Math.cos(phi) - p.v * Math.sin(dir), y: r * Math.sin(phi) + p.v * Math.cos(dir), angle: dir };
      };
    },
  },

  path: {
    keys: ["path", "smooth", "flip", "fit"],
    check: (on, say) => (Array.isArray(on.path) && on.path.length >= 2 && on.path.every(isPair)) || say("is a list of at least two [x, y] points"),
    flat: (on, { pieces, call, align }) => {
      const points = on.flip ? on.path.slice().reverse() : on.path;
      const curve = pathCurve(points, on.smooth ?? points.length > 2);
      const { lo, hi, width } = lineSpan(pieces);
      if (!on.fit && width > curve.length + 1e-6) throw new Error(`${call} is ${width.toFixed(1)} mm long, more than the path's ${curve.length.toFixed(1)} mm; a smaller size, a longer path, or fit: true`);
      const along = on.fit
        ? spread(pieces, curve.length, false)
        : (p: Piece) => (align === "left" ? p.s - lo : align === "right" ? curve.length - (hi - p.s) : curve.length / 2 + p.s - (lo + hi) / 2);
      return (p) => {
        const { p: q, dir } = curve.at(along(p));
        return { x: q[0] - p.v * Math.sin(dir), y: q[1] + p.v * Math.cos(dir), angle: dir };
      };
    },
  },

  cylinder: {
    keys: ["cylinder", "at", "pitch", "project"],
    check: (on, say) => {
      if (!positive(on.cylinder)) say("needs cylinder, the radius in mm above zero");
      if (on.pitch !== undefined && !(typeof on.pitch === "number" && Number.isFinite(on.pitch))) say("pitch is mm the line rises a turn");
    },
    solid: (on, { height, call }) => {
      const r = on.cylinder;
      const c = (on.pitch ?? 0) / (2 * Math.PI);
      const at = (on.at ?? -90) * DEG;
      return {
        frame: (s, v) => {
          const turned = s / Math.hypot(r, c);
          const theta = at + turned;
          const n: V3 = [Math.cos(theta), Math.sin(theta), 0];
          const t = unit3([-r * Math.sin(theta), r * Math.cos(theta), c]);
          return new Frame([r * n[0], r * n[1], v + c * turned], t, cross3(n, t), n);
        },
        radius: () => r,
        straightUp: true,
        shell: (lo, hi) => {
          if (!(r - height / 2 > 0)) throw new Error(`${call} is thicker than the cylinder's radius allows: height under ${2 * r} mm`);
          return { outer: cylinder(r + height / 2, hi - lo).at(0, 0, (lo + hi) / 2), inner: cylinder(r - height / 2, hi - lo + 2).at(0, 0, (lo + hi) / 2) };
        },
      };
    },
  },

  cone: {
    keys: ["cone", "at", "project"],
    check: (on, say) => {
      const c = on.cone;
      if (!(Array.isArray(c) && c.length === 3 && c.every((x) => typeof x === "number" && x >= 0 && Number.isFinite(x)) && c[2] > 0 && c[0] + c[1] > 0)) {
        say("is [r1, r2, h] as cone() takes them, the radii at z = -h/2 and +h/2");
      }
    },
    solid: (on, { height, call }) => {
      const [r1, r2, h] = on.cone;
      const slant = Math.hypot(h, r2 - r1);
      const rho = (z: number) => (r1 + r2) / 2 + ((r2 - r1) * z) / h;
      const at = (on.at ?? -90) * DEG;
      return {
        frame: (s, v) => {
          const z = (v * h) / slant;
          const theta = at + s / rho(z);
          const n = unit3([h * Math.cos(theta), h * Math.sin(theta), r1 - r2]);
          const t: V3 = [-Math.sin(theta), Math.cos(theta), 0];
          return new Frame([rho(z) * Math.cos(theta), rho(z) * Math.sin(theta), z], t, cross3(n, t), n);
        },
        radius: (f) => rho(f.origin[2]),
        straightUp: true,
        shell: (lo, hi) => {
          // A cone offset along its normal is a cone of the same slope, its radii moved by the offset over the cosine of that slope.
          const offset = ((height / 2) * slant) / h;
          if (!(Math.min(rho(lo - 1), rho(hi + 1)) - offset > 0)) throw new Error(`${call} reaches the cone's point: move it to the wider part, or a smaller size`);
          return {
            outer: cone(rho(lo) + offset, rho(hi) + offset, hi - lo).at(0, 0, (lo + hi) / 2),
            inner: cone(rho(lo - 1) - offset, rho(hi + 1) - offset, hi - lo + 2).at(0, 0, (lo + hi) / 2),
          };
        },
      };
    },
  },

  sphere: {
    keys: ["sphere", "at", "latitude", "project"],
    check: (on, say) => {
      if (!positive(on.sphere)) say("needs sphere, the radius in mm above zero");
      if (on.latitude !== undefined && !(typeof on.latitude === "number" && Math.abs(on.latitude) <= 90)) say("latitude is -90 to 90 degrees");
    },
    solid: (on, { height, call }) => {
      const r = on.sphere;
      const latitude = (on.latitude ?? 0) * DEG;
      const at = (on.at ?? -90) * DEG;
      return {
        frame: (s, v) => {
          const phi = latitude + v / r;
          // At a pole only the text's middle has a frame, the one a parallel projection takes.
          if (s !== 0 && !(Math.cos(phi) * r > 1e-6)) throw new Error(`${call} runs over the sphere's pole: a lower latitude, or project: "parallel" to lay it across the top`);
          const theta = s === 0 ? at : at + s / (r * Math.cos(phi));
          const n: V3 = [Math.cos(phi) * Math.cos(theta), Math.cos(phi) * Math.sin(theta), Math.sin(phi)];
          const t: V3 = [-Math.sin(theta), Math.cos(theta), 0];
          return new Frame([r * n[0], r * n[1], r * n[2]], t, cross3(n, t), n);
        },
        radius: () => r,
        shell: () => {
          if (!(r - height / 2 > 0)) throw new Error(`${call} is thicker than the sphere's radius allows: height under ${2 * r} mm`);
          return { outer: sphere(r + height / 2), inner: sphere(r - height / 2) };
        },
      };
    },
  },
};

const PLACEMENT_KINDS = Object.keys(PLACEMENTS) as PlacementKind[];

const cross3 = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];

const unit3 = (a: V3): V3 => {
  const l = Math.hypot(a[0], a[1], a[2]);
  return [a[0] / l, a[1] / l, a[2] / l];
};

/** A shape turned so its X, Y and Z run along `t`, `u` and `n` (a right-handed frame of unit vectors). */
function orient(shape: Shape, t: V3, u: V3, n: V3): Shape {
  const m = [
    [t[0], u[0], n[0]],
    [t[1], u[1], n[1]],
    [t[2], u[2], n[2]],
  ];
  const angle = Math.acos(Math.min(1, Math.max(-1, (m[0][0] + m[1][1] + m[2][2] - 1) / 2)));
  if (angle < 1e-12) return shape;
  let axis: V3;
  if (Math.PI - angle > 1e-6) axis = [m[2][1] - m[1][2], m[0][2] - m[2][0], m[1][0] - m[0][1]];
  else {
    // A half turn: the axis is the column of (M + I) / 2 with the largest diagonal.
    const i = [0, 1, 2].reduce((best, k) => (m[k][k] > m[best][best] ? k : best), 0);
    axis = [0, 1, 2].map((k) => (m[k][i] + m[i][k]) / 2 + (k === i ? 1 : 0)) as V3;
  }
  const [x, y, z] = unit3(axis);
  return shape.rotate({ x, y, z }, (angle * 180) / Math.PI);
}

/** `on`'s spelling checked: a plane, or one kind, its keys, then its own numbers. */
function checkPlacement(on: unknown, fn: string): Placed {
  const plane = planeFrame(on);
  if (plane) return plane;
  const named = list(PLACEMENT_KINDS.map((k) => `\`${k}\``));
  if (!isObject(on)) throw new Error(`${fn}'s on is a plane, "XY", "XZ", "YZ" or a frame such as part.face("top"), or an object naming one of ${named}: on: { cylinder: 20 }`);
  const kinds = PLACEMENT_KINDS.filter((k) => k in on);
  if (kinds.length !== 1) throw new Error(`${fn}'s on names one of ${named}; got ${kinds.length ? list(kinds) : "none"}`);
  const kind = kinds[0];
  const placement = PLACEMENTS[kind] as Placement<Record<string, unknown>>;
  const o = on as Record<string, unknown>;
  const say = (rule: string): never => {
    throw new Error(`${fn}'s on: { ${kind} } ${rule}; got ${describeArgument(Object.fromEntries(placement.keys.filter((k) => k in o).map((k) => [k, o[k]])))}`);
  };
  const unknown = unknownKeys(o, placement.keys, (key) => (key === "radius" ? kind : key === "angle" ? "at" : undefined));
  if (unknown) throw new Error(`${fn}'s on: { ${kind} } ${unknown}; it takes ${list(placement.keys.map((k) => `\`${k}\``))}`);
  if (o.at !== undefined && !(typeof o.at === "number" && Number.isFinite(o.at))) say("at is degrees from +X anticlockwise");
  if (o.project !== undefined && o.project !== "radial" && o.project !== "parallel") say('project is "radial" or "parallel"');
  placement.check(o, say);
  return on as Placed;
}

/** A curve in XY by arc length: its point and direction `s` mm along. */
type Curve2 = { length: number; at: (s: number) => { p: [number, number]; dir: number } };

/** A natural cubic spline through the points, by chord length; or the polyline. Sampled to arc length. */
function pathCurve(points: [number, number][], smooth: boolean): Curve2 {
  const n = points.length;
  const knots = [0];
  for (let i = 1; i < n; i++) knots.push(knots[i - 1] + Math.hypot(points[i][0] - points[i - 1][0], points[i][1] - points[i - 1][1]));
  if (knots.some((k, i) => i > 0 && k === knots[i - 1])) throw new Error("text's on: { path } repeats a point; give each point once");
  // Second derivatives of the natural cubic through each coordinate (zero at both ends).
  const second = (axis: 0 | 1) => {
    const m = new Array(n).fill(0);
    if (!smooth || n < 3) return m;
    const a: number[] = [];
    const b: number[] = [];
    const c: number[] = [];
    const d: number[] = [];
    for (let i = 1; i < n - 1; i++) {
      const h0 = knots[i] - knots[i - 1];
      const h1 = knots[i + 1] - knots[i];
      a.push(h0);
      b.push(2 * (h0 + h1));
      c.push(h1);
      d.push(6 * ((points[i + 1][axis] - points[i][axis]) / h1 - (points[i][axis] - points[i - 1][axis]) / h0));
    }
    for (let i = 1; i < b.length; i++) {
      const w = a[i] / b[i - 1];
      b[i] -= w * c[i - 1];
      d[i] -= w * d[i - 1];
    }
    for (let i = b.length - 1; i >= 0; i--) m[i + 1] = (d[i] - (i + 1 < b.length ? c[i] * m[i + 2] : 0)) / b[i];
    return m;
  };
  const mx = second(0);
  const my = second(1);
  const evaluate = (t: number): { p: [number, number]; d: [number, number] } => {
    let i = 0;
    while (i < n - 2 && t > knots[i + 1]) i++;
    const h = knots[i + 1] - knots[i];
    const A = (knots[i + 1] - t) / h;
    const B = (t - knots[i]) / h;
    const coord = (axis: 0 | 1, m: number[]) => {
      const y0 = points[i][axis];
      const y1 = points[i + 1][axis];
      const value = A * y0 + B * y1 + ((A * A * A - A) * m[i] + (B * B * B - B) * m[i + 1]) * (h * h) / 6;
      const slope = (y1 - y0) / h + ((-(3 * A * A - 1) * m[i] + (3 * B * B - 1) * m[i + 1]) * h) / 6;
      return [value, slope];
    };
    const [x, dx] = coord(0, mx);
    const [y, dy] = coord(1, my);
    return { p: [x, y], d: [dx, dy] };
  };
  const samples: { t: number; s: number }[] = [{ t: 0, s: 0 }];
  const steps = 64 * (n - 1);
  let previous = evaluate(0).p;
  for (let k = 1; k <= steps; k++) {
    const t = (knots[n - 1] * k) / steps;
    const p = evaluate(t).p;
    samples.push({ t, s: samples[k - 1].s + Math.hypot(p[0] - previous[0], p[1] - previous[1]) });
    previous = p;
  }
  const length = samples[samples.length - 1].s;
  return {
    length,
    at: (s: number) => {
      let k = 1;
      while (k < samples.length - 1 && samples[k].s < s) k++;
      const a = samples[k - 1];
      const b = samples[k];
      const t = a.t + ((s - a.s) / (b.s - a.s || 1)) * (b.t - a.t);
      const e = evaluate(Math.min(knots[n - 1], Math.max(0, t)));
      return { p: e.p, dir: Math.atan2(e.d[1], e.d[0]) };
    },
  };
}

/** Pieces laid out flat along X, or by `on`: each extruded `height` thick, along the surface normal on a solid. */
function placePieces(pieces: Piece[], on: Placed | undefined, height: number, call: string, align: "left" | "center" | "right"): Shape {
  const layout: Layout = { pieces, height, call, align };
  const joined = (solids: Shape[]) => (solids.length === 1 ? solids[0] : union(...solids));
  // Each piece drawn in its own frame and moved there, so the same letter is the same subtree wherever it stands, which the kernel builds once.
  const flat = (spot: (piece: Piece) => Spot) =>
    joined(
      pieces.map((piece) => {
        const { x, y, angle } = spot(piece);
        const drawn = outlineSolid(piece.contours((px, py) => [px, py]), height, call);
        return (angle ? drawn.rotate("z", (angle * 180) / Math.PI) : drawn).at(x, y, 0);
      }),
    );
  if (!on) return flat((piece) => ({ x: piece.s, y: piece.v, angle: 0 }));
  if (on instanceof Frame) return flat((piece) => ({ x: piece.s, y: piece.v, angle: 0 })).in(on);
  const kind = PLACEMENT_KINDS.find((k) => k in on)!;
  const placement = PLACEMENTS[kind] as Placement<Placed>;
  if ("flat" in placement) return flat(placement.flat(on, layout));
  return wrap(placement.solid(on, layout), (on as { project?: string }).project === "parallel", layout);
}

/**
 * Pieces on a surface: each a prism along the normal at its frame, deep enough
 * to meet the surface across its whole width, all clipped to the shell. Parallel
 * projection gives every piece the frame at the text's middle, moved along it.
 */
function wrap(surface: Surface, parallel: boolean, { pieces, height, call }: Layout): Shape {
  const middle = surface.frame(0, 0);
  const solids: Shape[] = [];
  let lo = Infinity;
  let hi = -Infinity;
  for (const piece of pieces) {
    const f = parallel ? middle.at(piece.s, piece.v) : surface.frame(piece.s, piece.v);
    // How far the piece reaches from where the surface is touched: itself, or its whole offset from the middle.
    const across = surface.straightUp ? 0 : 1;
    const reach = parallel
      ? Math.hypot(Math.abs(piece.s) + piece.halfWidth, across * (Math.abs(piece.v) + piece.halfHeight))
      : Math.hypot(piece.halfWidth, across * piece.halfHeight);
    const r = surface.radius(parallel ? middle : f);
    if (!(reach < r * 0.95)) {
      throw new Error(
        parallel
          ? `${call} is too wide to project onto this surface from one direction: project: "radial" wraps it, or a smaller size`
          : `${call}: a letter is wider than the surface bends to take; a smaller size, or a larger solid`,
      );
    }
    const sag = r - Math.sqrt(r * r - reach * reach);
    const length = height + 2 * (sag + 0.5);
    solids.push(outlineSolid(piece.contours((x, y) => [x, y]), length, call).in(f));
    const z = Math.abs(f.y[2]) * piece.halfHeight + Math.abs(f.x[2]) * piece.halfWidth + Math.abs(f.z[2]) * (length / 2);
    lo = Math.min(lo, f.origin[2] - z - 0.5);
    hi = Math.max(hi, f.origin[2] + z + 0.5);
  }
  const { outer, inner } = surface.shell(lo, hi);
  return (solids.length === 1 ? solids[0] : union(...solids)).intersect(outer).cut(inner);
}

export { DEG, type Piece, type V3, checkPlacement, cross3, orient, placePieces, unit3 };
