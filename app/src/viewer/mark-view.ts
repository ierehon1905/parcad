/**
 * The part as it stood on screen when a mark was drawn, and what of it a mark
 * covers: the visible surface inside a loop, and the way a stroke runs over it.
 *
 * Both are cut out of the part's own triangles, so they lie in the surface
 * itself wherever it bends or ends. Points sampled on the surface and joined
 * by triangles of their own do not: those cut the corner under a rounding and
 * stop short of every edge.
 *
 * On screen a flat triangle's `1 / depth`, and each coordinate times it, change
 * evenly from corner to corner. That makes every step here (where a line crosses
 * a triangle, which of two is in front, what is left of one behind another) a
 * cut by a straight line, exact at any slant.
 */

import type { Point3, Screen, Spot } from "./mark-geometry";

/** One body's triangles as the viewport draws them. */
export interface SeenBody {
  body: string;
  /** Corners in the body's own frame, three numbers each. */
  positions: ArrayLike<number>;
  index: ArrayLike<number>;
  /** Its own run of `index`, counted in triangles. */
  start: number;
  count: number;
  /** Column-major 4 × 4, from the body's frame to the camera's clip space and to the scene. */
  toClip: ArrayLike<number>;
  toScene: ArrayLike<number>;
}

/** The camera's side of it, all in the pixels a pointer event counts in. */
export interface SeenFrom {
  bodies: readonly SeenBody[];
  left: number;
  top: number;
  width: number;
  height: number;
  /** Millimetres a pixel spans one millimetre in front of the camera. */
  mmPerPixelPerDepth: number;
  /** The planes of a section in the scene, `[nx, ny, nz, d]`; what lies below zero is cut away. */
  cuts: readonly (readonly [number, number, number, number])[];
  /** The kernel's face a triangle of the shared index belongs to. */
  faceOf: (triangle: number) => number | undefined;
}

/** A place on the drawn surface: on screen, `1 / depth`, and its three coordinates times that. */
type Place = readonly number[];
const X = 0;
const Y = 1;
const NEAR = 2;

/** A triangle as it stood on screen, less what the camera's near plane and a section took off it. */
export interface Shown {
  body: SeenBody;
  triangle: number;
  corners: Place[];
  sides: Side[];
  /** `1 / depth` of its plane at a point of the screen. */
  near: Side;
  /** Whether its outside faced the camera. An inside shows only where a section opened the part, and there the cut face covers it. */
  outside: boolean;
  normal: Point3;
  low: Screen;
  high: Screen;
  nearest: number;
  farthest: number;
  /** The last lookup that met it, so one over several squares lists it once. */
  asked: number;
}

/** Screen squares a triangle is looked up by. */
const TILE_PX = 16;
/** Surfaces this close in depth, as a share of it, hide nothing of each other: rounding where two triangles meet. */
const FLUSH = 1e-7;
/** A piece with something in front of it is halved down to this size on screen first, so each part is weighed only against what is near it. */
const WEIGHED_PX = 24;
/** A piece smaller than this on screen, in square pixels, is rounding. */
const NOTHING_PX2 = 1e-7;
/** A triangle narrower than this is seen from its side, and covers no pixel to draw on. */
const EDGE_ON_PX2 = 1e-5;
/** Ends of a line's pieces nearer than this many pixels are one place. */
const JOINED_PX = 0.05;

export class SeenPart {
  /** Every triangle that faced the camera there, whether or not something stood before it. */
  readonly facing: Shown[] = [];
  private readonly tiles = new Map<number, Shown[]>();
  private readonly columns: number;
  private readonly rows: number;
  private asked = 0;
  private readonly toOrigin: Screen;

  /** `within` is the part of the screen a mark was drawn on; nothing outside it is kept. */
  constructor(
    private readonly from: SeenFrom,
    within: readonly Screen[],
  ) {
    const low: Screen = [Math.min(...within.map(([x]) => x)) - TILE_PX, Math.min(...within.map(([, y]) => y)) - TILE_PX];
    const high: Screen = [Math.max(...within.map(([x]) => x)) + TILE_PX, Math.max(...within.map(([, y]) => y)) + TILE_PX];
    this.toOrigin = low;
    this.columns = Math.ceil((high[X] - low[X]) / TILE_PX) + 1;
    this.rows = Math.ceil((high[Y] - low[Y]) / TILE_PX) + 1;
    for (const body of from.bodies) this.take(body, low, high);
    for (const held of this.tiles.values()) held.sort((a, b) => b.nearest - a.nearest);
  }

