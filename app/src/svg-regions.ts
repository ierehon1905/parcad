/**
 * Filled shapes painted over each other, settled into one map of regions: each
 * colour's outlines as a viewer would show them, with neighbours sharing one
 * boundary. Nothing is cut from anything, which is what the kernel got wrong
 * on real drawings: a corner lying on another outline, an edge drawn twice a
 * few microns apart, a colour hanging on a point.
 *
 * The curves stay curves. They are split where they meet, pieces that run
 * within `SAME_LINE_MM` of each other become one, and each region's outline is
 * walked over what is left. docs/GOTCHAS.md, "A drawing is settled first".
 */

export type Point = [number, number];

/** One edge of an outline in mm. An ellipse is `centre + u cos a + v sin a`; a circle is one whose `u` and `v` are square and equal. */
export type Curve =
  | { kind: "line"; from: Point; to: Point }
  | { kind: "bezier"; points: Point[] }
  | { kind: "ellipse"; centre: Point; u: Point; v: Point; start: number; sweep: number };

export interface PaintedShape {
  color: string;
  fillRule: "nonzero" | "evenodd";
  /** Closed outlines, each edge starting where the last one ended. */
  outlines: Curve[][];
}

/** What a section takes, of the entries this writes. */
export type OutlineEntry = Point | { through: Point } | { bezier: Point[] };

export interface Contour {
  entries: OutlineEntry[];
  /** How many of the colour's other outlines stand around this one. */
  depth: number;
  solid: boolean;
}

/** Outlines closer than this are one line: a fortieth of a 0.4 mm nozzle. */
const SAME_LINE_MM = 0.01;
/** How far a chord may stand off its curve when asking where two outlines run. */
const CHORD_SAG_MM = SAME_LINE_MM / 10;
/** Two edges within `SAME_LINE_MM` for longer than this run together; for less, they cross or meet. */
const RUN_TOGETHER_MM = SAME_LINE_MM * 6;
/** Where along an edge a region is looked into from: not its middle, which drawn things line up with. */
const OFF_MIDDLE = 0.4637;
/** No piece of a curve has a chord at its ends shorter than this. */
const SHORTEST_CHORD_MM = SAME_LINE_MM / 100;
/** Points this close differ only by rounding. */
const SAME_PLACE_MM = 1e-7;
/** A tip narrower than this is cut off square, and a gap narrower than this at the root of a notch is filled. */
const TIP_MM = 2 * SAME_LINE_MM;
/** Two edges leaving a corner less than this far apart, for each mm along them, make a tip: about 8 degrees. */
const TIP_SPREAD = 0.15;
/** A colour narrower than this on average is a seam between two others, and is left out. */
const SEAM_MM = 5 * SAME_LINE_MM;
/** Two straight edges that turn by less than this, in radians, are one: the kernel welds what turns by less than 0.0001. */
const STRAIGHT_TURN = 0.0003;
/** Rounds of settling before a drawing is refused; drawings take a few. */
const MOST_SETTLINGS = 12;
/** How far the cubics drawn for an ellipse may stand off it. */
const ELLIPSE_TOLERANCE_MM = 0.001;

const minus = (a: Point, b: Point): Point => [a[0] - b[0], a[1] - b[1]];
const mix = (a: Point, b: Point, s: number): Point => [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s];
const apart = (a: Point, b: Point): number => Math.hypot(a[0] - b[0], a[1] - b[1]);

function curvePoint(curve: Curve, t: number): Point {
  if (curve.kind === "line") return mix(curve.from, curve.to, t);
  if (curve.kind === "ellipse") {
    const angle = curve.start + curve.sweep * t;
    const c = Math.cos(angle);
    const s = Math.sin(angle);
    return [curve.centre[0] + curve.u[0] * c + curve.v[0] * s, curve.centre[1] + curve.u[1] * c + curve.v[1] * s];
  }
  // Bernstein's form, weight by weight: asked more than anything else here, so it allocates nothing on the way.
  const { points } = curve;
  const degree = points.length - 1;
  const rest = 1 - t;
  let x = 0;
  let y = 0;
  let choose = 1;
  for (let k = 0; k <= degree; k++) {
    const weight = choose * rest ** (degree - k) * t ** k;
    x += weight * points[k][0];
    y += weight * points[k][1];
    choose = (choose * (degree - k)) / (k + 1);
  }
  return [x, y];
}

function curveSlope(curve: Curve, t: number): Point {
  if (curve.kind === "line") return minus(curve.to, curve.from);
  if (curve.kind === "ellipse") {
    const angle = curve.start + curve.sweep * t;
    const c = Math.cos(angle) * curve.sweep;
    const s = Math.sin(angle) * curve.sweep;
    return [curve.v[0] * c - curve.u[0] * s, curve.v[1] * c - curve.u[1] * s];
  }
  const degree = curve.points.length - 1;
  const hodograph = curve.points.slice(1).map((p, i): Point => [degree * (p[0] - curve.points[i][0]), degree * (p[1] - curve.points[i][1])]);
  return curvePoint({ kind: "bezier", points: hodograph }, t);
}

/** The control points of a Bézier between two parameters, in either direction: its blossom at every mix of the two. */
function bezierBetween(points: Point[], from: number, to: number): Point[] {
  const degree = points.length - 1;
  return points.map((_, k) => {
    let row = points;
    for (let step = 0; step < degree; step++) {
      const t = step < degree - k ? from : to;
      row = row.slice(1).map((p, i) => mix(row[i], p, t));
    }
    return row[0];
  });
}

const isCircle = ({ u, v }: { u: Point; v: Point }): boolean => {
  const size = Math.hypot(u[0], u[1]);
  return Math.abs(size - Math.hypot(v[0], v[1])) < 1e-9 * size && Math.abs(u[0] * v[0] + u[1] * v[1]) < 1e-9 * size * size;
};

/**
 * A stretched arc as cubics, and any other curve as it is. The section's own
 * ellipse is fitted to the part asked for, so two neighbours with different
 * parts of one would get two borders; part of a cubic is the same cubic.
 */
function asCubics(curve: Curve): Curve[] {
  if (curve.kind !== "ellipse" || isCircle(curve)) return [curve];
  const size = Math.max(Math.hypot(...curve.u), Math.hypot(...curve.v));
  // A cubic over a quarter turn stands off a circle by 0.00027 of its radius, and by the sixth power of the turn.
  const turn = (Math.PI / 2) * Math.min(1, (ELLIPSE_TOLERANCE_MM / (0.00028 * size)) ** (1 / 6));
  const count = Math.max(1, Math.ceil(Math.abs(curve.sweep) / turn));
  const handle = ((4 / 3) * Math.tan(curve.sweep / count / 4)) / (curve.sweep / count);
  return Array.from({ length: count }, (_, k): Curve => {
    const [from, to] = [k / count, (k + 1) / count];
    const [a, b] = [curvePoint(curve, from), curvePoint(curve, to)];
    const [leaving, arriving] = [curveSlope(curve, from), curveSlope(curve, to)];
    const reach = handle / count;
    return { kind: "bezier", points: [a, [a[0] + leaving[0] * reach, a[1] + leaving[1] * reach], [b[0] - arriving[0] * reach, b[1] - arriving[1] * reach], b] };
  });
}

