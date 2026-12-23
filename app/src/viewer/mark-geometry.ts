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

/** A stroke that ends this near its start, and is at least this long, is a loop round a region. */
export const LOOP_CLOSE_PX = 36;
export const LOOP_MIN_PX = 90;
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

/** Whether a stroke closes on itself: a loop round a region, rather than a line across one. */
export function isLoop(path: readonly Screen[]): boolean {
  const [sx, sy] = path[0]!;
  const [ex, ey] = path[path.length - 1]!;
  return pathLength(path) >= LOOP_MIN_PX && Math.hypot(ex - sx, ey - sy) <= LOOP_CLOSE_PX;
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
    const before = run[Math.max(0, i - 1)]!.point;
    const after = run[Math.min(run.length - 1, i + 1)]!.point;
    const side = scale(normalise(cross(sub(after, before), normal)), widthMm / 2);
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