  private take(body: SeenBody, low: Screen, high: Screen) {
    const { left, top, width, height, cuts } = this.from;
    const clipOf = new Map<number, number[]>();
    const corner = (at: number): number[] => {
      let known = clipOf.get(at);
      if (!known) {
        const p: Point3 = [body.positions[3 * at]!, body.positions[3 * at + 1]!, body.positions[3 * at + 2]!];
        const scene = transform(body.toScene, p);
        known = [...transform(body.toClip, p), ...p, ...cuts.map(([a, b, c, d]) => a * scene[0]! + b * scene[1]! + c * scene[2]! + d)];
        clipOf.set(at, known);
      }
      return known;
    };
    for (let t = body.start; t < body.start + body.count; t++) {
      const [a, b, c] = [body.index[3 * t]!, body.index[3 * t + 1]!, body.index[3 * t + 2]!];
      let polygon: Place[] = [corner(a), corner(b), corner(c)];
      const [p, q, r] = polygon.map((v) => [v[4]!, v[5]!, v[6]!] as Point3) as [Point3, Point3, Point3];
      // The camera's near plane, then a section's.
      polygon = keep(polygon, (v) => v[2]! + v[3]!);
      cuts.forEach((_, i) => (polygon = keep(polygon, (v) => v[7 + i]!)));
      if (polygon.length < 3) continue;
      let corners = polygon.map((v): Place => {
        const near = 1 / v[3]!;
        return [left + ((v[0]! * near + 1) / 2) * width, top + ((1 - v[1]! * near) / 2) * height, near, v[4]! * near, v[5]! * near, v[6]! * near];
      });
      const shown = boxOf(corners);
      if (shown.high[X] < low[X] || shown.low[X] > high[X] || shown.high[Y] < low[Y] || shown.low[Y] > high[Y]) continue;
      const area = signedArea(corners);
      if (Math.abs(area) < EDGE_ON_PX2) continue;
      // Screen y runs down, so an outside, counter-clockwise from in front, comes out negative.
      const outside = area < 0;
      if (!outside && cuts.length === 0) continue;
      if (outside) corners = corners.reverse();
      const nears = corners.map((v) => v[NEAR]!);
      this.file({ body, triangle: t, corners, sides: sidesOf(corners), near: nearnessOf(corners), outside, normal: normalOf(p, q, r), ...shown, nearest: Math.max(...nears), farthest: Math.min(...nears), asked: 0 });
    }
  }

  private file(shown: Shown) {
    if (shown.outside) this.facing.push(shown);
    for (const tile of this.tilesOver(shown.low, shown.high)) {
      const held = this.tiles.get(tile);
      if (held) held.push(shown);
      else this.tiles.set(tile, [shown]);
    }
  }

  private tilesOver(low: Screen, high: Screen): number[] {
    const column = (x: number) => Math.min(this.columns - 1, Math.max(0, Math.floor((x - this.toOrigin[X]) / TILE_PX)));
    const row = (y: number) => Math.min(this.rows - 1, Math.max(0, Math.floor((y - this.toOrigin[Y]) / TILE_PX)));
    const found: number[] = [];
    const [left, right, last] = [column(low[X]), column(high[X]), row(high[Y])];
    for (let j = row(low[Y]); j <= last; j++) for (let i = left; i <= right; i++) found.push(j * this.columns + i);
    return found;
  }

  /** Every triangle that may touch a box on screen and comes nearer than `farther`, each once. */
  private over(low: Screen, high: Screen, farther = 0): Shown[] {
    const found: Shown[] = [];
    const asked = ++this.asked;
    for (const tile of this.tilesOver(low, high)) {
      for (const shown of this.tiles.get(tile) ?? []) {
        // Nearest first: nothing after this one comes nearer either.
        if (shown.nearest <= farther) break;
        if (shown.low[X] > high[X] || shown.high[X] < low[X] || shown.low[Y] > high[Y] || shown.high[Y] < low[Y] || shown.asked === asked) continue;
        shown.asked = asked;
        found.push(shown);
      }
    }
    return found;
  }