/** The circular arc from `a` through `m` to `b`, or the straight edge where the three stand in line. */
function arcThrough(a: Point, m: Point, b: Point): Curve {
  const ab = minus(b, a);
  const am = minus(m, a);
  const turn = 2 * (am[0] * ab[1] - am[1] * ab[0]);
  const squareB = ab[0] ** 2 + ab[1] ** 2;
  if (Math.abs(turn) < 1e-9 * squareB) return { kind: "line", from: a, to: b };
  const squareM = am[0] ** 2 + am[1] ** 2;
  const off: Point = [(squareM * ab[1] - squareB * am[1]) / turn, (squareB * am[0] - squareM * ab[0]) / turn];
  const centre: Point = [a[0] + off[0], a[1] + off[1]];
  const radius = Math.hypot(off[0], off[1]);
  const start = Math.atan2(a[1] - centre[1], a[0] - centre[0]);
  const full = 2 * Math.PI;
  const around = (((Math.atan2(b[1] - centre[1], b[0] - centre[0]) - start) % full) + full) % full;
  return { kind: "ellipse", centre, u: [radius, 0], v: [0, radius], start, sweep: turn > 0 ? around : around - full };
}

/**
 * Part of a curve with its ends put at `start` and `end`, a hair from where
 * they were: a curve of the same kind, so that whatever borders it takes the
 * very same one. On a cubic each end carries the control beside it, which keeps
 * its direction: an editor often draws that control on the end itself, and
 * parted they would make a hook.
 */
function carried(curve: Curve, from: number, to: number, start: Point, end: Point): Curve {
  if (curve.kind === "line") return { kind: "line", from: start, to: end };
  const before = minus(start, curvePoint(curve, from));
  const after = minus(end, curvePoint(curve, to));
  if (curve.kind === "ellipse") {
    const middle = curvePoint(curve, (from + to) / 2);
    return arcThrough(start, [middle[0] + (before[0] + after[0]) / 2, middle[1] + (before[1] + after[1]) / 2], end);
  }
  const points = bezierBetween(curve.points, from, to).map((p, k, all): Point => {
    const [x, y] = mix(before, after, all.length === 4 ? Math.round(k / 3) : k / (all.length - 1));
    return [p[0] + x, p[1] + y];
  });
  return { kind: "bezier", points: [start, ...points.slice(1, -1), end] };
}

/**
 * A control drawn a hair past its end makes a curve set off one way and turn
 * back at once, across the edge before it. Such a start is skipped, and the
 * curve taken from where it is under way.
 */
function withoutHooks(curve: Curve): Curve {
  if (curve.kind !== "bezier") return curve;
  const length = flatten(curve, Infinity).length.at(-1)!;
  if (length < 4 * SAME_LINE_MM) return curve;
  const range = [0, 1];
  for (const atEnd of [false, true]) {
    const point = (s: number) => curvePoint(curve, s);
    const corner = point(atEnd ? 1 : 0);
    const at = (distance: number): [Point, number] => {
      const s = stepIn(point, atEnd, distance, length);
      return [minus(point(atEnd ? 1 - s : s), corner), s];
    };
    const [first] = at(10 * SAME_PLACE_MM);
    const [under, s] = at(SAME_LINE_MM);
    const cosine = (first[0] * under[0] + first[1] * under[1]) / (Math.hypot(...first) * Math.hypot(...under) || 1);
    if (cosine < Math.cos(Math.PI / 12)) range[atEnd ? 1 : 0] = atEnd ? 1 - s : s;
  }
  return range[0] === 0 && range[1] === 1 ? curve : carried(curve, range[0], range[1], curvePoint(curve, 0), curvePoint(curve, 1));
}

/** A curve as chords: the parameter, place and length so far of each end. */
interface Flat {
  curve: Curve;
  t: number[];
  points: Point[];
  length: number[];
}

function flatten(curve: Curve, longest: number): Flat {
  const probes = Array.from({ length: 9 }, (_, k) => curvePoint(curve, k / 8));
  const bends = probes.slice(2).map((p, k) => Math.hypot(p[0] - 2 * probes[k + 1][0] + probes[k][0], p[1] - 2 * probes[k + 1][1] + probes[k][1]));
  // A chord over an eighth of the curve stands off it by about an eighth of the second difference, and by the square of how finely it is cut.
  const forSag = curve.kind === "line" ? 1 : Math.max(4, Math.ceil(8 * Math.sqrt(Math.max(...bends) / 8 / CHORD_SAG_MM)));
  const reach = probes.slice(1).reduce((sum, p, k) => sum + apart(p, probes[k]), 0);
  const steps = Math.min(8192, Math.max(forSag, Math.ceil(reach / longest)));
  const t = Array.from({ length: steps + 1 }, (_, k) => k / steps);
  const points = t.map((at) => curvePoint(curve, at));
  const length = [0];
  for (let k = 1; k < points.length; k++) length.push(length[k - 1] + apart(points[k], points[k - 1]));
  return { curve, t, points, length };
}

function lengthAt(flat: Flat, t: number): number {
  const steps = flat.t.length - 1;
  const k = Math.min(steps - 1, Math.max(0, Math.floor(t * steps)));
  return flat.length[k] + (flat.length[k + 1] - flat.length[k]) * (t * steps - k);
}

/** The chords of every curve by the square they cross, for finding neighbours. */
class ChordGrid {
  private readonly cells = new Map<number, number[]>();
  readonly curveOf: number[] = [];
  readonly stepOf: number[] = [];

  constructor(
    private readonly flats: { points: Point[] }[],
    private readonly cell: number,
  ) {
    flats.forEach((flat, curve) => {
      for (let step = 0; step + 1 < flat.points.length; step++) {
        const chord = this.curveOf.length;
        this.curveOf.push(curve);
        this.stepOf.push(step);
        this.around(flat.points[step], flat.points[step + 1], (key) => {
          const held = this.cells.get(key);
          if (held) held.push(chord);
          else this.cells.set(key, [chord]);
        });
      }
    });
  }

  private around(a: Point, b: Point, visit: (key: number) => void): void {
    const x0 = Math.floor((Math.min(a[0], b[0]) - SAME_LINE_MM) / this.cell);
    const x1 = Math.floor((Math.max(a[0], b[0]) + SAME_LINE_MM) / this.cell);
    const y0 = Math.floor((Math.min(a[1], b[1]) - SAME_LINE_MM) / this.cell);
    const y1 = Math.floor((Math.max(a[1], b[1]) + SAME_LINE_MM) / this.cell);
    for (let x = x0; x <= x1; x++) for (let y = y0; y <= y1; y++) visit(x * 65536 + y);
  }

  /** Every two chords of different curves whose boxes come within `SAME_LINE_MM`, once each. */
  eachPair(visit: (a: number, b: number) => void): void {
    const ends = (chord: number): [Point, Point] => {
      const { points } = this.flats[this.curveOf[chord]];
      const step = this.stepOf[chord];
      return [points[step], points[step + 1]];
    };
    for (const [key, chords] of this.cells) {
      for (let i = 0; i < chords.length; i++) {
        const [a, b] = ends(chords[i]);
        for (let j = i + 1; j < chords.length; j++) {
          if (this.curveOf[chords[i]] === this.curveOf[chords[j]]) continue;
          const [c, d] = ends(chords[j]);
          const left = Math.max(Math.min(a[0], b[0]), Math.min(c[0], d[0]));
          const low = Math.max(Math.min(a[1], b[1]), Math.min(c[1], d[1]));
          if (left > Math.min(Math.max(a[0], b[0]), Math.max(c[0], d[0])) + SAME_LINE_MM) continue;
          if (low > Math.min(Math.max(a[1], b[1]), Math.max(c[1], d[1])) + SAME_LINE_MM) continue;
          // Two chords can share several squares; the one holding the corner where their boxes meet answers for them.
          if (Math.floor(left / this.cell) * 65536 + Math.floor(low / this.cell) !== key) continue;
          visit(chords[i], chords[j]);
        }
      }
    }
  }

