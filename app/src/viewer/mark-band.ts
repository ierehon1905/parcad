/**
 * A line as wide as asked, in millimetres, laid on the part: every place of the
 * surface within half that width of where the line runs. Being cut out of the
 * part's own triangles by distance alone, it turns over an edge or round a
 * rounding without a break, ends round, and never lies on itself where a
 * stroke doubles back.
 */

import { add, distance3, offSegment, scale, sub, type Point3, type Spot } from "./mark-geometry";
import { pointOf, transform, type SeenPart } from "./mark-view";

/** A straight step of a line. */
interface Step {
  from: Point3;
  to: Point3;
}

/** The surface is cut into sides no longer than this beside the line, so a round end is drawn round. */
const FINE_PX = 3;

/**
 * The band along `runs`, as wide as `widthPx` was where the middle of it was
 * drawn: one width for the whole line, however its surface leans. As triangles in
 * each body's own frame. A line that runs over a seam spreads onto both bodies, and only what was seen is drawn on:
 * the face two bodies meet in is within reach of a seam too.
 */
export function band(seen: SeenPart, runs: readonly (readonly Spot[])[], widthPx: number): Map<string, number[]> {
  const all = runs.flat();
  const mmPerPixel = all[Math.floor(all.length / 2)]?.mmPerPixel ?? 0;
  const reach = (widthPx / 2) * mmPerPixel;
  const fine = Math.min(reach, FINE_PX * mmPerPixel);
  const inScene = runs.flatMap((run) => {
    const points = run.map((spot) => moved(seen.body(spot.body).toScene, spot.point));
    return points.slice(1).map((to, i): Step => ({ from: points[i]!, to }));
  });
  const laid = new Map<string, number[]>();
  if (inScene.length === 0) return laid;
  const lines = new Map<string, Line>();
  for (const shown of seen.facing) {
    const { body, toScene } = shown.body;
    if (!lines.has(body)) lines.set(body, new Line(inScene.map(({ from, to }) => ({ from: movedBack(toScene, from), to: movedBack(toScene, to) }))));
    const corners = shown.corners.map(pointOf);
    const steps = lines.get(body)!.near(corners, reach);
    if (steps.length === 0) continue;
    const out = laid.get(body) ?? [];
    for (const piece of seen.visible(shown)) for (let i = 1; i < piece.length - 1; i++) cut(piece[0]!, piece[i]!, piece[i + 1]!, steps, reach, fine, out);
    if (out.length) laid.set(body, out);
  }
  return laid;
}

interface Box {
  low: Point3;
  high: Point3;
}

/** A line's steps under boxes of boxes, so a triangle is weighed against the few beside it and not the whole line. */
class Line {
  /** Each level halves the one before; the first is the steps' own boxes. */
  private readonly levels: Box[][];

  constructor(private readonly steps: readonly Step[]) {
    this.levels = [steps.map(({ from, to }) => boxOf([from, to]))];
    for (let last = this.levels[0]!; last.length > 1; this.levels.push(last)) {
      last = Array.from({ length: Math.ceil(last.length / 2) }, (_, i) => boxOf(last.slice(2 * i, 2 * i + 2).flatMap(({ low, high }) => [low, high])));
    }
  }

  /** The steps whose box comes within `reach` of the box round `points`. */
  near(points: readonly Point3[], reach: number): Step[] {
    const { low, high } = boxOf(points);
    const found: Step[] = [];
    const look = (level: number, i: number) => {
      const box = this.levels[level]![i];
      if (!box) return;
      for (let k = 0; k < 3; k++) if (box.low[k]! > high[k]! + reach || box.high[k]! < low[k]! - reach) return;
      if (level === 0) return void found.push(this.steps[i]!);
      look(level - 1, 2 * i);
      look(level - 1, 2 * i + 1);
    };
    look(this.levels.length - 1, 0);
    return found;
  }
}