  /** The surface seen at a point of the screen. */
  at([x, y]: Screen): Spot | undefined {
    let front: { shown: Shown; near: number } | undefined;
    for (const shown of this.over([x, y], [x, y])) {
      if (!shown.sides.every((side) => side(x, y) >= 0)) continue;
      const near = shown.near(x, y);
      if (!front || near > front.near) front = { shown, near };
    }
    return front?.shown.outside ? this.spot(front.shown, placeAt(front.shown.corners, x, y)) : undefined;
  }

  /**
   * The way a stroke runs over the surface, in runs that each go on without a
   * break: over an edge, across a seam between two bodies, but never from one
   * surface to another at a different depth.
   */
  trail(path: readonly Screen[]): Spot[][] {
    const runs: Spot[][] = [];
    let end: { place: Place; spot: Spot } | undefined;
    for (let i = 1; i < path.length; i++) {
      for (const { shown, from, to } of this.piecesAlong(path[i - 1]!, path[i]!)) {
        const start = this.spot(shown, from);
        const goesOn = end && Math.hypot(end.place[X]! - from[X]!, end.place[Y]! - from[Y]!) < JOINED_PX && this.gap(end.spot, start) < JOINED_PX * start.mmPerPixel;
        if (!goesOn) runs.push([]);
        const run = runs[runs.length - 1]!;
        // Both sides of a fold are kept: the same point, facing each way.
        if (!goesOn || end!.spot.normal !== shown.normal) run.push(start);
        end = { place: to, spot: this.spot(shown, to) };
        run.push(end.spot);
      }
    }
    return runs.filter((run) => run.length > 1);
  }

  /** The stretches of one straight step that lie on the visible surface, in order. */
  private piecesAlong(a: Screen, b: Screen): { shown: Shown; from: Place; to: Place }[] {
    const length = Math.hypot(b[X] - a[X], b[Y] - a[Y]);
    if (length === 0) return [];
    const under = this.over([Math.min(a[X], b[X]), Math.min(a[Y], b[Y])], [Math.max(a[X], b[X]), Math.max(a[Y], b[Y])]);
    const step = (t: number): Screen => [a[X] + (b[X] - a[X]) * t, a[Y] + (b[Y] - a[Y]) * t];
    const pieces: { shown: Shown; span: [number, number] }[] = [];
    for (const shown of under) {
      if (!shown.outside) continue;
      const whole = spanWithin([0, 1], shown.sides.map((side) => [side(...a), side(...b)]));
      if (!whole) continue;
      let seen: [number, number][] = [whole];
      for (const other of under) {
        if (other === shown || other.nearest <= shown.farthest * (1 + FLUSH)) continue;
        const ahead = (at: Screen) => other.near(...at) - shown.near(...at) * (1 + FLUSH);
        const hidden = spanWithin(whole, [...other.sides.map((side): [number, number] => [side(...a), side(...b)]), [ahead(a), ahead(b)]]);
        if (hidden) seen = seen.flatMap(([from, to]) => [[from, Math.min(to, hidden[0])] as [number, number], [Math.max(from, hidden[1]), to] as [number, number]].filter(([p, q]) => q > p));
      }
      for (const span of seen) if ((span[1] - span[0]) * length > 1e-6) pieces.push({ shown, span });
    }
    pieces.sort((p, q) => p.span[0] - q.span[0]);
    return pieces.map(({ shown, span }) => ({ shown, from: placeAt(shown.corners, ...step(span[0])), to: placeAt(shown.corners, ...step(span[1])) }));
  }