  /** The distance from `p` along the unit vector `way` to the first chord it meets or grazes, past `from` and up to `most`. */
  firstAlong(p: Point, way: Point, from: number, most: number): number {
    let hit = most;
    const square = [Math.floor(p[0] / this.cell), Math.floor(p[1] / this.cell)];
    const step = way.map((v) => (v < 0 ? -1 : 1));
    const every = way.map((v) => (v === 0 ? Infinity : this.cell / Math.abs(v)));
    const edge = way.map((v, k) => (v === 0 ? Infinity : ((square[k] + (v < 0 ? 0 : 1)) * this.cell - p[k]) / v));
    for (let gone = 0; gone < hit; ) {
      for (const chord of this.cells.get(square[0] * 65536 + square[1]) ?? []) {
        const { points } = this.flats[this.curveOf[chord]];
        const [a, b] = [points[this.stepOf[chord]], points[this.stepOf[chord] + 1]];
        const [ax, ay, bx, by] = [a[0] - p[0], a[1] - p[1], b[0] - p[0], b[1] - p[1]];
        const sideA = way[0] * ay - way[1] * ax;
        const sideB = way[0] * by - way[1] * bx;
        // A chord the ray only grazes stops it too: short of that chord, the way is clear for certain.
        if (Math.min(sideA, sideB) > SAME_LINE_MM || Math.max(sideA, sideB) < -SAME_LINE_MM) continue;
        const aheadA = way[0] * ax + way[1] * ay;
        const aheadB = way[0] * bx + way[1] * by;
        const crossed = sideA > 0 !== sideB > 0 ? aheadA + (sideA / (sideA - sideB)) * (aheadB - aheadA) : Infinity;
        const grazed = Math.min(Math.abs(sideA) <= SAME_LINE_MM ? aheadA : Infinity, Math.abs(sideB) <= SAME_LINE_MM ? aheadB : Infinity);
        for (const distance of [crossed, grazed]) if (distance > from && distance < hit) hit = distance;
      }
      const next = edge[0] < edge[1] ? 0 : 1;
      gone = edge[next];
      edge[next] += every[next];
      square[next] += step[next];
    }
    return hit;
  }

  /** The curves with a chord in the square around a point. */
  curvesNear(p: Point): Set<number> {
    const found = new Set<number>();
    this.around(p, p, (key) => this.cells.get(key)?.forEach((chord) => found.add(this.curveOf[chord])));
    return found;
  }
}

/**
 * Where two chords cross, as fractions of each, or nothing. Each has to have an
 * end clearly on either side of the other: for two that run on in one line the
 * sum is rounding over rounding, and lands anywhere.
 */
function chordsCross(a: Point, b: Point, c: Point, d: Point): [number, number] | undefined {
  const ab = minus(b, a);
  const cd = minus(d, c);
  const standsOff = (p: Point, from: Point, way: Point) => (way[0] * (p[1] - from[1]) - way[1] * (p[0] - from[0])) / (Math.hypot(way[0], way[1]) || 1);
  const [sideA, sideB] = [standsOff(a, c, cd), standsOff(b, c, cd)];
  const [sideC, sideD] = [standsOff(c, a, ab), standsOff(d, a, ab)];
  const parted = (one: number, two: number) => Math.min(one, two) < -SAME_PLACE_MM / 100 && Math.max(one, two) > SAME_PLACE_MM / 100;
  return parted(sideA, sideB) && parted(sideC, sideD) ? [sideA / (sideA - sideB), sideC / (sideC - sideD)] : undefined;
}

/** The stretch of chord `a`–`b` within `reach` of segment `c`–`d`, as fractions of the chord. */
function within(a: Point, b: Point, c: Point, d: Point, reach: number): [number, number] | undefined {
  const along = minus(b, a);
  const square = along[0] ** 2 + along[1] ** 2;
  let lo = Infinity;
  let hi = -Infinity;
  const take = (from: number, to: number) => {
    if (to < 0 || from > 1 || from > to) return;
    lo = Math.min(lo, Math.max(0, from));
    hi = Math.max(hi, Math.min(1, to));
  };
  for (const end of [c, d]) {
    const off = minus(a, end);
    const half = off[0] * along[0] + off[1] * along[1];
    const rest = off[0] ** 2 + off[1] ** 2 - reach * reach;
    if (square < 1e-24) {
      if (rest <= 0) take(0, 1);
      continue;
    }
    const root = half * half - square * rest;
    if (root >= 0) take((-half - Math.sqrt(root)) / square, (-half + Math.sqrt(root)) / square);
  }
  const other = minus(d, c);
  const size = Math.hypot(other[0], other[1]);
  if (size > 1e-12) {
    const way: Point = [other[0] / size, other[1] / size];
    const off = minus(a, c);
    // Both the distance across `c`–`d` and the place along it are linear over the chord, so each bound is one interval.
    const limits: [number, number, number, number][] = [
      [off[0] * way[1] - off[1] * way[0], along[0] * way[1] - along[1] * way[0], -reach, reach],
      [off[0] * way[0] + off[1] * way[1], along[0] * way[0] + along[1] * way[1], 0, size],
    ];
    let from = 0;
    let to = 1;
    for (const [start, rate, least, most] of limits) {
      if (Math.abs(rate) < 1e-15) {
        if (start < least || start > most) to = -1;
        continue;
      }
      const one = (least - start) / rate;
      const two = (most - start) / rate;
      from = Math.max(from, Math.min(one, two));
      to = Math.min(to, Math.max(one, two));
    }
    if (to >= from) take(from, to);
  }
  return lo <= hi ? [lo, hi] : undefined;
}

/** The nearest place on a curve to a point: the nearest chord, then Newton's method on the curve itself. */
function nearestOn(flat: Flat, p: Point): { t: number; distance: number } {
  let best = { t: 0, distance: Infinity };
  for (let k = 0; k + 1 < flat.points.length; k++) {
    const a = flat.points[k];
    const along = minus(flat.points[k + 1], a);
    const square = along[0] ** 2 + along[1] ** 2 || 1;
    const s = Math.max(0, Math.min(1, ((p[0] - a[0]) * along[0] + (p[1] - a[1]) * along[1]) / square));
    const distance = Math.hypot(a[0] + s * along[0] - p[0], a[1] + s * along[1] - p[1]);
    if (distance < best.distance) best = { t: flat.t[k] + s * (flat.t[k + 1] - flat.t[k]), distance };
  }
  best.distance = apart(curvePoint(flat.curve, best.t), p);
  let t = best.t;
  for (let round = 0; round < 8; round++) {
    const off = minus(curvePoint(flat.curve, t), p);
    const slope = curveSlope(flat.curve, t);
    const square = slope[0] ** 2 + slope[1] ** 2;
    if (square < 1e-18) break;
    t = Math.max(0, Math.min(1, t - (off[0] * slope[0] + off[1] * slope[1]) / square));
    const distance = apart(curvePoint(flat.curve, t), p);
    if (distance < best.distance) best = { t, distance };
  }
  return best;
}

