import { grid } from "./primitives";
import { checkSection, type SectionEntry } from "./section";

/**
 * The square VESA mounting patterns, as four points for `repeat()`: MIS-D at
 * 75 and 100 mm on M4, MIS-E/F at 200 mm on M6. Centred on the origin, the
 * way a monitor arm's plate is; pick rows off the list with `filter` when a
 * bracket only reaches one of them.
 */
export function vesaPattern(size: 75 | 100 | 200): [number, number][] {
  if (size !== 75 && size !== 100 && size !== 200) {
    throw new Error(`vesaPattern takes 75, 100 or 200 (mm between holes), not ${size}`);
  }
  return grid(2, 2, size, size);
}

// ---------------------------------------------------------------------------
// Drawing in the plane. The arithmetic every placed feature otherwise repeats
// by hand: a point some distance along an edge, where two edges meet, a line
// moved sideways by a wall thickness, the convex outline through a few
// points. Pure arithmetic on numbers the script already has — a script runs
// before the kernel does, so nothing here can ask the built part where an
// edge ended up; list_entities and check_fit are the measured route for that.
// ---------------------------------------------------------------------------

/** A straight line in the XY plane through two points, with a direction. */
export class Line2d {
  constructor(
    readonly from: [number, number],
    readonly to: [number, number],
  ) {
    if (Math.hypot(to[0] - from[0], to[1] - from[1]) < 1e-9) {
      throw new Error("a line needs two distinct points");
    }
  }

  /** Unit direction from `from` toward `to`. */
  direction(): [number, number] {
    const dx = this.to[0] - this.from[0], dy = this.to[1] - this.from[1];
    const len = Math.hypot(dx, dy);
    return [dx / len, dy / len];
  }

  /** Unit normal, the direction turned a quarter turn anticlockwise: left of travel. */
  normal(): [number, number] {
    const [dx, dy] = this.direction();
    return [-dy, dx];
  }

  /** The point `distance` mm along the line from `from`; negative goes back. */
  pointAt(distance: number): [number, number] {
    const [dx, dy] = this.direction();
    return [this.from[0] + dx * distance, this.from[1] + dy * distance];
  }

  /** Length of the segment `from` to `to`. */
  length(): number {
    return Math.hypot(this.to[0] - this.from[0], this.to[1] - this.from[1]);
  }

  /**
   * The same line moved sideways by `distance`, to the left of its travel;
   * negative moves it right. A wall's inner face from its outer one, the
   * edge of a band from its centreline.
   */
  offset(distance: number): Line2d {
    const [nx, ny] = this.normal();
    return new Line2d(
      [this.from[0] + nx * distance, this.from[1] + ny * distance],
      [this.to[0] + nx * distance, this.to[1] + ny * distance],
    );
  }

  /**
   * Where this line crosses `other`, extended as far as needed in both
   * directions. Throws when they are parallel, which is the answer in that
   * case rather than a point far away.
   */
  meet(other: Line2d): [number, number] {
    const [ax, ay] = this.from, [bx, by] = this.to;
    const [cx, cy] = other.from, [dx, dy] = other.to;
    const denominator = (bx - ax) * (dy - cy) - (by - ay) * (dx - cx);
    if (Math.abs(denominator) < 1e-12) {
      throw new Error("the two lines are parallel and never meet");
    }
    const t = ((cx - ax) * (dy - cy) - (cy - ay) * (dx - cx)) / denominator;
    return [ax + t * (bx - ax), ay + t * (by - ay)];
  }

  /** The line's y at a given x, for a line that is not vertical. */
  yAt(x: number): number {
    const [dx, dy] = this.direction();
    if (Math.abs(dx) < 1e-12) throw new Error("a vertical line has no single y at an x");
    return this.from[1] + ((x - this.from[0]) / dx) * dy;
  }

  /** The line's x at a given y, for a line that is not horizontal. */
  xAt(y: number): number {
    const [dx, dy] = this.direction();
    if (Math.abs(dy) < 1e-12) throw new Error("a horizontal line has no single x at a y");
    return this.from[0] + ((y - this.from[1]) / dy) * dx;
  }
}

/** A line through two points, or from a point in a direction at an angle in degrees. */
export function line2d(from: [number, number], to: [number, number]): Line2d;

export function line2d(from: [number, number], angleDegrees: number): Line2d;

export function line2d(from: [number, number], toOrAngle: [number, number] | number): Line2d {
  if (typeof toOrAngle === "number") {
    const a = (toOrAngle * Math.PI) / 180;
    return new Line2d(from, [from[0] + Math.cos(a), from[1] + Math.sin(a)]);
  }
  return new Line2d(from, toOrAngle);
}

