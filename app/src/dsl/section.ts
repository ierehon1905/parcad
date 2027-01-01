import { type HullPart } from "./frames";
import { Line2d, inset } from "./geometry2d";
import { Shape } from "./shape";
import { type WallSpec, wallSpec } from "./sweeps";
import { type V3 } from "./text-layout";

/** A point in a revolved section: `[radius, z]`, with radius measured off +Z. */
export type SectionPoint = [number, number];

/**
 * One entry of a section, the outline `extrude`, `revolve`, `loft` and `sweep`
 * take: a list, anticlockwise, closing itself (never repeat the first corner).
 *
 * - One boundary that does not cross itself; a hole is a second shape cut out.
 * - Two corners in a row are a straight edge; between two corners at most one
 *   entry draws the stretch (after the last, the stretch back to the first).
 * - Arcs are exact circles and curves exact B-splines: never approximate a
 *   curve with short lines.
 *
 * @example
 *     // 60 × 30 plate, 4 mm corners: four rounded corners and nothing else
 *     const plate = [{ at: [-30, -15], round: 4 }, { at: [30, -15], round: 4 }, { at: [30, 15], round: 4 }, { at: [-30, 15], round: 4 }];
 *     // slot 24 long, 8 wide: straight sides end at x = ±8, each half circle
 *     // passes through its tip at x = ±12 (the chord's midpoint moved out by the radius)
 *     const slot = [[-8, -4], [8, -4], { through: [12, 0] }, [8, 4], [-8, 4], { through: [-12, 0] }];
 *     return extrude(plate, 3).cut(extrude(slot, 5));
 *
 * @remarks
 * Faces from arcs are cylinders, cones, tori and spheres. A
 * self-touching outline, an arc radius too small for its corners and a round
 * too big for its edges are refused with the numbers that would fit.
 */
export type SectionEntry =
  /** A corner, `[x, y]` (`[radius, z]` in a revolve). */
  | [number, number]
  /**
   * A corner rounded by a tangent arc of radius `round`, between two straight
   * edges. `at` is the sharp corner where the edges would meet, not where the
   * arc starts; the round trims both edges. A 40 × 20 plate with 5 mm corners
   * is exactly four entries, `{ at: [±20, ±10], round: 5 }`, anticlockwise,
   * with no plain corners.
   */
  | { at: [number, number]; round: number }
  /** A circular arc through this point, which lies on it. A full circle is two arcs between two corners. */
  | { through: [number, number] }
  /** The shorter arc of this radius, at least half the chord. Positive bulges out of the section, negative bends in. */
  | { radius: number }
  /**
   * A smooth curve through the points; `start` and `end` are its end
   * directions. `[{ spline: points }]` alone is one closed smooth curve.
   *
   * @remarks
   * A cubic parameterised by chord length, with no curvature at its ends
   * unless `start` and `end` are given.
   */
  | { spline: [number, number][]; start?: [number, number]; end?: [number, number] }
  /** Bézier control points: one is quadratic, two cubic. The curve does not pass through them. */
  | { bezier: [number, number][] }
  /**
   * A clamped B-spline with the corners as its end poles: how a STEP export's
   * poles copy in. `knots`, if given, is the full vector.
   *
   * @remarks
   * Uniform without `knots`. The full vector has poles (counting both
   * corners) + degree + 1 values, the first and last each repeated
   * degree + 1 times.
   */
  | { bspline: [number, number][]; degree?: number; knots?: number[] }
  /**
   * A smooth curve within `tolerance` mm (0.01 to 0.1) of every sampled
   * point: the entry for points that are data. The measured worst distance
   * is reported as `deviation_mm`. Alone, it is one closed smooth loop.
   *
   * @remarks
   * `spline` overshoots between dense points and `bspline` reads them as
   * control points and misses them by up to a millimetre without saying so.
   * The fit uses the fewest poles that hold the tolerance; a closed one is C2
   * where its list starts, like everywhere else. A tolerance that cannot hold,
   * or a fitted curve that crosses itself, is refused naming the tolerance
   * that would hold or the points to thin.
   */
  | { fit: [number, number][]; tolerance: number }
  /** A curve given by a formula, with its own ends: see `CurveEntry`. */
  | CurveEntry
  /** An outline stepped inward; write it as `inset(outline, by)`. */
  | { inset: SectionEntry[]; by: number }
  /** An outline stepped outward; write it as `outset(outline, by)`. */
  | { outset: SectionEntry[]; by: number };