/** Where two curves cross, from a guess on their chords. */
function crossingFrom(a: Curve, b: Curve, guessA: number, guessB: number): { a: number; b: number } {
  let s = guessA;
  let t = guessB;
  for (let round = 0; round < 12; round++) {
    const off = minus(curvePoint(b, t), curvePoint(a, s));
    if (Math.hypot(off[0], off[1]) < 1e-12) break;
    const da = curveSlope(a, s);
    const db = curveSlope(b, t);
    const turn = da[0] * db[1] - da[1] * db[0];
    if (Math.abs(turn) < 1e-12) break;
    s = Math.max(0, Math.min(1, s + (off[0] * db[1] - off[1] * db[0]) / turn));
    t = Math.max(0, Math.min(1, t + (off[0] * da[1] - off[1] * da[0]) / turn));
  }
  const found = apart(curvePoint(a, s), curvePoint(b, t));
  return found <= apart(curvePoint(a, guessA), curvePoint(b, guessB)) ? { a: s, b: t } : { a: guessA, b: guessB };
}

/** Corners, crossings and the ends of shared runs, each one place however many curves meet there. */
class Places {
  private readonly at: Point[] = [];
  private readonly rank: number[] = [];
  private readonly parent: number[] = [];
  private readonly cells = new Map<string, number[]>();

  /** A drawn corner outranks a crossing, which outranks the end of a run: the highest keeps its position. */
  add(p: Point, rank: number): number {
    const id = this.at.length;
    this.at.push(p);
    this.rank.push(rank);
    this.parent.push(id);
    const x = Math.floor(p[0] / SAME_LINE_MM);
    const y = Math.floor(p[1] / SAME_LINE_MM);
    for (let i = x - 1; i <= x + 1; i++) {
      for (let j = y - 1; j <= y + 1; j++) {
        for (const other of this.cells.get(`${i},${j}`) ?? []) if (apart(this.at[other], p) < SAME_LINE_MM) this.join(id, other);
      }
    }
    const key = `${x},${y}`;
    const held = this.cells.get(key);
    if (held) held.push(id);
    else this.cells.set(key, [id]);
    return id;
  }

  join(a: number, b: number): void {
    const one = this.find(a);
    const two = this.find(b);
    if (one === two) return;
    const oneWins = this.rank[one] > this.rank[two] || (this.rank[one] === this.rank[two] && one < two);
    this.parent[oneWins ? two : one] = oneWins ? one : two;
  }

  find(id: number): number {
    while (this.parent[id] !== id) {
      this.parent[id] = this.parent[this.parent[id]];
      id = this.parent[id];
    }
    return id;
  }

  move(id: number, to: Point): void {
    this.at[this.find(id)] = to;
  }

  position(id: number): Point {
    return this.at[this.find(id)];
  }

  /** One id for each place. */
  all(): number[] {
    return this.at.map((_, id) => id).filter((id) => this.find(id) === id);
  }
}

const RANK_RUN_END = 0;
const RANK_CROSSING = 1;
const RANK_CORNER = 2;

/** Part of a curve between two places, from `from` to `to` along it. */
interface Piece {
  curve: Curve;
  /** The drawn curve this is an unmoved part of, or -1: two such parts in a row are one edge. */
  source: number;
  from: number;
  to: number;
  start: number;
  end: number;
  /** Chords along it, and where each of their ends is on the curve as it was drawn. */
  points: Point[];
  drawnAs: number;
  drawnAt: number[];
  length: number;
}

const piecePoint = (piece: Piece, s: number): Point => curvePoint(piece.curve, piece.from + s * (piece.to - piece.from));

/** Every curve's splits: the parameter, and the place it is split at. `following` is the next curve of each one's outline. */
function splitsOf(flats: Flat[], following: number[], grid: ChordGrid, places: Places): { t: number; place: number }[][] {
  const splits: { t: number; place: number }[][] = flats.map(({ curve }) => [
    { t: 0, place: places.add(curvePoint(curve, 0), RANK_CORNER) },
    { t: 1, place: places.add(curvePoint(curve, 1), RANK_CORNER) },
  ]);
  const meet = (a: number, ta: number, b: number, tb: number, rank: number) => {
    const one = places.add(curvePoint(flats[a].curve, ta), rank);
    const two = places.add(curvePoint(flats[b].curve, tb), rank);
    places.join(one, two);
    splits[a].push({ t: ta, place: one });
    splits[b].push({ t: tb, place: two });
  };

  interface Contact {
    from: number;
    to: number;
    /** The closest the two come here, or a crossing. */
    a: number;
    b: number;
    distance: number;
    crosses: boolean;
  }
  const contacts = new Map<number, Contact[]>();
  grid.eachPair((one, two) => {
    const [first, second] = grid.curveOf[one] < grid.curveOf[two] ? [one, two] : [two, one];
    const flatA = flats[grid.curveOf[first]];
    const flatB = flats[grid.curveOf[second]];
    const i = grid.stepOf[first];
    const j = grid.stepOf[second];
    const a = flatA.points[i];
    const b = flatA.points[i + 1];
    const c = flatB.points[j];
    const d = flatB.points[j + 1];
    const near = within(a, b, c, d, SAME_LINE_MM);
    if (!near) return;
    const ab = minus(b, a);
    const cd = minus(d, c);
    const crossing = chordsCross(a, b, c, d);
    const crosses = crossing !== undefined;
    let [s, r] = crossing ?? [0, 0];
    let distance = 0;
    if (!crosses) {
      distance = Infinity;
      const tryEnd = (p: Point, from: Point, along: Point, place: (s: number) => [number, number]) => {
        const at = Math.max(0, Math.min(1, ((p[0] - from[0]) * along[0] + (p[1] - from[1]) * along[1]) / (along[0] ** 2 + along[1] ** 2 || 1)));
        const gap = Math.hypot(from[0] + at * along[0] - p[0], from[1] + at * along[1] - p[1]);
        if (gap >= distance) return;
        distance = gap;
        [s, r] = place(at);
      };
      tryEnd(a, c, cd, (at) => [0, at]);
      tryEnd(b, c, cd, (at) => [1, at]);
      tryEnd(c, a, ab, (at) => [at, 0]);
      tryEnd(d, a, ab, (at) => [at, 1]);
    }
    const onA = (at: number) => flatA.t[i] + at * (flatA.t[i + 1] - flatA.t[i]);
    const onB = (at: number) => flatB.t[j] + at * (flatB.t[j + 1] - flatB.t[j]);
    const key = grid.curveOf[first] * flats.length + grid.curveOf[second];
    const contact = { from: onA(near[0]), to: onA(near[1]), a: onA(s), b: onB(r), distance, crosses };
    const held = contacts.get(key);
    if (held) held.push(contact);
    else contacts.set(key, [contact]);
  });

  for (const [key, found] of contacts) {
    const a = Math.floor(key / flats.length);
    const b = key % flats.length;
    const flatA = flats[a];
    const flatB = flats[b];
    found.sort((one, two) => one.from - two.from);
    for (let k = 0; k < found.length; ) {
      const run = [found[k]];
      let to = found[k].to;
      for (k++; k < found.length && lengthAt(flatA, found[k].from) - lengthAt(flatA, to) < SAME_LINE_MM; k++) {
        run.push(found[k]);
        to = Math.max(to, found[k].to);
      }
      const from = run[0].from;
      if (lengthAt(flatA, to) - lengthAt(flatA, from) > RUN_TOGETHER_MM) {
        // Two edges of one outline parting slowly from their own corner are a tip, not a border drawn twice: `withoutTips` squares it off.
        const corner = from === 0 ? 0 : 1;
        const beside = following[a] === b || following[b] === a;
        const far = nearestOn(flatB, curvePoint(flatA.curve, corner === 0 ? to : from)).t;
        const parts = corner === 0 ? to < 1 : to === 1 && from > 0;
        const atCorner = apart(curvePoint(flatA.curve, corner), curvePoint(flatB.curve, far < 0.5 ? 0 : 1)) < SAME_PLACE_MM;
        const crossed = run.some((contact) => contact.crosses && apart(curvePoint(flatA.curve, contact.a), curvePoint(flatA.curve, corner)) > SAME_LINE_MM);
        if (beside && parts && far > 0 && far < 1 && atCorner && !crossed) continue;
        for (const end of [from, to]) meet(a, end, b, nearestOn(flatB, curvePoint(flatA.curve, end)).t, RANK_RUN_END);
        continue;
      }
      const crossings = run.filter((contact) => contact.crosses);
      for (const contact of crossings) {
        const at = crossingFrom(flatA.curve, flatB.curve, contact.a, contact.b);
        meet(a, at.a, b, at.b, RANK_CROSSING);
      }
      if (crossings.length) continue;
      const closest = run.reduce((best, contact) => (contact.distance < best.distance ? contact : best));
      meet(a, closest.a, b, closest.b, RANK_RUN_END);
    }
  }

  // A place that moved onto a corner, or was found between two other curves, may lie on a third.
  for (const place of places.all()) {
    const p = places.position(place);
    for (const curve of grid.curvesNear(p)) {
      if (splits[curve].some((split) => places.find(split.place) === place)) continue;
      const near = nearestOn(flats[curve], p);
      if (near.distance < SAME_LINE_MM) splits[curve].push({ t: near.t, place });
    }
  }
  return splits;
}