function boxOf(points: readonly Point3[]): Box {
  const low: Point3 = [Infinity, Infinity, Infinity];
  const high: Point3 = [-Infinity, -Infinity, -Infinity];
  for (const p of points) {
    for (let k = 0; k < 3; k++) {
      low[k] = Math.min(low[k]!, p[k]!);
      high[k] = Math.max(high[k]!, p[k]!);
    }
  }
  return { low, high };
}

/**
 * Keep what of a triangle lies within reach. A side is halved by what the side
 * itself is, long and near the line, so the triangle across it halves it too
 * and no crack opens between them. A side as long as the reach at most cannot
 * leave the band having begun across the line from there, so distance changes
 * evenly along it and the cut falls where it should.
 */
function cut(a: Point3, b: Point3, c: Point3, steps: readonly Step[], reach: number, fine: number, out: number[]) {
  const sides = [distance3(a, b), distance3(b, c), distance3(c, a)];
  const longest = Math.max(...sides);
  const middles = [middle(a, b), middle(b, c), middle(c, a)];
  const heart = middles[sides.indexOf(longest)]!;
  // Anything within reach of a side's middle is this near the longest side's.
  const near = steps.filter((step) => toStep(heart, step) < reach + 2 * longest);
  if (near.length === 0) return;
  const halved = sides.map((side, i) => side > fine && near.some((step) => toStep(middles[i]!, step) < reach + side));
  const [ab, bc, ca] = middles as [Point3, Point3, Point3];
  const count = halved.filter(Boolean).length;
  if (count === 3) {
    cut(a, ab, ca, near, reach, fine, out);
    cut(ab, b, bc, near, reach, fine, out);
    cut(ca, bc, c, near, reach, fine, out);
    return cut(ab, bc, ca, near, reach, fine, out);
  }
  if (count > 0) {
    // Turned so the one side halved is the first, or the one side whole is the last.
    const first = count === 1 ? halved.indexOf(true) : (halved.indexOf(false) + 1) % 3;
    const [p, q, r] = [
      [a, b, c],
      [b, c, a],
      [c, a, b],
    ][first] as [Point3, Point3, Point3];
    const pq = middle(p, q);
    if (count === 1) {
      cut(p, pq, r, near, reach, fine, out);
      return cut(pq, q, r, near, reach, fine, out);
    }
    const qr = middle(q, r);
    cut(pq, q, qr, near, reach, fine, out);
    cut(p, pq, qr, near, reach, fine, out);
    return cut(p, qr, r, near, reach, fine, out);
  }
  const corners = [a, b, c].map((at) => ({ at, inside: reach - Math.min(...near.map((step) => toStep(at, step))) }));
  const kept: Point3[] = [];
  corners.forEach((here, i) => {
    const next = corners[(i + 1) % 3]!;
    if (here.inside >= 0) kept.push(here.at);
    if (here.inside >= 0 === next.inside >= 0) return;
    // Placed from the end within reach, so the triangle across this side places it the same.
    const [from, to] = here.inside >= 0 ? [here, next] : [next, here];
    kept.push(add(from.at, scale(sub(to.at, from.at), from.inside / (from.inside - to.inside))));
  });
  for (let i = 1; i < kept.length - 1; i++) out.push(...kept[0]!, ...kept[i]!, ...kept[i + 1]!);
}

function toStep(p: Point3, { from, to }: Step): number {
  return offSegment(p, from, to);
}

/** Half way along a side, the same whichever end it is read from. */
function middle(a: Point3, b: Point3): Point3 {
  return [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2];
}

function moved(m: ArrayLike<number>, p: Point3): Point3 {
  return transform(m, p).slice(0, 3) as Point3;
}

/** Back through a rigid move: off its shift, then its turn read across. */
function movedBack(m: ArrayLike<number>, p: Point3): Point3 {
  const [x, y, z] = sub(p, [m[12]!, m[13]!, m[14]!]);
  return [0, 4, 8].map((column) => m[column]! * x + m[column + 1]! * y + m[column + 2]! * z) as Point3;
}
