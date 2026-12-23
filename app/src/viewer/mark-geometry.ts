/**
 * The geometry of what a person draws over the part: the path on screen, the
 * triangles a loop is cut into, and how points that landed on the surface are
 * joined into strips and patches. Pure arithmetic on numbers, so it runs in
 * bun; the viewport only says what lies under a screen point.
 */

export type Screen = [number, number];
export type Point3 = [number, number, number];

/** A point of the surface a drawing landed on, in its body's own frame. */
export interface Spot {
  point: Point3;
  normal: Point3;
  face?: number;
  body: string;
  /** Millimetres a screen pixel spanned there when it was drawn. */
  mmPerPixel: number;
}

/** A stroke shorter than this is a line, whatever its shape. */
export const LOOP_MIN_PX = 90;
/**
 * A stroke that turns through this much in all is a circle drawn round
 * something, closed or not: a horseshoe left open at the end is still meant to
 * go round. A wavy line turns back and forth and adds up to little.
 */
export const LOOP_TURN_RAD = 1.5 * Math.PI;
/** A stroke that turns at least half way round and ends this close to its start, as a share of its size, is a loop left a little open. */
export const LOOP_GAP_SHARE = 0.35;
/** A stroke that crosses itself is a loop when the loop is at least this share of it; a smaller one is a curl in a line. */
export const LOOP_OF_STROKE = 0.5;
/** The path is read for its shape at this spacing, so a shaky hand's jitter adds no turning. */
const SHAPE_STEP_PX = 6;
/**
 * Neighbours on screen this many times farther apart on the part than their
 * distance on screen allows sit either side of an edge of the part, on surfaces
 * at different depths. A surface seen nearly edge-on stretches them less.
 */
export const JUMP = 10;

export function pathLength(path: readonly Screen[]): number {
  let total = 0;
  for (let i = 1; i < path.length; i++) total += Math.hypot(path[i]![0] - path[i - 1]![0], path[i]![1] - path[i - 1]![1]);
  return total;
}

/**
 * The region a stroke was drawn round, as a closed outline, or nothing for a
 * line drawn across the part. A stroke that crosses itself is closed where it
 * crosses, the overshoot past the crossing let go; one that turns most of the
 * way round, or comes back near its start, is closed by joining its ends.
 */
export function loopOf(path: readonly Screen[]): Screen[] | undefined {
  if (pathLength(path) < LOOP_MIN_PX) return undefined;
  const shape = resample(path, SHAPE_STEP_PX);
  const crossing = widestCrossing(shape);
  if (crossing) {
    const loop: Screen[] = [crossing.at, ...shape.slice(crossing.from + 1, crossing.to + 1)];
    const round = pathLength(loop);
    if (round >= LOOP_MIN_PX && round >= pathLength(shape) * LOOP_OF_STROKE) return loop;
    // The curl taken out, the rest is read for its own shape.
    return loopOf([...shape.slice(0, crossing.from + 1), crossing.at, ...shape.slice(crossing.to + 1)]);
  }
  const turned = Math.abs(turning(shape));
  const xs = shape.map(([x]) => x);
  const ys = shape.map(([, y]) => y);
  const size = Math.hypot(Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys));
  const gap = distance(shape[0]!, shape[shape.length - 1]!);
  return turned >= LOOP_TURN_RAD || (turned >= Math.PI && gap <= size * LOOP_GAP_SHARE) ? shape : undefined;
}

/** The signed angle a path turns through from its first segment to its last. */
export function turning(path: readonly Screen[]): number {
  let total = 0;
  for (let i = 2; i < path.length; i++) {
    const [ax, ay] = path[i - 2]!;
    const [bx, by] = path[i - 1]!;
    const [cx, cy] = path[i]!;
    total += Math.atan2((bx - ax) * (cy - by) - (by - ay) * (cx - bx), (bx - ax) * (cx - bx) + (by - ay) * (cy - by));
  }
  return total;
}