  /** The visible surface inside a loop, given as the triangles that fill it on screen: corners in each body's own frame. */
  inside(fill: readonly (readonly [Screen, Screen, Screen])[]): Map<string, number[]> {
    const squares = this.squaresOf(fill);
    const byBody = new Map<string, number[]>();
    for (const shown of this.facing) {
      const over = this.tilesOver(shown.low, shown.high).map((tile) => squares.get(tile));
      const pieces = over.every((square) => square?.whole) ? [shown.corners] : over.flatMap((square) => square?.pieces.map((sides) => sides.reduce(within, shown.corners)) ?? []);
      const laid = byBody.get(shown.body.body) ?? [];
      for (const piece of pieces) {
        if (area(piece) < NOTHING_PX2) continue;
        for (const seen of this.uncovered(shown, piece)) fan(seen.map(pointOf), laid);
      }
      if (laid.length) byBody.set(shown.body.body, laid);
    }
    return byBody;
  }

  /** A loop's filling cut up by the squares of the screen it lies on: the sides of each convex piece, and whether they fill the square. */
  private squaresOf(fill: readonly (readonly [Screen, Screen, Screen])[]): Map<number, { pieces: Side[][]; whole: boolean }> {
    const areas = new Map<number, number>();
    const squares = new Map<number, { pieces: Side[][]; whole: boolean }>();
    const [left, top] = this.toOrigin;
    for (const triangle of fill) {
      const corners = signedArea(triangle) < 0 ? [...triangle].reverse() : [...triangle];
      const { low, high } = boxOf(corners);
      for (const tile of this.tilesOver(low, high)) {
        const x = left + (tile % this.columns) * TILE_PX;
        const y = top + Math.floor(tile / this.columns) * TILE_PX;
        const piece = [(v: Place) => v[X]! - x, (v: Place) => x + TILE_PX - v[X]!, (v: Place) => v[Y]! - y, (v: Place) => y + TILE_PX - v[Y]!].reduce<Place[]>(keep, corners);
        if (area(piece) < NOTHING_PX2) continue;
        const square = squares.get(tile) ?? { pieces: [], whole: false };
        square.pieces.push(sidesOf(piece));
        areas.set(tile, (areas.get(tile) ?? 0) + area(piece));
        square.whole = areas.get(tile)! > TILE_PX * TILE_PX - 1e-6;
        squares.set(tile, square);
      }
    }
    return squares;
  }

  /** What of a triangle was seen, as convex outlines in its body's own frame. */
  visible(shown: Shown): Point3[][] {
    return this.uncovered(shown, shown.corners).map((piece) => piece.map(pointOf));
  }

  /** What is left of a piece of one triangle once everything in front of it is taken off. */
  private uncovered(shown: Shown, piece: Place[]): Place[][] {
    const { low, high } = boxOf(piece);
    const before = this.over(low, high, shown.farthest * (1 + FLUSH)).filter((other) => other !== shown && !apart(shown, other));
    if (before.length === 0) return [piece];
    const taken = before.flatMap((other): Taken[] => {
      // Wholly in front, as it is; run through by this one's plane, the part before it.
      if (other.farthest > shown.nearest) return [other];
      const corners = keep(other.corners, (v) => v[NEAR]! - shown.near(v[X]!, v[Y]!) * (1 + FLUSH));
      return area(corners) < NOTHING_PX2 ? [] : [{ sides: sidesOf(corners), ...boxOf(corners) }];
    });
    return lessAll(piece, taken);
  }

  body(name: string): SeenBody {
    return this.from.bodies.find(({ body }) => body === name)!;
  }

  /** How far apart two spots are as the bodies stand. */
  private gap(a: Spot, b: Spot): number {
    const [p, q] = [a, b].map((spot) => transform(this.body(spot.body).toScene, spot.point));
    return Math.hypot(p![0]! - q![0]!, p![1]! - q![1]!, p![2]! - q![2]!);
  }

  private spot(shown: Shown, place: Place): Spot {
    const near = place[NEAR]!;
    return {
      point: pointOf(place),
      normal: shown.normal,
      face: this.from.faceOf(shown.triangle),
      body: shown.body.body,
      mmPerPixel: this.from.mmPerPixelPerDepth / near,
    };
  }
}

/** The part of a convex outline where `side` is not negative. A cut is placed from its kept end, so two triangles sharing an edge cut it at the same point. */
function keep(polygon: readonly Place[], side: (v: Place) => number): Place[] {
  const out: Place[] = [];
  if (polygon.length === 0) return out;
  let last = polygon[polygon.length - 1]!;
  let there = side(last);
  for (const at of polygon) {
    const here = side(at);
    if (here >= 0 !== there >= 0) out.push(here >= 0 ? between(at, last, here / (here - there)) : between(last, at, there / (there - here)));
    if (here >= 0) out.push(at);
    last = at;
    there = here;
  }
  return out;
}