/**
 * A section entry drawn from a formula, `curve(t)` for `t` from `from` to
 * `to`: an involute, a cam law, a spiral.
 *
 * - Its ends are `curve(from)` and `curve(to)`; it needs no corners round
 *   it, and a corner beside it is joined to that end by a straight edge.
 * - The drawn curve is within `tolerance` mm (0.001 is usual) of the function
 *   everywhere. The part reports that bound as `curve_bound_mm`;
 *   `curve_bound` is `certified` when `derivative` and `fourth` are given,
 *   else `estimated`. `deviation_mm` is a check at points, not a bound.
 * - `curve` must be smooth on the range: a cusp is two entries meeting at a
 *   corner.
 *
 * @example
 *     // a quarter circle of radius 10, certified: its fourth derivative has length 10
 *     const arc = { curve: (t) => [10 * Math.cos(t), 10 * Math.sin(t)], derivative: (t) => [-10 * Math.sin(t), 10 * Math.cos(t)], fourth: (a, b) => 10, from: 0, to: Math.PI / 2, tolerance: 0.001 };
 *     return extrude([[0, 0], arc], 5);
 *
 * @remarks
 * The kernel cannot run JavaScript, so the script evaluates the function and
 * draws it as a cubic matching its position and direction at points placed
 * where it bends, adding points until the whole curve is within the
 * tolerance. Estimated: directions come from finite differences and the error
 * is read between the points, so a feature narrower than those samples can
 * hide. Certified: each piece is within `√2 · m · h⁴ / 384` of the function
 * (the cubic Hermite remainder, `h` the piece's length in `t`), as good as the
 * `m` given. `spurGearOutline` draws its flanks this way.
 */
export type CurveEntry = {
  curve: (t: number) => [number, number];
  /** Where `t` starts; `from > to` draws the curve backwards. */
  from: number;
  to: number;
  /** The most the drawn curve may be from the function anywhere, in mm. */
  tolerance: number;
  /** The exact derivative of `curve`, `(t) => [dx, dy]`; checked against `curve`, and refused when it disagrees. */
  derivative?: (t: number) => [number, number];
  /** `(a, b) => m`: at least the length of the fourth derivative anywhere in `[a, b]`; checked against the error the script sees. */
  fourth?: (a: number, b: number) => number;
};

const SECTION_KEYS = ["at", "round", "through", "radius", "spline", "start", "end", "bezier", "bspline", "degree", "knots", "fit", "tolerance", "inset", "outset", "by", "curve", "from", "to", "derivative", "fourth"];

function isPair(value: unknown): value is [number, number] {
  return Array.isArray(value) && value.length === 2 && value.every((n) => typeof n === "number" && Number.isFinite(n));
}

/** The highest curve degree the kernel builds: OCCT's `Geom_BSplineCurve::MaxDegree`. */
const MAX_DEGREE = 25;

/** A section that is one closed curve with no corner: `[{ spline }]` or `[{ fit, tolerance }]`. */
function lone(profile: SectionEntry[]): boolean {
  return profile.length === 1 && !Array.isArray(profile[0]) && ("spline" in (profile[0] as object) || "fit" in (profile[0] as object));
}

function isCurveEntry(entry: unknown): entry is CurveEntry {
  return !!entry && typeof entry === "object" && !Array.isArray(entry) && "curve" in entry;
}

/** A value as a message shows it, NaN and Infinity included. */
function shown(value: unknown): string {
  return JSON.stringify(value, (_, v) => (typeof v === "number" && !Number.isFinite(v) ? String(v) : v)) ?? String(value);
}

/** Most pieces one `{ curve }` may be drawn in before it is refused. */
const MAX_CURVE_PIECES = 4096;

type P2 = [number, number];

/**
 * A `{ curve }` entry drawn as a C1 cubic B-spline: cubic Hermite pieces on
 * the function's own points and directions, halved until every piece is
 * within the tolerance — by the Hermite remainder when the entry certifies
 * itself, by the error seen between the points when it does not. What comes
 * back is the curve's two ends and the `bspline` entry between them, carrying
 * the bound and points of the function for the kernel to measure against.
 */