function distanceToPolyline(p: Point, points: Point[]): number {
  let best = Infinity;
  for (let k = 0; k + 1 < points.length; k++) {
    const a = points[k];
    const along = minus(points[k + 1], a);
    const s = Math.max(0, Math.min(1, ((p[0] - a[0]) * along[0] + (p[1] - a[1]) * along[1]) / (along[0] ** 2 + along[1] ** 2 || 1)));
    best = Math.min(best, Math.hypot(a[0] + s * along[0] - p[0], a[1] + s * along[1] - p[1]));
  }
  return best;
}

function piecesOf(flats: Flat[], splits: { t: number; place: number }[][], places: Places): Piece[] {
  const kept = new Map<string, Piece[]>();
  const kinds = { line: 0, ellipse: 1, bezier: 2 };
  for (const list of splits) {
    for (const split of list) split.place = places.find(split.place);
    list.sort((one, two) => one.t - two.t);
  }
  flats.forEach((flat, source) => {
    for (let k = 0; k + 1 < splits[source].length; k++) {
      const { t: from, place: start } = splits[source][k];
      const { t: to, place: end } = splits[source][k + 1];
      if (to <= from) continue;
      const length = lengthAt(flat, to) - lengthAt(flat, from);
      // A piece that leaves a place and comes straight back was drawn within it.
      if (start === end && length < 2 * RUN_TOGETHER_MM) continue;
      const [first, last] = [places.position(start), places.position(end)];
      const stays = apart(first, curvePoint(flat.curve, from)) < 1e-11 && apart(last, curvePoint(flat.curve, to)) < 1e-11;
      // A chord that starts a rounding error from the split would point anywhere, and a place's edges are told apart by where they point.
      const clear = (k: number) => flat.t[k] > from && flat.t[k] < to && lengthAt(flat, flat.t[k]) - lengthAt(flat, from) > SHORTEST_CHORD_MM && lengthAt(flat, to) - lengthAt(flat, flat.t[k]) > SHORTEST_CHORD_MM;
      const drawnAt = [from, ...flat.t.filter((_, k) => clear(k)), to];
      const shared = { start, end, points: [], drawnAs: source, drawnAt, length };
      const piece: Piece = stays ? { curve: flat.curve, source, from, to, ...shared } : { curve: carried(flat.curve, from, to, first, last), source: -1, from: 0, to: 1, ...shared };
      piece.points = [first, ...drawnAt.slice(1, -1).map((t) => piecePoint(piece, (t - from) / (to - from))), last];
      const key = `${Math.min(start, end)},${Math.max(start, end)}`;
      const beside = kept.get(key) ?? [];
      const same = beside.findIndex((other) => {
        const reach = 3 * SAME_LINE_MM;
        return piece.points.every((p) => distanceToPolyline(p, other.points) < reach) && other.points.every((p) => distanceToPolyline(p, piece.points) < reach);
      });
      if (same < 0) kept.set(key, [...beside, piece]);
      else if (kinds[piece.curve.kind] < kinds[beside[same].curve.kind]) beside[same] = piece;
    }
  });
  return [...kept.values()].flat();
}

/**
 * Put the places along a run of straight edges that turns by less than the
 * kernel can see onto one line: it welds such faces together, and then loses
 * track of the ones that were a hair off. How far the furthest place moved.
 */
function levelled(pieces: Piece[], places: Places): number {
  const lines = pieces.filter((piece) => piece.curve.kind === "line");
  const from = new Map<number, number[]>();
  const join = (a: number, b: number) => from.set(a, [...(from.get(a) ?? []), b]);
  for (const { start, end } of lines) {
    join(start, end);
    join(end, start);
  }
  /** The place after `at`, coming from `before`, if the way on is as good as straight. */
  const onward = (before: number, at: number): number | undefined => {
    const into = minus(places.position(at), places.position(before));
    return from.get(at)!.find((next) => {
      const out = minus(places.position(next), places.position(at));
      const turn = Math.abs(into[0] * out[1] - into[1] * out[0]) / (Math.hypot(...into) * Math.hypot(...out) || 1);
      return next !== before && into[0] * out[0] + into[1] * out[1] > 0 && turn < STRAIGHT_TURN;
    });
  };
  const seen = new Set<string>();
  const runs: number[][] = [];
  for (const { start, end } of lines) {
    if (seen.has(`${start},${end}`)) continue;
    const run = [start, end];
    for (let ends = 0; ends < 2; ends++) {
      for (let next = onward(run[run.length - 2], run[run.length - 1]); next !== undefined && !run.includes(next); next = onward(run[run.length - 2], run[run.length - 1])) run.push(next);
      run.reverse();
    }
    run.slice(1).forEach((place, k) => seen.add(`${run[k]},${place}`).add(`${place},${run[k]}`));
    if (run.length > 2) runs.push(run);
  }
  const before = new Map(runs.flat().map((place) => [place, places.position(place)]));
  // One run can end on another, or cross it, so each is put straight again until none has to move.
  for (let round = 0, most = Infinity; round < 60 && most > 1e-12; round++) {
    most = 0;
    for (const run of runs) {
      const [a, b] = [places.position(run[0]), places.position(run[run.length - 1])];
      const along = minus(b, a);
      for (const place of run.slice(1, -1)) {
        const p = places.position(place);
        const onto = mix(a, b, ((p[0] - a[0]) * along[0] + (p[1] - a[1]) * along[1]) / (along[0] ** 2 + along[1] ** 2));
        const step = apart(p, onto);
        if (step < 1e-13 || step > SAME_LINE_MM) continue;
        places.move(place, onto);
        most = Math.max(most, step);
      }
    }
  }
  return Math.max(0, ...[...before].map(([place, was]) => apart(was, places.position(place))));
}