function within(polygon: readonly Place[], side: Side): Place[] {
  return keep(polygon, (v) => side(v[X]!, v[Y]!));
}

function between(a: Place, b: Place, t: number): Place {
  const out: number[] = [];
  for (let i = 0; i < a.length; i++) out.push(a[i]! + (b[i]! - a[i]!) * t);
  return out;
}

/** A convex outline that hides what is behind it, by its sides. */
type Taken = Pick<Shown, "sides" | "low" | "high">;

/** A convex outline with every one of `taken` out of it, halved until each part has few of them to weigh. */
function lessAll(piece: Place[], taken: readonly Taken[]): Place[][] {
  if (area(piece) < NOTHING_PX2) return [];
  const { low, high } = boxOf(piece);
  const near = taken.filter((other) => overlaps(other, { low, high }));
  if (near.length === 0) return [piece];
  const across = high[X] - low[X] > high[Y] - low[Y] ? X : Y;
  if (near.length > 1 && high[across] - low[across] > WEIGHED_PX) {
    const half = (low[across] + high[across]) / 2;
    return [...lessAll(keep(piece, (v) => half - v[across]!), near), ...lessAll(keep(piece, (v) => v[across]! - half), near)];
  }
  return near.reduce<Place[][]>((left, { sides }) => left.flatMap((part) => less(part, sides)), [piece]);
}

/** A convex outline with another taken out of it, as convex pieces. */
function less(polygon: Place[], taken: readonly Side[]): Place[][] {
  const out: Place[][] = [];
  let rest = polygon;
  for (const side of taken) {
    const outside = within(rest, (x, y) => -side(x, y));
    if (area(outside) >= NOTHING_PX2) out.push(outside);
    rest = within(rest, side);
    // They do not meet after all: whole, rather than in the pieces it was tried in.
    if (area(rest) < NOTHING_PX2) return [polygon];
  }
  return out;
}

/** A number that changes evenly over the screen: how far in from one side of an outline a point lies, or `1 / depth` there. */
type Side = (x: number, y: number) => number;

/** For each side of a convex outline, how far a point of the screen lies in from it. */
function sidesOf(corners: readonly (Place | Screen)[]): Side[] {
  return corners.map((a, i) => {
    const b = corners[(i + 1) % corners.length]!;
    // Measured from the same end whichever way the side runs, so a side two triangles share is one line.
    const forward = a[X]! < b[X]! || (a[X] === b[X] && a[Y]! < b[Y]!);
    const [p, q, sign] = forward ? [a, b, 1] : [b, a, -1];
    const [dx, dy] = [q[X]! - p[X]!, q[Y]! - p[Y]!];
    return (x, y) => sign * (dx * (y - p[Y]!) - dy * (x - p[X]!));
  });
}

/** Whether one side of either has all of the other beyond it: they share a line or a corner of the screen at most. */
function apart(a: Shown, b: Shown): boolean {
  const beyond = (sides: readonly Side[], corners: readonly Place[]) => sides.some((side) => corners.every((v) => side(v[X]!, v[Y]!) <= 0));
  return beyond(a.sides, b.corners) || beyond(b.sides, a.corners);
}

/** The stretch of a span where every one of these, given at 0 and 1 and even between, is not negative. */
function spanWithin([from, to]: [number, number], sides: readonly (readonly number[])[]): [number, number] | undefined {
  for (const [start, end] of sides as [number, number][]) {
    if (start < 0 && end < 0) return undefined;
    if (start < 0) from = Math.max(from, start / (start - end));
    else if (end < 0) to = Math.min(to, start / (start - end));
  }
  return to > from ? [from, to] : undefined;
}