function drawCurve(entry: CurveEntry, label: string): { start: P2; end: P2; drawn: Record<string, unknown> } {
  const { curve, from, to, tolerance, derivative, fourth } = entry;
  if (typeof curve !== "function") {
    throw new Error(`${label}: curve is a function of t returning [x, y], e.g. { curve: (t) => [10 * Math.cos(t), 10 * Math.sin(t)], from: 0, to: Math.PI, tolerance: 0.001 }`);
  }
  if (!(typeof from === "number" && Number.isFinite(from) && typeof to === "number" && Number.isFinite(to)) || from === to) {
    throw new Error(`${label}: a curve runs over t from \`from\` to \`to\`, two different finite numbers; got from ${JSON.stringify(from)}, to ${JSON.stringify(to)}`);
  }
  if (!(typeof tolerance === "number" && tolerance >= 1e-6 && Number.isFinite(tolerance))) {
    throw new Error(`${label}: a curve's tolerance is the most the drawn curve may be from the function anywhere, in mm, at least 0.000001 (the kernel's own precision); usually 0.001. Got ${JSON.stringify(tolerance)}`);
  }
  for (const [key, value] of [["derivative", derivative], ["fourth", fourth]] as const) {
    if (value !== undefined && typeof value !== "function") {
      throw new Error(`${label}: ${key} is a function — derivative: (t) => [dx, dy], fourth: (a, b) => bound — or left out`);
    }
  }
  if (fourth && !derivative) {
    throw new Error(`${label}: fourth certifies a curve only beside its exact derivative; give derivative: (t) => [dx, dy] too, or drop fourth for an estimated bound`);
  }
  const certified = fourth !== undefined;
  const sign = to > from ? 1 : -1;
  const length = Math.abs(to - from);
  const tAt = (s: number) => (s >= length ? to : from + sign * s);
  const point = (s: number): P2 => {
    const t = tAt(s);
    const p = curve(t);
    if (!isPair(p)) {
      throw new Error(`${label}: curve(${t}) returned ${shown(p)}; it must return [x, y], two finite numbers, for every t from ${from} to ${to}`);
    }
    return [p[0], p[1]];
  };
  // Second-order differences that never step outside [from, to], where the
  // function may not be defined.
  const delta = 1e-6 * length;
  const differenced = (s: number): P2 => {
    const start = s - delta < 0 ? s : s + delta > length ? s - 2 * delta : s - delta;
    const weights = s - delta < 0 ? [-3, 4, -1] : s + delta > length ? [1, -4, 3] : [-1, 0, 1];
    const samples = [0, 1, 2].map((k) => point(start + k * delta));
    const along = (axis: 0 | 1) => weights.reduce((sum, w, k) => sum + w * samples[k][axis], 0) / (2 * delta);
    return [along(0), along(1)];
  };
  const slope = (s: number): P2 => {
    if (!derivative) return differenced(s);
    const t = tAt(s);
    const d = derivative(t);
    if (!isPair(d)) {
      throw new Error(`${label}: derivative(${t}) returned ${shown(d)}; it must return [dx, dy], two finite numbers`);
    }
    return [sign * d[0], sign * d[1]];
  };
  if (derivative) {
    for (const f of [0.1, 0.37, 0.5, 0.71, 0.9]) {
      const s = f * length;
      const given = slope(s);
      const seen = differenced(s);
      const scale = Math.hypot(...point(s));
      const allowed = 1e-6 * (1 + Math.hypot(...seen)) + (1e-14 * scale) / delta;
      if (Math.hypot(given[0] - seen[0], given[1] - seen[1]) > allowed) {
        throw new Error(
          `${label}: derivative(${tAt(s)}) is [${given.map((v) => sign * v).join(", ")}], but the curve itself changes at [${seen.map((v) => sign * v).join(", ")}] there. derivative must be the exact derivative of curve with respect to t`,
        );
      }
    }
  }

  const nodes = new Map<number, { p: P2; d: P2 }>();
  const node = (s: number) => {
    let n = nodes.get(s);
    if (!n) {
      n = { p: point(s), d: slope(s) };
      nodes.set(s, n);
    }
    return n;
  };
  type Piece = { s0: number; s1: number; poles: [P2, P2, P2, P2]; bound: number; check: P2[] };
  const pieces: Piece[] = [];
  const initial = certified ? 1 : 8;
  const stack: [number, number][] = [];
  for (let i = initial - 1; i >= 0; i--) {
    stack.push([(length * i) / initial, i + 1 === initial ? length : (length * (i + 1)) / initial]);
  }
  const hermite = (q: [P2, P2, P2, P2], u: number): P2 => {
    const v = 1 - u;
    const w = [v * v * v, 3 * v * v * u, 3 * v * u * u, u * u * u];
    return [
      w[0] * q[0][0] + w[1] * q[1][0] + w[2] * q[2][0] + w[3] * q[3][0],
      w[0] * q[0][1] + w[1] * q[1][1] + w[2] * q[2][1] + w[3] * q[3][1],
    ];
  };
  const probes = certified ? [0.25, 0.5, 0.75] : [0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875];
  while (stack.length > 0) {
    const [s0, s1] = stack.pop()!;
    const h = s1 - s0;
    const a = node(s0);
    const b = node(s1);
    const poles: [P2, P2, P2, P2] = [
      a.p,
      [a.p[0] + (h / 3) * a.d[0], a.p[1] + (h / 3) * a.d[1]],
      [b.p[0] - (h / 3) * b.d[0], b.p[1] - (h / 3) * b.d[1]],
      b.p,
    ];
    let seen = 0;
    let seenAt = s0;
    const check: P2[] = [];
    for (const u of probes) {
      const truth = point(s0 + u * h);
      const drawn = hermite(poles, u);
      const error = Math.hypot(truth[0] - drawn[0], truth[1] - drawn[1]);
      if (error > seen) {
        seen = error;
        seenAt = s0 + u * h;
      }
      if (u === 0.25 || u === 0.5 || u === 0.75) check.push(truth);
    }
    let bound = seen;
    if (fourth) {
      const [ta, tb] = [tAt(s0), tAt(s1)].sort((x, y) => x - y);
      const m = fourth(ta, tb);
      if (!(typeof m === "number" && Number.isFinite(m) && m >= 0)) {
        throw new Error(`${label}: fourth(${ta}, ${tb}) returned ${JSON.stringify(m)}; it must return a finite number, at least 0`);
      }
      bound = (Math.SQRT2 * m * h ** 4) / 384;
      if (seen > bound * (1 + 1e-6) + 1e-12) {
        throw new Error(
          `${label}: the drawn curve is ${seen.toExponential(3)} mm from the function at t = ${tAt(seenAt)}, more than the ${bound.toExponential(3)} mm that fourth(${ta}, ${tb}) = ${m} allows. fourth must be at least the length of the fourth derivative everywhere on [a, b], and derivative the exact derivative; one of them is not`,
        );
      }
    }
    if (bound <= tolerance) {
      pieces.push({ s0, s1, poles, bound, check });
      continue;
    }
    if (pieces.length + stack.length + 2 > MAX_CURVE_PIECES || h < 1e-12 * length) {
      throw new Error(
        `${label}: the curve cannot be held within ${tolerance} mm in ${MAX_CURVE_PIECES} pieces — the piece at t = ${tAt(s0)} to ${tAt(s1)} is still ${bound.toExponential(3)} mm off. Raise the tolerance, or split the range where the curve turns sharply: a cusp or corner inside it is two curve entries meeting at a corner [x, y]`,
      );
    }
    const mid = s0 + h / 2;
    stack.push([mid, s1], [s0, mid]);
  }

  const poles: P2[] = [pieces[0].poles[0], pieces[0].poles[1]];
  const knots = [0, 0, 0, 0];
  for (let k = 0; k + 1 < pieces.length; k++) {
    poles.push(pieces[k].poles[2], pieces[k + 1].poles[1]);
    knots.push(pieces[k].s1, pieces[k].s1);
  }
  const last = pieces[pieces.length - 1];
  poles.push(last.poles[2], last.poles[3]);
  knots.push(length, length, length, length);
  // Room for rounding in the poles, which the remainder does not cover.
  const within = Math.max(...pieces.map((p) => p.bound)) + (certified ? 1e-9 : 0);
  return {
    start: poles[0],
    end: poles[poles.length - 1],
    drawn: {
      bspline: poles.slice(1, -1),
      degree: 3,
      knots,
      within,
      certified,
      check: pieces.flatMap((p) => p.check),
    },
  };
}