/**
 * Moving ends onto shared places can carry one piece across another by a hair,
 * and a map whose edges cross has no regions to walk. The places around such a
 * crossing are too close to tell apart, so they become one; with no two that
 * near, the crossing becomes a place itself. A place a piece passes over parts
 * it. Again, until there is none of either.
 */
function settledPieces(flats: Flat[], splits: { t: number; place: number }[][], places: Places, cell: number): Piece[] {
  for (let round = 0; ; round++) {
    const pieces = piecesOf(flats, splits, places);
    const grid = new ChordGrid(pieces, cell);
    const crossed: { at: Point; splits: { curve: number; t: number }[] }[] = [];
    grid.eachPair((one, two) => {
      const first = pieces[grid.curveOf[one]].points;
      const second = pieces[grid.curveOf[two]].points;
      const [a, b] = [first[grid.stepOf[one]], first[grid.stepOf[one] + 1]];
      const crossing = chordsCross(a, b, second[grid.stepOf[two]], second[grid.stepOf[two] + 1]);
      if (crossing) {
        const [s, r] = crossing;
        const along = (chord: number, part: number) => {
          const { drawnAs, drawnAt } = pieces[grid.curveOf[chord]];
          const step = grid.stepOf[chord];
          return { curve: drawnAs, t: drawnAt[step] + part * (drawnAt[step + 1] - drawnAt[step]) };
        };
        crossed.push({ at: mix(a, b, s), splits: [along(one, s), along(two, r)] });
      }
    });
    const all = places.all();
    let parted = false;
    for (const place of all) {
      const p = places.position(place);
      for (const index of grid.curvesNear(p)) {
        const { start, end, points, drawnAs, drawnAt } = pieces[index];
        if (start === place || end === place || distanceToPolyline(p, points) > SAME_LINE_MM / 2) continue;
        const { t } = nearestOn(flats[drawnAs], p);
        if (t <= drawnAt[0] || t >= drawnAt[drawnAt.length - 1]) continue;
        splits[drawnAs].push({ t, place });
        parted = true;
      }
    }
    // Levelling moves places too, so what it moved by more than rounding is asked again.
    const settled = !crossed.length && !parted;
    if (settled && levelled(pieces, places) < SAME_PLACE_MM) return piecesOf(flats, splits, places);
    if (round === MOST_SETTLINGS) {
      if (!crossed.length) return piecesOf(flats, splits, places);
      const [x, y] = crossed[0].at;
      throw new Error(`svg could not tell the drawing's outlines apart near [${x.toFixed(2)}, ${y.toFixed(2)}] mm: they cross again and again within ${SAME_LINE_MM} mm. Build it at another { width }, or simplify the shapes there`);
    }
    for (const { at, splits: cuts } of crossed) {
      const close = all.filter((place) => apart(places.position(place), at) < 2.5 * SAME_LINE_MM && places.find(place) === place);
      for (const place of close.slice(1)) places.join(close[0], place);
      if (close.length > 1) continue;
      const place = places.add(at, RANK_CROSSING);
      for (const { curve, t } of cuts) splits[curve].push({ t, place });
    }
  }
}

/** Whether closed outlines of chords, filled by a rule, hold a point: asked of only the chords at its height. */
function fills(outlines: Point[][], fillRule: "nonzero" | "evenodd"): (x: number, y: number) => boolean {
  let [left, right, low, high] = [Infinity, -Infinity, Infinity, -Infinity];
  for (const outline of outlines) {
    for (const [x, y] of outline) {
      if (x < left) left = x;
      if (x > right) right = x;
      if (y < low) low = y;
      if (y > high) high = y;
    }
  }
  const count = Math.max(1, Math.ceil(outlines.reduce((sum, outline) => sum + outline.length, 0) / 8));
  const height = (high - low) / count || 1;
  const bandOf = (y: number) => Math.max(0, Math.min(count - 1, Math.floor((y - low) / height)));
  const bands: number[][] = Array.from({ length: count }, () => []);
  for (const outline of outlines) {
    for (let k = 0; k < outline.length; k++) {
      const [ax, ay] = outline[k];
      const [bx, by] = outline[(k + 1) % outline.length];
      if (ay === by) continue;
      const last = bandOf(Math.max(ay, by));
      for (let band = bandOf(Math.min(ay, by)); band <= last; band++) bands[band].push(ax, ay, bx, by);
    }
  }
  return (x, y) => {
    if (x < left || x > right || y < low || y > high) return false;
    let winding = 0;
    let crossings = 0;
    const band = bands[bandOf(y)];
    for (let k = 0; k < band.length; k += 4) {
      const ay = band[k + 1];
      const by = band[k + 3];
      if (ay > y === by > y || x >= band[k] + ((band[k + 2] - band[k]) * (y - ay)) / (by - ay)) continue;
      crossings++;
      winding += by > ay ? 1 : -1;
    }
    return fillRule === "evenodd" ? crossings % 2 === 1 : winding !== 0;
  };
}

/** Part of a region's outline along one curve, walked from `from` to `to`. `start` and `end` are where that is. */
interface Edge {
  curve: Curve;
  /** The drawn curve it is an unmoved part of, or -1. */
  source: number;
  from: number;
  to: number;
  start: Point;
  end: Point;
  length: number;
  /** Whether the colour comes to this edge's end more than once. */
  meets: boolean;
  /** Put in to close a corner that was cut back. */
  closes?: boolean;
}

const edgePoint = (edge: Edge, s: number): Point => curvePoint(edge.curve, edge.from + s * (edge.to - edge.from));

function edgeEntries(edge: Edge): OutlineEntry[] {
  const { curve, from, to, start, end } = edge;
  if (curve.kind === "line") return [start];
  if (curve.kind === "bezier") {
    // A control drawn on its end stays exactly there: a rounding error apart, it would give the end a direction of its own.
    const controls = bezierBetween(curve.points, from, to).slice(1, -1);
    return [start, { bezier: controls.map((p) => (apart(p, start) < SAME_PLACE_MM ? start : apart(p, end) < SAME_PLACE_MM ? end : p)) }];
  }
  return [start, { through: edgePoint(edge, 0.5) }];
}

/** The fraction of a curve, from one end, at which it is first `distance` from that end. */
function stepIn(point: (s: number) => Point, fromEnd: boolean, distance: number, length: number): number {
  const at = (s: number) => point(fromEnd ? 1 - s : s);
  const corner = at(0);
  let hi = Math.min(1, distance / Math.max(length, 1e-9));
  while (hi < 1 && apart(at(hi), corner) < distance) hi = Math.min(1, hi * 1.3);
  let lo = 0;
  for (let round = 0; round < 40; round++) {
    const mid = (lo + hi) / 2;
    if (apart(at(mid), corner) < distance) lo = mid;
    else hi = mid;
  }
  return hi;
}