/**
 * An outline stepped inward by `by` mm, as a section: the inside of a wall.
 * Any section will do: corners, arcs, curves, one closed `{ fit }`.
 *
 * - An arc stays an arc and a fitted curve one curve; never offset the
 *   points yourself.
 * - Where the outline turns inward (an L, a notch, a step) the inset keeps
 *   the corner, `by / cos(turn / 2)` from the outline's: the wall thickens
 *   into the valley.
 * - An inset that splits, vanishes or comes nearer than `by` is refused with
 *   the distance that fits. Inset once by the sum, never an inset of an
 *   inset.
 * - A lofted wall is `loft`'s `wall` and a turned wall `revolve`'s, not a
 *   loft or revolve of insets.
 *
 * @example
 *     // a 60 × 40 tray, 1.6 mm walls and a 2 mm floor
 *     const outline = [{ at: [-30, -20], round: 6 }, { at: [30, -20], round: 6 }, { at: [30, 20], round: 6 }, { at: [-30, 20], round: 6 }];
 *     return extrude(outline, 20).cut(extrude(inset(outline, 1.6), 20).at(0, 0, 2));
 *
 * @remarks
 * The kernel offsets the curve rather than a script offsetting points, which
 * folds in every valley narrower than the wall and hands the kernel an
 * outline that crosses itself. The loops the offset would make are removed.
 * The result is measured before it is used: every point of it against the
 * outline, held to `by` except at an inward corner, where the two offsets
 * meet on the bisector and the wall is thicker by exactly that much. A
 * refusal says which way the kernel's answer failed and where, in the
 * section's coordinates, and names a smaller distance only when one was
 * measured to build.
 */
export function inset(outline: SectionEntry[], by: number): SectionEntry[] {
  if (!(typeof by === "number" && Number.isFinite(by) && by > 0)) {
    throw new Error(`inset steps an outline inward by a distance in mm, more than 0; got ${JSON.stringify(by)}. To step it outward, outset(outline, by)`);
  }
  const drawn = checkSection(outline, "an inset outline", "inset([[-10, -10], [10, -10], [10, 10], [-10, 10]], 1.6)");
  return [{ inset: drawn, by }];
}

/**
 * An outline stepped outward by `by` mm, as a section: a rim, a skirt or a
 * lid an even distance all round. Any section will do, as for `inset`.
 *
 * - An outward corner stays a corner, `by / cos(turn / 2)` from the
 *   outline's. Where the rim should go round it, round the outline's corner.
 * - A slot or hollow closes up from each side: one narrower than twice `by`
 *   fills in, and an outset that would leave a hole behind a closed neck is
 *   refused with the distance that fits.
 * - Step once by the sum, never an outset of an outset.
 *
 * @example
 *     // a lid that slips over a 60 × 40 tray, 0.2 mm clear of it, 1.6 mm walls
 *     const tray = [{ at: [-30, -20], round: 6 }, { at: [30, -20], round: 6 }, { at: [30, 20], round: 6 }, { at: [-30, 20], round: 6 }];
 *     return extrude(outset(tray, 1.8), 12).cut(extrude(outset(tray, 0.2), 12).at(0, 0, -1.6));
 *
 * @remarks
 * The kernel offsets the curve and measures every point of the result against
 * the outline, as it does for `inset`.
 */
export function outset(outline: SectionEntry[], by: number): SectionEntry[] {
  if (!(typeof by === "number" && Number.isFinite(by) && by > 0)) {
    throw new Error(`outset steps an outline outward by a distance in mm, more than 0; got ${JSON.stringify(by)}. To step it inward, inset(outline, by)`);
  }
  const drawn = checkSection(outline, "an outset outline", "outset([[-10, -10], [10, -10], [10, 10], [-10, 10]], 1.6)");
  return [{ outset: drawn, by }];
}

/**
 * The convex outline through a set of points, anticlockwise, ready for
 * `extrude`. What a fan, a flare or a gusset is: "the shape that joins these
 * corners", with the convexity `extrude` demands guaranteed by construction
 * rather than checked after. Points inside the hull are dropped; three
 * distinct points that are not collinear are the least it accepts.
 */
export function hull(points: [number, number][]): [number, number][] {
  const unique = points
    .map(([x, y]): [number, number] => [x, y])
    .sort((a, b) => a[0] - b[0] || a[1] - b[1])
    .filter((p, i, all) => i === 0 || Math.hypot(p[0] - all[i - 1][0], p[1] - all[i - 1][1]) > 1e-9);
  if (unique.length < 3) throw new Error("a hull needs at least three distinct points");
  const cross = (o: [number, number], a: [number, number], b: [number, number]) =>
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
  const lower: [number, number][] = [];
  for (const p of unique) {
    while (lower.length >= 2 && cross(lower[lower.length - 2], lower[lower.length - 1], p) <= 1e-9) lower.pop();
    lower.push(p);
  }
  const upper: [number, number][] = [];
  for (const p of [...unique].reverse()) {
    while (upper.length >= 2 && cross(upper[upper.length - 2], upper[upper.length - 1], p) <= 1e-9) upper.pop();
    upper.push(p);
  }
  const outline = [...lower.slice(0, -1), ...upper.slice(0, -1)];
  if (outline.length < 3) throw new Error("the points are collinear; a hull needs an area");
  return outline;
}