/**
 * A section with every `{ curve }` drawn: its two ends become corners, merged
 * with a corner beside it that is the same point, and the curve the
 * `bspline` between them.
 */
function drawCurves(profile: SectionEntry[], what: string, open = false): SectionEntry[] {
  if (!profile.some(isCurveEntry)) return profile;
  const same = (a: P2, b: P2) => Math.hypot(a[0] - b[0], a[1] - b[1]) <= 1e-9 * Math.max(1, Math.hypot(a[0], a[1]));
  const out: SectionEntry[] = [];
  const corner = (p: P2) => {
    const previous = out[out.length - 1];
    if (!(Array.isArray(previous) && same(previous, p))) out.push(p);
  };
  for (const [i, entry] of profile.entries()) {
    if (isCurveEntry(entry)) {
      const { start, end, drawn } = drawCurve(entry, `${what} entry ${i}`);
      corner(start);
      out.push(drawn as unknown as SectionEntry);
      corner(end);
    } else if (Array.isArray(entry)) {
      corner(entry);
    } else {
      out.push(entry);
    }
  }
  const first = out[0];
  const closing = out[out.length - 1];
  if (!open && out.length > 1 && Array.isArray(first) && Array.isArray(closing) && same(first, closing)) out.pop();
  return out;
}

/**
 * Check a section's shape — the kinds of entry and their numbers — so a typo
 * reads as one here. The geometry (arcs that fit, curves that do not cross)
 * is the core's to judge, because a graph can arrive from anywhere.
 */