/** Shorten the two edges at a corner to `distance` from it, and close the opening with a straight edge. */
function cutBack(before: Edge, after: Edge, distance: number): Edge {
  const s = 1 - stepIn((at) => edgePoint(before, at), true, distance, before.length);
  const r = stepIn((at) => edgePoint(after, at), false, distance, after.length);
  const one = edgePoint(before, s);
  const two = edgePoint(after, r);
  Object.assign(before, { to: before.from + s * (before.to - before.from), end: one, length: before.length * s, meets: false });
  Object.assign(after, { from: after.from + r * (after.to - after.from), start: two, length: after.length * (1 - r) });
  return { curve: { kind: "line", from: one, to: two }, from: 0, to: 1, start: one, end: two, length: apart(one, two), source: -1, meets: false, closes: true };
}

/** How far apart two edges are at one distance from the corner between them. */
function spread(before: Edge, after: Edge, distance: number): number {
  const one = edgePoint(before, 1 - stepIn((at) => edgePoint(before, at), true, distance, before.length));
  const two = edgePoint(after, stepIn((at) => edgePoint(after, at), false, distance, after.length));
  return apart(one, two);
}

/** Square off every tip and notch whose two edges leave the corner almost together. */
function withoutTips(outline: Edge[]): Edge[] {
  const edges = [...outline];
  for (let k = 0, rounds = 0; k < edges.length && edges.length > 1 && rounds < 4 * outline.length; rounds++) {
    const before = edges[k];
    const next = (k + 1) % edges.length;
    const after = edges[next];
    const shorter = Math.min(before.length, after.length);
    const sharp = [TIP_MM / 10, TIP_MM, 5 * TIP_MM].some((from) => from < 0.5 * shorter && spread(before, after, from) < TIP_SPREAD * from);
    if (before.closes || after.closes || !sharp) {
      k++;
      continue;
    }
    let distance = TIP_MM;
    while (distance < 0.9 * shorter && spread(before, after, distance) < TIP_MM) distance *= 1.25;
    if (distance < 0.9 * shorter) {
      edges.splice(k + 1, 0, cutBack(before, after, distance));
      k += 2;
      continue;
    }
    if (edges.length < 3) break;
    // The shorter edge lies along the other for its whole length: go on from its far end.
    const gone = before.length <= after.length ? k : next;
    const [left, far] = gone === k ? [after, before.start] : [before, after.end];
    const along = stepIn((s) => edgePoint(left, s), left === before, shorter, left.length);
    const rest = { source: -1, from: 0, to: 1, length: left.length * (1 - along) };
    const at = (s: number) => left.from + s * (left.to - left.from);
    if (left === before) Object.assign(before, { ...rest, curve: carried(before.curve, before.from, at(1 - along), before.start, far), end: far, meets: after.meets });
    else Object.assign(after, { ...rest, curve: carried(after.curve, at(along), after.to, far, after.end), start: far });
    edges.splice(gone, 1);
    k = Math.max(0, k - 1);
  }
  return edges;
}

/**
 * Where a colour comes to one place twice it would touch itself at a point,
 * and no solid closes there: cut each of its corners back until it stands clear.
 */
function standingClear(edges: Edge[]): Edge[] {
  const out: Edge[] = [];
  edges.forEach((before, k) => {
    out.push(before);
    const after = edges[(k + 1) % edges.length];
    if (!before.meets || before === after) return;
    const corner = before.end;
    const into = minus(edgePoint(before, 1 - stepIn((s) => edgePoint(before, s), true, SAME_LINE_MM, before.length)), corner);
    const away = minus(edgePoint(after, stepIn((s) => edgePoint(after, s), false, SAME_LINE_MM, after.length)), corner);
    // Only a corner the colour fills less than half of can be cut back; the other one at this place is.
    if (away[0] * into[1] - away[1] * into[0] < -1e-6 * SAME_LINE_MM * SAME_LINE_MM) return;
    const most = 0.3 * Math.min(before.length, after.length);
    for (let distance = 2 * SAME_LINE_MM; distance < most; distance *= 1.4) {
      const one = edgePoint(before, 1 - stepIn((s) => edgePoint(before, s), true, distance, before.length));
      const two = edgePoint(after, stepIn((s) => edgePoint(after, s), false, distance, after.length));
      if (distanceToPolyline(corner, [one, two]) < SAME_LINE_MM) continue;
      out.push(cutBack(before, after, distance));
      return;
    }
  });
  return out;
}

/** Straight edges that run on into each other, as one. */
function straightened(edges: Edge[]): Edge[] {
  const out: Edge[] = [];
  const joined = (one: Edge, two: Edge): Edge | undefined => {
    if (one.curve.kind !== "line" || two.curve.kind !== "line" || one.meets || distanceToPolyline(one.end, [one.start, two.end]) > 1e-9) return undefined;
    return { ...two, curve: { kind: "line", from: one.start, to: two.end }, from: 0, to: 1, start: one.start, length: apart(one.start, two.end) };
  };
  for (const edge of edges) {
    const last = out[out.length - 1];
    const run = last && joined(last, edge);
    if (run) out[out.length - 1] = run;
    else out.push(edge);
  }
  const around = out.length > 3 && joined(out[out.length - 1], out[0]);
  return around ? [around, ...out.slice(1, -1)] : out;
}

function polygonArea(points: Point[]): number {
  let twice = 0;
  for (let k = 0; k < points.length; k++) {
    const [ax, ay] = points[k];
    const [bx, by] = points[(k + 1) % points.length];
    twice += ax * by - bx * ay;
  }
  return twice / 2;
}

/**
 * Each colour's outlines as the drawing shows them, later shapes over earlier
 * ones, in the order the colours first show. A colour nothing shows of is left out.
 */