/** Where a path crosses itself, between the two segments farthest apart along it: the largest loop it closes. */
function widestCrossing(path: readonly Screen[]): { from: number; to: number; at: Screen } | undefined {
  let widest: { from: number; to: number; at: Screen } | undefined;
  for (let i = 0; i < path.length - 1; i++) {
    for (let j = path.length - 2; j > i + 1; j--) {
      if (widest && j - i <= widest.to - widest.from) break;
      const at = segmentsCross(path[i]!, path[i + 1]!, path[j]!, path[j + 1]!);
      if (at) widest = { from: i, to: j, at };
    }
  }
  return widest;
}

function segmentsCross(a: Screen, b: Screen, c: Screen, d: Screen): Screen | undefined {
  const r: Screen = [b[0] - a[0], b[1] - a[1]];
  const s: Screen = [d[0] - c[0], d[1] - c[1]];
  const across = r[0] * s[1] - r[1] * s[0];
  if (Math.abs(across) < 1e-9) return undefined;
  const t = ((c[0] - a[0]) * s[1] - (c[1] - a[1]) * s[0]) / across;
  const u = ((c[0] - a[0]) * r[1] - (c[1] - a[1]) * r[0]) / across;
  return t >= 0 && t <= 1 && u >= 0 && u <= 1 ? [a[0] + t * r[0], a[1] + t * r[1]] : undefined;
}

/** The path as points `step` apart along it, so a slow hand and a fast one lay the same line. */
export function resample(path: readonly Screen[], step: number): Screen[] {
  const out: Screen[] = [path[0]!];
  let carried = 0;
  for (let i = 1; i < path.length; i++) {
    const [ax, ay] = path[i - 1]!;
    const [bx, by] = path[i]!;
    const run = Math.hypot(bx - ax, by - ay);
    let at = step - carried;
    while (at <= run) {
      out.push([ax + ((bx - ax) * at) / run, ay + ((by - ay) * at) / run]);
      at += step;
    }
    carried = run - (at - step);
  }
  const last = path[path.length - 1]!;
  const tail = out[out.length - 1]!;
  if (tail[0] !== last[0] || tail[1] !== last[1]) out.push(last);
  return out;
}

/**
 * A loop cut into triangles on screen, each split until no side is longer than
 * `step`: the loop's own outline is the edge of the patch, and every corner is
 * close enough to its neighbours to follow a curved surface.
 * `triangulate` is earcut over the outline, handed in so this stays pure.
 */
export function loopTriangles(
  path: readonly Screen[],
  step: number,
  triangulate: (outline: Screen[]) => [number, number, number][],
): [Screen, Screen, Screen][] {
  const outline = resample([...path, path[0]!], step).slice(0, -1);
  const out: [Screen, Screen, Screen][] = [];
  const split = (a: Screen, b: Screen, c: Screen) => {
    const sides: [number, Screen, Screen, Screen][] = [
      [distance(a, b), a, b, c],
      [distance(b, c), b, c, a],
      [distance(c, a), c, a, b],
    ];
    const [longest, p, q, r] = sides.reduce((best, side) => (side[0] > best[0] ? side : best));
    if (longest <= step * 1.5) return void out.push([a, b, c]);
    const middle: Screen = [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2];
    split(p, middle, r);
    split(middle, q, r);
  };
  for (const [i, j, k] of triangulate(outline)) split(outline[i]!, outline[j]!, outline[k]!);
  return out;
}

/** Screen points within `radius` of an open stroke, on a grid `step` apart. */
export function brushSamples(path: readonly Screen[], radius: number, step: number): Screen[] {
  const seen = new Set<string>();
  const out: Screen[] = [];
  for (const [px, py] of path) {
    for (let dy = -radius; dy <= radius; dy += step) {
      for (let dx = -radius; dx <= radius; dx += step) {
        if (dx * dx + dy * dy > radius * radius) continue;
        const x = Math.round((px + dx) / step) * step;
        const y = Math.round((py + dy) / step) * step;
        const key = `${x},${y}`;
        if (seen.has(key)) continue;
        seen.add(key);
        out.push([x, y]);
      }
    }
  }
  return out;
}