function checkSection(profile: SectionEntry[], what: string, example: string, open = false): SectionEntry[] {
  if (!Array.isArray(profile)) {
    throw new Error(`${what} must be a list of section entries, e.g. ${example}`);
  }
  for (const [step, way] of [["inset", "inward"], ["outset", "outward"]] as const) {
    const at = profile.findIndex((entry) => entry && typeof entry === "object" && !Array.isArray(entry) && step in entry);
    if (at < 0) continue;
    if (open) throw new Error(`${what} is open, and an ${step} is a closed outline; give the curve's own entries`);
    if (profile.length !== 1) {
      throw new Error(`${what} entry ${at} is an ${step}, which is a whole section: write ${step}(outline, d) alone, with the corners and curves inside it`);
    }
    const e = profile[0] as unknown as Record<typeof step, SectionEntry[]> & { by: number };
    if (!(typeof e.by === "number" && Number.isFinite(e.by) && e.by > 0)) {
      throw new Error(`${what}: an ${step} steps ${way} by a distance in mm, more than 0; got ${JSON.stringify(e.by)}`);
    }
    const drawn = checkSection(e[step], `${what}'s ${step} outline`, example);
    return step === "inset" ? [{ inset: drawn, by: e.by }] : [{ outset: drawn, by: e.by }];
  }
  let corners = 0;
  let curves = 0;
  for (const [i, entry] of profile.entries()) {
    if (Array.isArray(entry)) {
      if (!isPair(entry)) {
        throw new Error(`${what} entry ${i} must be a corner [x, y] of two finite numbers; got ${JSON.stringify(entry)}`);
      }
      corners++;
      continue;
    }
    if (!entry || typeof entry !== "object") {
      throw new Error(`${what} entry ${i} is ${JSON.stringify(entry)}; an entry is a corner [x, y] or an object such as { through: [x, y] }`);
    }
    const unknown = Object.keys(entry).find((k) => !SECTION_KEYS.includes(k));
    if (unknown === "within" || unknown === "certified" || unknown === "check") {
      throw new Error(
        `${what} entry ${i}: ${unknown} is what a { curve: (t) => [x, y], from, to, tolerance } entry writes about the curve it draws, from the function itself; a script cannot state it. Give the function as a curve entry instead`,
      );
    }
    if (unknown !== undefined) {
      throw new Error(
        `${what} entry ${i} has an unknown key "${unknown}"; a section entry is [x, y], { at, round }, { through }, { radius }, { spline }, { bezier }, { bspline }, { fit, tolerance } or { curve, from, to, tolerance }`,
      );
    }
    const e = entry as Record<string, unknown>;
    if ("curve" in e) {
      const stray = Object.keys(e).find((k) => !["curve", "from", "to", "tolerance", "derivative", "fourth"].includes(k));
      if (stray !== undefined) {
        throw new Error(`${what} entry ${i}: ${stray} does not belong to a curve, which is { curve, from, to, tolerance, derivative?, fourth? }`);
      }
      curves++;
    } else if ("from" in e || "to" in e || "derivative" in e || "fourth" in e) {
      throw new Error(`${what} entry ${i}: from, to, derivative and fourth belong to a { curve: (t) => [x, y] } entry only`);
    } else if ("at" in e || "round" in e) {
      if (!isPair(e.at) || !(typeof e.round === "number" && e.round > 0)) {
        throw new Error(`${what} entry ${i}: a rounded corner is { at: [x, y], round: r } with r > 0`);
      }
      corners++;
    } else if ("through" in e) {
      if (!isPair(e.through)) throw new Error(`${what} entry ${i}: an arc is { through: [x, y] }, the point it passes through`);
    } else if ("radius" in e) {
      if (!(typeof e.radius === "number" && Number.isFinite(e.radius) && e.radius !== 0)) {
        throw new Error(`${what} entry ${i}: an arc is { radius: r } with r non-zero — positive bulges out, negative bends in`);
      }
    } else {
      const key = ["spline", "bezier", "bspline", "fit"].find((k) => k in e);
      if (!key) throw new Error(`${what} entry ${i} names no kind of entry; give through, radius, spline, bezier, bspline or fit`);
      const points = e[key];
      if (!Array.isArray(points) || !points.every(isPair)) {
        throw new Error(`${what} entry ${i}: ${key} takes a list of [x, y] points`);
      }
      if (points.length === 0 && !lone(profile)) {
        throw new Error(`${what} entry ${i}: a ${key} needs at least one point between the corners; with none it is a straight edge, so drop the entry`);
      }
      for (const tangent of ["start", "end"]) {
        if (tangent in e && (key !== "spline" || !isPair(e[tangent]))) {
          throw new Error(`${what} entry ${i}: ${tangent} is a direction [dx, dy] and belongs to a spline only`);
        }
        if (tangent in e && (e[tangent] as number[]).every((c) => c === 0)) {
          throw new Error(`${what} entry ${i}: a spline's ${tangent} direction must be a non-zero vector`);
        }
      }
      if ("knots" in e && (key !== "bspline" || !Array.isArray(e.knots) || !e.knots.every((k) => typeof k === "number" && Number.isFinite(k)))) {
        throw new Error(`${what} entry ${i}: knots is the full knot vector, a list of numbers, and belongs to a bspline only`);
      }
      if ("degree" in e && (key !== "bspline" || !Number.isInteger(e.degree) || (e.degree as number) < 1 || (e.degree as number) > MAX_DEGREE)) {
        throw new Error(`${what} entry ${i}: degree is a whole number from 1 to ${MAX_DEGREE}, usually 3, and belongs to a bspline only`);
      }
      const degree = key === "bezier" ? points.length + 1 : key === "bspline" ? ((e.degree as number | undefined) ?? 3) : 0;
      if (key === "bezier" && degree > MAX_DEGREE) {
        throw new Error(`${what} entry ${i}: a bezier of ${points.length} control points is degree ${degree}, past the ${MAX_DEGREE} the kernel builds; split it at a corner`);
      }
      if (key === "bspline" && points.length + 2 < degree + 1) {
        throw new Error(
          `${what} entry ${i}: a degree ${degree} bspline needs at least ${degree + 1} control points counting the two corners; got ${points.length + 2}. Lower the degree or add control points`,
        );
      }
      if (key === "fit" && !(typeof e.tolerance === "number" && Number.isFinite(e.tolerance) && e.tolerance > 0)) {
        throw new Error(`${what} entry ${i}: a fit is { fit: points, tolerance: t } with t the most the curve may be from any point, in mm, more than 0 — usually 0.01 to 0.1`);
      }
      if ("tolerance" in e && key !== "fit") {
        throw new Error(`${what} entry ${i}: tolerance belongs to a fit only`);
      }
    }
  }
  if (open) {
    if (curves === 0 && corners < 2 && !lone(profile)) {
      throw new Error(`${what} needs at least 2 corners, from one end of the curve to the other, e.g. ${example}`);
    }
    return drawCurves(profile, what, true);
  }
  if (curves === 0 && (corners === profile.length ? corners < 3 : corners === 0 && !lone(profile))) {
    throw new Error(
      corners === profile.length
        ? `${what} needs at least 3 corners, or corners with an arc or curve between them, e.g. ${example}`
        : `${what} has no corners; put arcs and curves between [x, y] corners, or give one { spline: points } or { fit: points, tolerance } alone for a closed smooth curve`,
    );
  }
  return drawCurves(profile, what);
}