/** The widest triangle on an outline's corners: what its plane is read from. */
function widest(corners: readonly Place[]): [Place, Place, Place] {
  let best: [Place, Place, Place] = [corners[0]!, corners[1]!, corners[2]!];
  for (let i = 2; i < corners.length - 1; i++) {
    const next: [Place, Place, Place] = [corners[0]!, corners[i]!, corners[i + 1]!];
    if (signedArea(next) > signedArea(best)) best = next;
  }
  return best;
}

/** How much of each of three corners a point is. */
function shares([a, b, c]: [Place, Place, Place], x: number, y: number): [number, number, number] {
  const twice = (b[X]! - a[X]!) * (c[Y]! - a[Y]!) - (b[Y]! - a[Y]!) * (c[X]! - a[X]!);
  const ofB = ((x - a[X]!) * (c[Y]! - a[Y]!) - (y - a[Y]!) * (c[X]! - a[X]!)) / twice;
  const ofC = ((b[X]! - a[X]!) * (y - a[Y]!) - (b[Y]! - a[Y]!) * (x - a[X]!)) / twice;
  return [1 - ofB - ofC, ofB, ofC];
}

function placeAt(corners: readonly Place[], x: number, y: number): Place {
  const plane = widest(corners);
  const [ofA, ofB, ofC] = shares(plane, x, y);
  return plane[0].map((v, i) => v * ofA + plane[1][i]! * ofB + plane[2][i]! * ofC);
}

function nearnessOf(corners: readonly Place[]): Side {
  const plane = widest(corners);
  const [x0, y0, near] = plane[0] as [number, number, number];
  const at = (x: number, y: number) => shares(plane, x, y).reduce((sum, share, i) => sum + share * plane[i]![NEAR]!, 0);
  const [perX, perY] = [at(x0 + 1, y0) - near, at(x0, y0 + 1) - near];
  return (x, y) => near + perX * (x - x0) + perY * (y - y0);
}

/** A place back in its body's own millimetres. */
export function pointOf(place: Place): Point3 {
  const near = place[NEAR]!;
  return [place[3]! / near, place[4]! / near, place[5]! / near];
}

/** A convex outline as triangles, onto the end of `into`. */
function fan(outline: readonly Point3[], into: number[]) {
  for (let i = 1; i < outline.length - 1; i++) into.push(...outline[0]!, ...outline[i]!, ...outline[i + 1]!);
}

function signedArea(corners: readonly (Place | Screen)[]): number {
  let twice = 0;
  const [x0, y0] = corners[0] as Screen;
  for (let i = 1; i < corners.length - 1; i++) {
    const [ax, ay] = corners[i] as Screen;
    const [bx, by] = corners[i + 1] as Screen;
    twice += (ax - x0) * (by - y0) - (ay - y0) * (bx - x0);
  }
  return twice / 2;
}

function area(corners: readonly Place[]): number {
  return corners.length < 3 ? 0 : Math.abs(signedArea(corners));
}

function boxOf(corners: readonly (Place | Screen)[]): { low: Screen; high: Screen } {
  const low: Screen = [Infinity, Infinity];
  const high: Screen = [-Infinity, -Infinity];
  for (const corner of corners) {
    low[X] = Math.min(low[X], corner[X]!);
    low[Y] = Math.min(low[Y], corner[Y]!);
    high[X] = Math.max(high[X], corner[X]!);
    high[Y] = Math.max(high[Y], corner[Y]!);
  }
  return { low, high };
}

function overlaps(a: { low: Screen; high: Screen }, b: { low: Screen; high: Screen }): boolean {
  return a.low[X] <= b.high[X] && a.high[X] >= b.low[X] && a.low[Y] <= b.high[Y] && a.high[Y] >= b.low[Y];
}

function normalOf(p: Point3, q: Point3, r: Point3): Point3 {
  const [ux, uy, uz] = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
  const [vx, vy, vz] = [r[0] - p[0], r[1] - p[1], r[2] - p[2]];
  const n: Point3 = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
  const length = Math.hypot(...n) || 1;
  return [n[0] / length, n[1] / length, n[2] / length];
}

/** A point through a column-major 4 × 4, all four coordinates. */
export function transform(m: ArrayLike<number>, [x, y, z]: Point3): number[] {
  return [0, 1, 2, 3].map((i) => m[i]! * x + m[4 + i]! * y + m[8 + i]! * z + m[12 + i]!);
}