/** Whether two spots that were `screenPx` apart on screen are on surfaces either side of an edge. */
export function jumped(a: Spot, b: Spot, screenPx: number): boolean {
  return a.body !== b.body || distance3(a.point, b.point) > screenPx * Math.max(a.mmPerPixel, b.mmPerPixel) * JUMP;
}

/** A line's spots split into runs that each lie on one body without crossing an edge or leaving the part. */
export function trailRuns(trail: readonly (Spot | undefined)[], stepPx: number): Spot[][] {
  const runs: Spot[][] = [];
  let run: Spot[] = [];
  for (const spot of trail) {
    const last = run[run.length - 1];
    if (!spot || (last && jumped(last, spot, stepPx))) {
      if (run.length > 1) runs.push(run);
      run = [];
    }
    if (spot) run.push(spot);
  }
  if (run.length > 1) runs.push(run);
  return runs;
}

/**
 * A strip `widthMm` wide lying on the surface along a run: each spot gives two
 * corners, out to either side in the surface's own plane, so the strip keeps
 * its width however the run was seen when it was drawn.
 */
export function strip(run: readonly Spot[], widthMm: number): { positions: number[]; index: number[] } {
  const positions: number[] = [];
  run.forEach(({ point, normal }, i) => {
    // The two segments' directions, each of unit length, added: a hairpin's two halves cancel in a chord, never in these.
    const coming = i > 0 ? normalise(sub(point, run[i - 1]!.point)) : undefined;
    const going = i < run.length - 1 ? normalise(sub(run[i + 1]!.point, point)) : undefined;
    const along = coming && going ? add(coming, going) : (coming ?? going)!;
    const heading = Math.hypot(...along) > 1e-6 ? along : coming!;
    const side = scale(normalise(cross(heading, normal)), widthMm / 2);
    positions.push(...add(point, side), ...sub(point, side));
  });
  const index: number[] = [];
  for (let i = 0; i < run.length - 1; i++) index.push(2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 1, 2 * i + 3, 2 * i + 2);
  return { positions, index };
}

/** A loop's triangles laid on the surface, one patch per body, leaving out any that crosses an edge or misses the part. */
export function patches(triangles: readonly [Screen, Screen, Screen][], spotAt: (at: Screen) => Spot | undefined): Map<string, number[]> {
  const byBody = new Map<string, number[]>();
  for (const corners of triangles) {
    const spots = corners.map(spotAt);
    if (spots.some((spot) => !spot)) continue;
    const [a, b, c] = spots as [Spot, Spot, Spot];
    const longest = Math.max(distance(corners[0], corners[1]), distance(corners[1], corners[2]), distance(corners[2], corners[0]));
    if (jumped(a, b, longest) || jumped(b, c, longest) || jumped(c, a, longest)) continue;
    const patch = byBody.get(a.body) ?? [];
    patch.push(...a.point, ...b.point, ...c.point);
    byBody.set(a.body, patch);
  }
  return byBody;
}

function distance(a: Screen, b: Screen) {
  return Math.hypot(a[0] - b[0], a[1] - b[1]);
}

function distance3(a: Point3, b: Point3) {
  return Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
}

function add(a: Point3, b: Point3): Point3 {
  return [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
}

function sub(a: Point3, b: Point3): Point3 {
  return [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
}

function scale(a: Point3, k: number): Point3 {
  return [a[0] * k, a[1] * k, a[2] * k];
}

function cross(a: Point3, b: Point3): Point3 {
  return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
}

function normalise(a: Point3): Point3 {
  const length = Math.hypot(...a);
  return length ? scale(a, 1 / length) : a;
}