/**
 * A closed section in the (radius, z) half-plane, revolved a full turn about Z:
 * a turned part, drawn as the shape a lathe tool leaves. The section is a list
 * of `SectionEntry`; a radiused shoulder is `{ at: [r, z], round: 1 }`.
 *
 * - Radius >= 0 everywhere on the boundary, control points included.
 * - A stepped (re-entrant) section is fine; a self-crossing one is not.
 * - `wall: t` hollows it to a turned wall `t` thick, open at both ends: a
 *   bell. `wall: { thickness, bottom: "closed" }` keeps a floor, `top:
 *   "closed"` a lid. An end that opens is a straight edge from the axis.
 *
 * @example revolve([[0, 0], [10, 0], [10, 4], { at: [6, 4], round: 1 }, [6, 12], [0, 12]])
 * @example revolve([[0, 0], [10, 0], [10, 20], [0, 20]], { wall: { thickness: 1, bottom: "closed" } })  // a cup
 *
 * @remarks
 * What a cone, countersink, stepped shaft, domed cap, O-ring gland or V-groove
 * ring is made of. The core enforces the rules, because a graph can arrive
 * from anywhere; a section crossing the axis would sweep through itself.
 *
 * A turned wall is the section minus `revolve(inset(cavity, t))`, where
 * `cavity` is the section with its axis edge moved to radius `-t`, so the
 * inset lands on the axis instead of leaving a rod there, and each open end
 * moved `2t` out, so the inset's floor or lid falls outside the part. A
 * revolved inset is the exact offset of the revolved section, because a
 * surface of revolution's normal lies in its own meridian plane; nothing
 * here approximates.
 */