export function paintedRegions(shapes: PaintedShape[]): Map<string, Contour[]> {
  const regions = new Map<string, Contour[]>();
  const outlines = shapes.map((shape) => shape.outlines.map((outline) => outline.flatMap(asCubics).map(withoutHooks)));
  const curves = outlines.flat(2);
  if (!curves.length) return regions;
  const rough = curves.flatMap((curve) => [0, 0.25, 0.5, 0.75, 1].map((t) => curvePoint(curve, t)));
  const extent = Math.max(
    rough.reduce((m, p) => Math.max(m, p[0]), -Infinity) - rough.reduce((m, p) => Math.min(m, p[0]), Infinity),
    rough.reduce((m, p) => Math.max(m, p[1]), -Infinity) - rough.reduce((m, p) => Math.min(m, p[1]), Infinity),
    100 * SAME_LINE_MM,
  );
  const cell = Math.max(extent / 96, 4 * SAME_LINE_MM);
  const flats = curves.map((curve) => flatten(curve, cell));
  const places = new Places();
  const following: number[] = [];
  for (const outline of outlines.flat()) {
    const first = following.length;
    outline.forEach((_, k) => following.push(first + ((k + 1) % outline.length)));
  }
  const pieces = settledPieces(flats, splitsOf(flats, following, new ChordGrid(flats, cell), places), places, cell);

  let next = 0;
  const painted = shapes.map((shape, k) => fills(outlines[k].map((outline) => outline.flatMap(() => flats[next++].points)), shape.fillRule));
  const onTop = (x: number, y: number): number => {
    for (let k = shapes.length - 1; k >= 0; k--) if (painted[k](x, y)) return k;
    return -1;
  };

  // Walk 2k runs along piece k, walk 2k + 1 back along it; a walk's region is on its left.
  const along = (walk: number) => (s: number) => piecePoint(pieces[walk >> 1], walk & 1 ? 1 - s : s);
  const startOf = (walk: number) => (walk & 1 ? pieces[walk >> 1].end : pieces[walk >> 1].start);
  const leaving = new Map<number, number[]>();
  for (let walk = 0; walk < 2 * pieces.length; walk++) {
    const held = leaving.get(startOf(walk));
    if (held) held.push(walk);
    else leaving.set(startOf(walk), [walk]);
  }
  const turn: number[] = [];
  const heading: number[] = [];
  for (const walks of leaving.values()) {
    for (const walk of walks) {
      // By the same chords the pieces were found not to cross by: the curves themselves can lie the other way round within a chord's sag.
      const { points } = pieces[walk >> 1];
      const [here, there] = walk & 1 ? [points[points.length - 1], points[points.length - 2]] : points;
      heading[walk] = Math.atan2(there[1] - here[1], there[0] - here[0]);
    }
    walks.sort((one, two) => heading[one] - heading[two]);
    walks.forEach((walk, k) => (turn[walk] = k));
  }

  const lookout = new ChordGrid(pieces, cell);
  const cycleOf: number[] = new Array(2 * pieces.length).fill(-1);
  const shown: number[] = [];
  for (let first = 0; first < cycleOf.length; first++) {
    if (cycleOf[first] >= 0) continue;
    const cycle: number[] = [];
    for (let walk = first; cycleOf[walk] < 0; ) {
      cycleOf[walk] = shown.length;
      cycle.push(walk);
      const back = walk ^ 1;
      const around = leaving.get(startOf(back))!;
      walk = around[(turn[back] + around.length - 1) % around.length];
    }
    shown.push(topInside(cycle));
  }

  /** The shape on top just left of a cycle: asked halfway to whatever stands opposite its clearest edge. */
  function topInside(cycle: number[]): number {
    const longest = [...cycle].sort((one, two) => pieces[two >> 1].length - pieces[one >> 1].length).slice(0, 3);
    let clear = -1;
    let place: Point = [0, 0];
    for (const walk of longest) {
      const point = along(walk);
      const middle = point(OFF_MIDDLE);
      const ahead = minus(point(OFF_MIDDLE + 0.001), point(OFF_MIDDLE - 0.001));
      const size = Math.hypot(ahead[0], ahead[1]) || 1;
      const left: Point = [-ahead[1] / size, ahead[0] / size];
      const hit = lookout.firstAlong(middle, left, 4 * CHORD_SAG_MM, extent);
      if (hit <= clear) continue;
      clear = hit;
      place = [middle[0] + (left[0] * hit) / 2, middle[1] + (left[1] * hit) / 2];
    }
    return onTop(place[0], place[1]);
  }

  const colorOf = (walk: number): string | undefined => shapes[shown[cycleOf[walk]]]?.color;
  const colors = [...new Set(shown.filter((k) => k >= 0).sort((a, b) => a - b).map((k) => shapes[k].color))];
  for (const color of colors) {
    const edge = (walk: number) => colorOf(walk) === color && colorOf(walk ^ 1) !== color;
    const walked = new Set<number>();
    const walks: number[][] = [];
    const loops: { points: Point[]; area: number; entries: OutlineEntry[] }[] = [];
    for (let first = 0; first < 2 * pieces.length; first++) {
      if (!edge(first) || walked.has(first)) continue;
      const loop: number[] = [];
      for (let walk = first; !walked.has(walk); ) {
        walked.add(walk);
        loop.push(walk);
        const back = walk ^ 1;
        const around = leaving.get(startOf(back))!;
        let k = turn[back];
        do k = (k + around.length - 1) % around.length;
        while (!edge(around[k]));
        walk = around[k];
      }
      const kept = withoutSpecks(loop);
      if (kept.length) walks.push(kept);
    }
    const visits = new Map<number, number>();
    for (const walk of walks.flat()) visits.set(startOf(walk), (visits.get(startOf(walk)) ?? 0) + 1);
    for (const loop of walks) {
      const outline = outlineOf(loop, (place) => visits.get(place)! > 1);
      if (outline) loops.push(outline);
    }
    const holds = loops.map((loop) => fills([loop.points], "evenodd"));
    const contours = loops.map((loop, k): Contour => {
      const [x, y] = mix(loop.points[0], loop.points[1], 0.5);
      return { entries: loop.entries, depth: holds.filter((held, other) => other !== k && held(x, y)).length, solid: loop.area > 0 };
    });
    if (contours.some((contour) => contour.solid)) regions.set(color, contours);
  }
  return regions;

  /** Whether what a run of walks goes round is too thin to lay. */
  function isSeam(loop: number[]): boolean {
    const points = loop.flatMap((walk) => {
      const { points: along } = pieces[walk >> 1];
      return walk & 1 ? along.slice(1).reverse() : along.slice(0, -1);
    });
    return 2 * Math.abs(polygonArea(points)) < SEAM_MM * loop.reduce((sum, walk) => sum + pieces[walk >> 1].length, 0);
  }

  /** A loop without the seams hanging on it, where it comes back to a place it has been: nothing, if it is all seam. */
  function withoutSpecks(loop: number[]): number[] {
    for (let i = 0; i < loop.length; i++) {
      for (let j = i + 1; j < loop.length; j++) {
        if (startOf(loop[j]) !== startOf(loop[i])) continue;
        const [inner, outer] = [loop.slice(i, j), [...loop.slice(0, i), ...loop.slice(j)]];
        if (isSeam(inner)) return withoutSpecks(outer);
        if (isSeam(outer)) return withoutSpecks(inner);
      }
    }
    return isSeam(loop) ? [] : loop;
  }

  function outlineOf(loop: number[], isShared: (place: number) => boolean) {
    const edges: Edge[] = [];
    const follows = (one: Edge, two: Edge) =>
      one !== two && !one.meets && one.source >= 0 && one.source === two.source && one.to === two.from && one.to - one.from > 0 === two.to - two.from > 0;
    for (const walk of loop) {
      const piece = pieces[walk >> 1];
      const ends = walk & 1 ? { from: piece.to, to: piece.from, start: piece.end, end: piece.start } : piece;
      const meets = isShared(ends.end);
      const part = {
        curve: piece.curve,
        source: piece.source,
        from: ends.from,
        to: ends.to,
        start: places.position(ends.start),
        end: places.position(ends.end),
        length: piece.length,
        meets,
      };
      const last = edges[edges.length - 1];
      if (last && follows(last, part)) Object.assign(last, { to: part.to, end: part.end, length: last.length + part.length, meets });
      else edges.push(part);
    }
    if (edges.length > 2 && follows(edges[edges.length - 1], edges[0])) {
      const last = edges.pop()!;
      Object.assign(edges[0], { from: last.from, start: last.start, length: last.length + edges[0].length });
    }
    const drawn = straightened(standingClear(withoutTips(edges)));
    const points = drawn.flatMap((part) => {
      const steps = part.curve.kind === "line" ? 1 : 24;
      return Array.from({ length: steps }, (_, k) => edgePoint(part, k / steps));
    });
    const area = polygonArea(points);
    const round = drawn.reduce((sum, part) => sum + part.length, 0);
    if (points.length < 3 || 2 * Math.abs(area) < SEAM_MM * round) return undefined;
    return { points, area, entries: drawn.flatMap(edgeEntries) };
  }
}
