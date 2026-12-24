/**
 * The geometry of what a person draws over the part: whether a path on screen
 * is a loop or a line, and the few points it is told by. Pure arithmetic on
 * numbers, so it runs in bun. What of the part it covers is `mark-view.ts`, the
 * line laid on it `mark-band.ts`.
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
/** A stroke that crosses itself is a loop when at least this share of it lies on or in what it encloses; less is a curl in a line. */
export const LOOP_OF_STROKE = 0.5;
/** The path is read for its shape at this spacing, so a shaky hand's jitter adds no turning. */
const SHAPE_STEP_PX = 6;

export function pathLength(path: readonly Screen[]): number {
  let total = 0;
  for (let i = 1; i < path.length; i++) total += Math.hypot(path[i]![0] - path[i - 1]![0], path[i]![1] - path[i - 1]![1]);
  return total;
}

/**
 * The region a stroke was drawn round, as a closed outline, or nothing for a
 * line drawn across the part. A stroke that crosses itself is everything it
 * encloses, by its outermost line: a star drawn in one go keeps its points, and
 * an overshoot past the crossing is let go. One that turns most of the way
 * round, or comes back near its start, is closed by joining its ends.
 */
export function loopOf(path: readonly Screen[]): Screen[] | undefined {
  if (pathLength(path) < LOOP_MIN_PX) return undefined;
  const shape = resample(path, SHAPE_STEP_PX);
  const crossings = crossingsOf(shape);
  if (crossings.length > 0) {
    const loop = outermostLoop(endsMeant(shape, crossings) ? [...shape, shape[0]!] : shape);
    if (loop && pathLength(loop) >= LOOP_MIN_PX && shareWithin(shape, loop) >= LOOP_OF_STROKE) return loop;
    // The widest curl taken out, the rest is read for its own shape.
    const curl = crossings.reduce((widest, crossing) => (crossing.to - crossing.from > widest.to - widest.from ? crossing : widest));
    return loopOf([...shape.slice(0, curl.from + 1), curl.at, ...shape.slice(curl.to + 1)]);
  }
  const turned = Math.abs(turning(shape));
  const gap = distance(shape[0]!, shape[shape.length - 1]!);
  const goesRound = turned >= LOOP_TURN_RAD || (turned >= Math.PI && gap <= sizeOf(shape) * LOOP_GAP_SHARE);
  // The line that joins a spiral's ends can cross it.
  return goesRound ? outermostLoop([...shape, shape[0]!]) : undefined;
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

/** One name for one point of the screen, however it was reached. */
function keyOf([x, y]: Screen): string {
  return `${x.toFixed(4)},${y.toFixed(4)}`;
}

/** A crossing of a path with itself: the two segments that meet, by their first points, and where. */
interface Crossing {
  from: number;
  to: number;
  at: Screen;
}

function crossingsOf(path: readonly Screen[]): Crossing[] {
  const found: Crossing[] = [];
  for (let i = 0; i < path.length - 1; i++) {
    for (let j = i + 2; j < path.length - 1; j++) {
      const at = segmentsCross(path[i]!, path[i + 1]!, path[j]!, path[j + 1]!);
      if (at) found.push({ from: i, to: j, at });
    }
  }
  return found;
}

/**
 * Whether a stroke that crosses itself was meant to end where it began, as a
 * star's last point is: its ends are close, and each runs out from a crossing
 * of its own. Two ends past one crossing are an overshoot.
 */
function endsMeant(path: readonly Screen[], crossings: readonly Crossing[]): boolean {
  const firstMet = Math.min(...crossings.map((crossing) => crossing.from));
  const lastMet = Math.max(...crossings.map((crossing) => crossing.to));
  if (crossings.some((crossing) => crossing.from === firstMet && crossing.to === lastMet)) return false;
  return distance(path[0]!, path[path.length - 1]!) <= sizeOf(path) * LOOP_GAP_SHARE;
}

/**
 * The outermost line of what a path encloses: the path cut at its crossings
 * into a map, walked round the outside. Where the walk comes back to a point it
 * has closed a loop there, so a loose end or a loop hanging off by one point
 * falls away and the largest is left.
 */
function outermostLoop(path: readonly Screen[]): Screen[] | undefined {
  const map = new Map<string, { at: Screen; next: Map<string, Screen> }>();
  const node = (at: Screen) => {
    const key = keyOf(at);
    if (!map.has(key)) map.set(key, { at, next: new Map() });
    return map.get(key)!;
  };
  const cuts = new Map<number, Screen[]>();
  for (const { from, to, at } of crossingsOf(path)) {
    for (const segment of [from, to]) cuts.set(segment, [...(cuts.get(segment) ?? []), at]);
  }
  for (let i = 0; i < path.length - 1; i++) {
    const start = path[i]!;
    const along = [...(cuts.get(i) ?? [])].sort((a, b) => distance(start, a) - distance(start, b));
    [start, ...along, path[i + 1]!].reduce((a, b) => {
      if (keyOf(a) !== keyOf(b)) {
        node(a).next.set(keyOf(b), b);
        node(b).next.set(keyOf(a), a);
      }
      return b;
    });
  }

  // The topmost point is on the outside, and nothing lies above it: the walk starts as if come from there.
  const top = [...map.values()].reduce((best, { at }) => (at[1] < best[1] ? at : best), path[0]!);
  const above: Screen = [top[0], top[1] - 1];
  let from = above;
  let at = top;
  const walked: Screen[] = [];
  const placed = new Map<string, number>();
  const loops: Screen[][] = [];
  const steps = [...map.values()].reduce((n, { next }) => n + next.size, 0);
  for (let step = 0; step <= steps; step++) {
    const seen = placed.get(keyOf(at));
    if (seen === undefined) {
      placed.set(keyOf(at), walked.length);
      walked.push(at);
    } else {
      loops.push(walked.slice(seen));
      for (const gone of walked.splice(seen + 1)) placed.delete(keyOf(gone));
    }
    const back = Math.atan2(from[1] - at[1], from[0] - at[0]);
    const turnTo = (to: Screen) => {
      const turned = (Math.atan2(to[1] - at[1], to[0] - at[0]) - back) % (2 * Math.PI);
      return turned > 1e-9 ? turned : turned + 2 * Math.PI;
    };
    const onward = [...node(at).next.values()];
    if (onward.length === 0) break;
    const to = onward.reduce((best, next) => (turnTo(next) < turnTo(best) ? next : best));
    from = at;
    at = to;
  }
  const largest = loops.reduce<Screen[]>((best, loop) => (areaOf(loop) > areaOf(best) ? loop : best), []);
  return largest.length >= 3 ? largest : undefined;
}

/** How much of a path lies on or inside a loop. */
function shareWithin(path: readonly Screen[], loop: readonly Screen[]): number {
  const outline = new Set(loop.map(keyOf));
  const within = path.filter((at) => outline.has(keyOf(at)) || inside(at, loop));
  return within.length / path.length;
}

function inside([x, y]: Screen, loop: readonly Screen[]): boolean {
  let odd = false;
  loop.forEach(([bx, by], i) => {
    const [ax, ay] = loop[(i + loop.length - 1) % loop.length]!;
    if (ay > y !== by > y && x < ax + ((y - ay) * (bx - ax)) / (by - ay)) odd = !odd;
  });
  return odd;
}

function areaOf(loop: readonly Screen[]): number {
  const twice = loop.reduce((sum, [bx, by], i) => {
    const [ax, ay] = loop[(i + loop.length - 1) % loop.length]!;
    return sum + ax * by - ay * bx;
  }, 0);
  return Math.abs(twice) / 2;
}

/** The diagonal of the box a path fills. */
function sizeOf(path: readonly Screen[]): number {
  const xs = path.map(([x]) => x);
  const ys = path.map(([, y]) => y);
  return Math.hypot(Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys));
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

/** Screen points inside a loop, on a grid `step` apart. */
export function loopSamples(loop: readonly Screen[], step: number): Screen[] {
  const xs = loop.map(([x]) => x);
  const ys = loop.map(([, y]) => y);
  const out: Screen[] = [];
  for (let y = Math.min(...ys) + step / 2; y < Math.max(...ys); y += step) {
    for (let x = Math.min(...xs) + step / 2; x < Math.max(...xs); x += step) if (inside([x, y], loop)) out.push([x, y]);
  }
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

/**
 * The corners a closed outline is told by: its two farthest points, then
 * whichever point strays most from the shape so far, until none strays by more
 * than `slack` of its size or there are `most` of them. A star comes back as
 * its points and the corners between, which evenly spaced points miss.
 */
export function corners(outline: readonly Point3[], most: number, slack = 0.05): Point3[] {
  const farthestFrom = (from: Point3) => outline.reduce((best, p, i) => (distance3(p, from) > distance3(outline[best]!, from) ? i : best), 0);
  const first = farthestFrom(outline[0]!);
  const kept = [first, farthestFrom(outline[first]!)].sort((a, b) => a - b);
  const size = distance3(outline[kept[0]!]!, outline[kept[1]!]!);
  while (kept.length < most) {
    let furthest = { off: size * slack, index: -1 };
    kept.forEach((from, k) => {
      const to = kept[(k + 1) % kept.length]!;
      for (let i = (from + 1) % outline.length; i !== to; i = (i + 1) % outline.length) {
        const off = offSegment(outline[i]!, outline[from]!, outline[to]!);
        if (off > furthest.off) furthest = { off, index: i };
      }
    });
    if (furthest.index < 0) break;
    kept.push(furthest.index);
    kept.sort((a, b) => a - b);
  }
  return kept.map((i) => outline[i]!);
}

/** How far a point is from the segment between two others. Written out: laying a line on the part asks it a million times. */
export function offSegment(p: Point3, a: Point3, b: Point3): number {
  const [ux, uy, uz] = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
  const [vx, vy, vz] = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
  const length2 = ux * ux + uy * uy + uz * uz;
  const t = length2 === 0 ? 0 : Math.min(1, Math.max(0, (vx * ux + vy * uy + vz * uz) / length2));
  const [x, y, z] = [vx - t * ux, vy - t * uy, vz - t * uz];
  return Math.sqrt(x * x + y * y + z * z);
}

function distance(a: Screen, b: Screen) {
  return Math.hypot(a[0] - b[0], a[1] - b[1]);
}

export function distance3(a: Point3, b: Point3): number {
  const [x, y, z] = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
  return Math.sqrt(x * x + y * y + z * z);
}

export function add(a: Point3, b: Point3): Point3 {
  return [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
}

export function sub(a: Point3, b: Point3): Point3 {
  return [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
}

export function scale(a: Point3, k: number): Point3 {
  return [a[0] * k, a[1] * k, a[2] * k];
}