export function revolve(profile: SectionEntry[], options: { wall?: WallSpec } = {}): Shape {
  const drawn = checkSection(profile, "a revolve section", "revolve([[0, -5], [4, -5], [0, 5]])");
  if (drawn.some((entry) => Array.isArray(entry) && entry[0] < 0)) {
    throw new Error("revolve section radii must be >= 0; mirror the section onto +radius");
  }
  const corners = profile.every((e) => isPair(e)) ? (profile as [number, number][]) : undefined;
  const rims: HullPart[] | undefined = corners?.map(([r, z]) =>
    r > 0 ? { arc: { centre: [0, 0, z] as V3, u: [r, 0, 0] as V3, v: [0, r, 0] as V3, from: 0, sweep: 2 * Math.PI } } : { points: [[0, 0, z] as V3] },
  );
  const turned = Shape.withFaces(new Shape(() => ({ op: "revolve", profile: drawn }), []), "revolve", [], rims);
  if (!options || typeof options !== "object") {
    throw new Error(`revolve's options are { wall }; got ${JSON.stringify(options)}`);
  }
  const extra = Object.keys(options).filter((key) => key !== "wall");
  if (extra.length > 0) {
    throw new Error(`revolve's options are { wall }; ${extra.join(", ")} is not one of them`);
  }
  const wall = wallSpec(options.wall, "a turned wall");
  if (!wall) return turned;
  // The cavity is an inset of the outline, so the outside, and its size, are the turned outline's.
  return Shape.withFaces(turned.cut(revolve(inset(turnedCavity(drawn, wall), wall.thickness))), "revolve", [], rims);
}

/**
 * The section a turned wall's cavity is the inset of: `drawn` with its axis
 * edge moved to radius `-t`, so the inset's axis edge lands on the axis, and
 * each open end moved `2t` out along its normal, so the inset's floor or lid
 * lies outside the part and the end comes out open. A closed end that is a
 * curve gets a `t` stub along its end, for the moved axis edge to meet.
 */
function turnedCavity(drawn: SectionEntry[], wall: { thickness: number; bottom: boolean; top: boolean }): SectionEntry[] {
  const t = wall.thickness;
  const n = drawn.length;
  const wrap = (i: number) => ((i % n) + n) % n;
  const cornerAt = (i: number): P2 | undefined => {
    const entry = drawn[wrap(i)];
    if (Array.isArray(entry)) return entry as P2;
    if (entry && typeof entry === "object" && "at" in entry) return (entry as { at: P2 }).at;
    return undefined;
  };
  const onAxis = (i: number) => {
    const p = cornerAt(i);
    return p !== undefined && Math.abs(p[0]) <= 1e-9;
  };
  const axis = [...Array(n).keys()].filter(onAxis);
  if (axis.length === 0) {
    throw new Error("a turned wall needs a section that reaches the axis, where its ends open; a section clear of the axis is a ring, and a hollowed ring is a sealed void");
  }
  if (axis.length === n) {
    throw new Error("a turned wall needs a section with corners off the axis");
  }
  const runs: number[][] = [];
  for (const i of axis) {
    if (onAxis(i - 1)) continue;
    const run = [i];
    while (onAxis(run[run.length - 1] + 1)) run.push(wrap(run[run.length - 1] + 1));
    runs.push(run);
  }
  if (runs.length > 1) {
    throw new Error(`a turned wall needs a section that touches the axis along one stretch; this one touches it ${runs.length} times`);
  }
  const run = runs[0];
  for (const i of run) {
    if (!Array.isArray(drawn[i])) {
      throw new Error(`a turned wall takes no round at the axis (entry ${i}); move that round off the axis`);
    }
  }
  if (run.length === 1) {
    if (wall.bottom || wall.top) {
      throw new Error(`the section meets the axis at a point, [0, ${cornerAt(run[0])![1]}], not along it, so it has no end face to open; a wall on it is { thickness: ${t}, bottom: "closed", top: "closed" }`);
    }
    return drawn;
  }

  const corners = [...Array(n).keys()].map(cornerAt).filter((p): p is P2 => p !== undefined);
  let twice = 0;
  corners.forEach((a, k) => {
    const b = corners[(k + 1) % corners.length];
    twice += a[0] * b[1] - b[0] * a[1];
  });
  // Outward is right of travel round an anticlockwise section, and Line2d
  // offsets to the left.
  const outward = (line: Line2d) => line.offset(twice > 0 ? -2 * t : 2 * t);
  const axisLine = new Line2d([-t, 0], [-t, 1]);

  const replaced = new Map<number, SectionEntry[]>();
  for (const i of run) replaced.set(i, [[-t, cornerAt(i)![1]]]);
  const first = run[0];
  const last = run[run.length - 1];
  const ends = [
    { at: first, step: -1 as const },
    { at: last, step: 1 as const },
  ].map((end) => ({ ...end, z: cornerAt(end.at)![1] }));
  const [lower, upper] = ends[0].z <= ends[1].z ? ends : [ends[1], ends[0]];
  for (const [end, open, name] of [
    [lower, wall.bottom, "bottom"],
    [upper, wall.top, "top"],
  ] as const) {
    const a = cornerAt(end.at)!;
    const c = cornerAt(end.at + end.step);
    if (c === undefined) {
      if (open) {
        throw new Error(`the section's ${name} end, from the axis at [0, ${a[1]}], is a curve, and only a straight end opens: draw it straight, or say ${name}: "closed"`);
      }
      const stub: P2 = [-t, a[1]];
      replaced.set(end.at, end.step < 0 ? [a, stub] : [stub, a]);
      continue;
    }
    // The end edge in the direction the section travels it, so that outward
    // is one side of it.
    const edge = end.step < 0 ? new Line2d(c, a) : new Line2d(a, c);
    if (!open) {
      replaced.set(end.at, [axisLine.meet(edge)]);
      continue;
    }
    const pushed = outward(edge);
    replaced.set(end.at, [axisLine.meet(pushed)]);
    const d = cornerAt(end.at + 2 * end.step);
    // The wall beyond the end's corner is straight, and meets the moved end
    // where its line does; or it is a curve, and a straight stub along its
    // tangent at the corner carries the wall out to the moved end.
    const along = d !== undefined ? new Line2d(c, d) : new Line2d(c, wallTangent(drawn[wrap(end.at + 2 * end.step)], c, end.step, name));
    let moved: P2;
    try {
      moved = pushed.meet(along);
    } catch {
      throw new Error(`the section's ${name} end runs straight through [${c.join(", ")}] into the wall; an end that opens needs a corner there`);
    }
    const entry = drawn[wrap(end.at + end.step)];
    const corner = Array.isArray(entry) ? moved : { ...(entry as { at: P2; round: number }), at: moved };
    replaced.set(wrap(end.at + end.step), d !== undefined ? [corner] : end.step < 0 ? [c, corner] : [corner, c]);
  }
  return drawn.flatMap((entry, i) => replaced.get(i) ?? [entry]);
}

/**
 * A point past `corner` along the curve's tangent there, away from the
 * curve, for the stub that carries a curved wall out to an open end: by a
 * spline's declared direction, or a bezier's or B-spline's nearest pole.
 * `step` says which end of the curve `corner` is: -1 its end, 1 its start.
 */
function wallTangent(curve: SectionEntry, corner: P2, step: -1 | 1, end: string): P2 {
  const fix = `an end that opens needs the wall to reach its corner straight, or as a spline with its direction there (start or end), a bezier or a bspline; give the curve before [${corner.join(", ")}] one of those, or put a straight stretch between them`;
  if (!curve || typeof curve !== "object" || Array.isArray(curve)) throw new Error(`the section's ${end} end: ${fix}`);
  const entry = curve as { spline?: P2[]; start?: P2; end?: P2; bezier?: P2[]; bspline?: P2[] };
  let toward: P2 | undefined;
  if (entry.spline) {
    // The curve's travel direction at the corner: arriving there at its end,
    // leaving it at its start.
    const given = step < 0 ? entry.end : entry.start;
    if (given) toward = step < 0 ? given : [-given[0], -given[1]];
  } else {
    const poles = entry.bezier ?? entry.bspline;
    if (poles && poles.length > 0) {
      const pole = step < 0 ? poles[poles.length - 1] : poles[0];
      toward = [corner[0] - pole[0], corner[1] - pole[1]];
    }
  }
  if (!toward || Math.hypot(toward[0], toward[1]) < 1e-9) throw new Error(`the section's ${end} end: ${fix}`);
  return [corner[0] + toward[0], corner[1] + toward[1]];
}


export { type P2, checkSection, isPair, shown };
