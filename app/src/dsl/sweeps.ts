import { cylinder, sphere, torus, union } from "./primitives";
import { checkSection, isPair, type SectionEntry } from "./section";
import { Shape } from "./shape";

/** A point on a routed path: `[x, y, z]`. */
export type PathPoint = [number, number, number];

/**
 * A helical path for `pipe` and `sweep`: a spring, a coil, a spiral horn.
 * Axis +Z, centred on the origin: it starts at `[radius, 0, -height / 2]`.
 *
 * - Give `turns` or `height` (= `pitch * turns`), not both.
 * - `endRadius` varies the radius linearly (a conical helix); `hand: "left"`
 *   reverses the default right-handed winding.
 * - A screw thread is `threadedRod` or `threadedHole`, not a sweep.
 *
 * @example pipe({ helix: { radius: 10, pitch: 4, turns: 5 } }, 1.5)  // a spring
 *
 * @remarks
 * Right-handed turns anticlockwise seen from above as it rises, like a
 * standard thread. The kernel sweeps a curve fitted to the exact helix and
 * refuses a fit more than 0.0001 mm off; it also refuses a pitch so tight the
 * turns collide and a radius so small the section crosses the axis, naming the
 * limit. Build time is about 0.2 s a turn for a round wire.
 */
export interface HelixPath {
  helix: {
    radius: number;
    pitch: number;
    turns?: number;
    height?: number;
    endRadius?: number;
    hand?: "right" | "left";
  };
}

/**
 * A smooth path for `pipe` and `sweep` through at least three points, in
 * order: a hose, a cable, a handle. The section starts perpendicular to it at
 * the first point. A bend tighter than the section is refused, naming where:
 * spread the points there.
 *
 * @remarks
 * One exact cubic B-spline parameterised by chord length, with no curvature at
 * its ends: the same rule as `{ spline }` in a section.
 */
export interface SplinePath {
  spline: PathPoint[];
}

function splineSpine(path: SplinePath, fn: string): { x: number; y: number; z: number }[] {
  if (!Array.isArray(path.spline) || path.spline.length < 3) {
    throw new Error(`a ${fn} spline path needs at least 3 [x, y, z] points to curve through`);
  }
  if (!path.spline.every((p) => Array.isArray(p) && p.length === 3 && p.every(Number.isFinite))) {
    throw new Error(`every point of a ${fn} spline path is [x, y, z]`);
  }
  return path.spline.map(([x, y, z]) => ({ x, y, z }));
}

/** Options shared by `pipe` and `sweep`. */
export interface SweepOptions {
  /** Centreline bend radius at every corner of a path of points. */
  bend?: number;
  /**
   * The section's size at the end relative to the start, above 0: `0.2` ends
   * at a fifth. For a point, end on something small like `0.05`.
   *
   * @remarks
   * Scaled about the path, linearly in length (in turn angle on a helix, the
   * same thing unless `endRadius` narrows it). A tapered part is B-rep only.
   */
  taper?: number;
}

/** Check a `{ helix }` path and lower it to the graph's helix. */
function helixSpine(path: HelixPath, fn: string): Record<string, unknown> {
  const h = path.helix;
  if (!h || typeof h !== "object") {
    throw new Error(`${fn} takes a path of [x, y, z] points or { helix: { radius, pitch, turns } }`);
  }
  if (!(h.radius > 0) || !(h.pitch > 0)) {
    throw new Error(`a ${fn} helix needs a positive radius and pitch; got radius ${h.radius}, pitch ${h.pitch}`);
  }
  if ((h.turns === undefined) === (h.height === undefined)) {
    throw new Error(`a ${fn} helix takes turns or height (= pitch * turns), exactly one of them`);
  }
  const turns = h.turns ?? (h.height as number) / h.pitch;
  if (!(turns > 0)) throw new Error(`a ${fn} helix needs a positive number of turns; got ${turns}`);
  if (h.endRadius !== undefined && !(h.endRadius > 0)) {
    throw new Error(`a ${fn} helix endRadius must be positive; got ${h.endRadius}`);
  }
  if (h.hand !== undefined && h.hand !== "right" && h.hand !== "left") {
    throw new Error(`a ${fn} helix hand is "right" or "left"; got ${JSON.stringify(h.hand)}`);
  }
  return {
    radius: h.radius,
    pitch: h.pitch,
    turns,
    ...(h.endRadius !== undefined && h.endRadius !== h.radius ? { endRadius: h.endRadius } : {}),
    ...(h.hand === "left" ? { hand: "left" } : {}),
  };
}

function checkTaper(taper: number, fn: string): number {
  if (!(taper > 0) || !Number.isFinite(taper)) {
    throw new Error(
      `a ${fn} taper of ${taper} is not a scale: it is the section's size at the end relative to the start, and must be more than 0 — end on a small scale such as 0.05 for a point`,
    );
  }
  return taper;
}

// Vector arithmetic for `pipe`. Deliberately not exported: every export is a
// name every part sees, and `add`, `cross` and `unit` are names a part would
// plausibly want for itself.
const sub = (a: PathPoint, b: PathPoint): PathPoint => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];

const dot = (a: PathPoint, b: PathPoint) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

const cross = (a: PathPoint, b: PathPoint): PathPoint => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];

const norm = (a: PathPoint) => Math.hypot(a[0], a[1], a[2]);

const scale3 = (a: PathPoint, k: number): PathPoint => [a[0] * k, a[1] * k, a[2] * k];

const add = (a: PathPoint, b: PathPoint): PathPoint => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];

const unit = (a: PathPoint): PathPoint => scale3(a, 1 / norm(a));

const degrees = (radians: number) => (radians * 180) / Math.PI;

/** Turn a shape built along +Z so its axis lies along `axis`. */
function alignZ(shape: Shape, axis: PathPoint): Shape {
  const perpendicular = cross([0, 0, 1], axis);
  if (norm(perpendicular) < 1e-12) {
    return axis[2] > 0 ? shape : shape.rotate("x", 180);
  }
  const angle = Math.acos(Math.min(1, Math.max(-1, axis[2])));
  const [x, y, z] = unit(perpendicular);
  return shape.rotate({ x, y, z }, degrees(angle));
}

/** Where `alignZ` sends +X, which is where a swept arc starts. */
function alignedX(axis: PathPoint): PathPoint {
  const perpendicular = cross([0, 0, 1], axis);
  if (norm(perpendicular) < 1e-12) return [1, 0, 0];
  const k = unit(perpendicular);
  const angle = Math.acos(Math.min(1, Math.max(-1, axis[2])));
  // Rodrigues, applied to +X.
  const v: PathPoint = [1, 0, 0];
  return add(
    add(scale3(v, Math.cos(angle)), scale3(cross(k, v), Math.sin(angle))),
    scale3(k, dot(k, v) * (1 - Math.cos(angle))),
  );
}

/**
 * A round tube of `diameter` along a path of points, a `HelixPath` or a
 * `SplinePath`: hydraulic line, hose, wire, spring. Another profile is `sweep`.
 *
 * - `bend` is the centreline bend radius at every corner. Without it corners
 *   are filled with a ball: fine for clearance, not a makeable tube.
 * - `taper` along a path of points needs a `bend`.
 *
 * @example pipe([[0, 0, 0], [40, 0, 0], [40, 30, 0]], 6, { bend: 10 })
 *
 * @remarks
 * A routed tube is exact: runs are cylinders and bends partial tori, trimmed
 * back to their tangent points. The ball in a square corner cannot taper,
 * which is why a tapered path needs its bends.
 */
export function pipe(
  points: PathPoint[] | HelixPath | SplinePath,
  diameter: number,
  options: SweepOptions = {},
): Shape {
  if (!(diameter > 0)) throw new Error("pipe diameter must be positive");
  const r = diameter / 2;
  const bend = options.bend ?? 0;
  if (bend < 0) throw new Error("pipe bend radius must be positive");
  const taper = checkTaper(options.taper ?? 1, "pipe");
  if (!Array.isArray(points)) {
    const tapered = taper !== 1 ? { taper } : {};
    if ("spline" in points) {
      if (bend > 0) throw new Error("a spline pipe has no corners to bend; drop the bend option");
      const spline = splineSpine(points, "pipe");
      return new Shape(() => ({ op: "sweep", circle: r, spline, ...tapered }), []);
    }
    if (bend > 0) throw new Error("a helical pipe has no corners to bend; drop the bend option");
    const helix = helixSpine(points, "pipe");
    return new Shape(() => ({ op: "sweep", circle: r, helix, ...tapered }), []);
  }
  if (points.length < 2) throw new Error("a pipe needs at least 2 path points");
  if (taper !== 1) {
    return new Shape(() => ({
      op: "sweep",
      circle: r,
      path: points.map(([x, y, z]) => ({ x, y, z })),
      ...(bend > 0 ? { bend } : {}),
      taper,
    }), []);
  }

  const legs: PathPoint[] = points.map(([x, y, z]) => [x, y, z]);
  for (let i = 0; i < legs.length - 1; i++) {
    if (norm(sub(legs[i + 1], legs[i])) < 1e-9) {
      throw new Error(`pipe path points ${i} and ${i + 1} are the same point`);
    }
  }

  // Every corner is resolved first, because a bend shortens the two runs that
  // meet at it, and only then is the chain assembled in path order.
  const from: PathPoint[] = legs.map((p) => p);
  const to: PathPoint[] = legs.map((_, i) => legs[Math.min(i + 1, legs.length - 1)]);
  const corner: (Shape | undefined)[] = legs.map(() => undefined);

  for (let i = 1; i < legs.length - 1; i++) {
    const u = unit(sub(legs[i], legs[i - 1]));
    const v = unit(sub(legs[i + 1], legs[i]));
    const turn = Math.acos(Math.min(1, Math.max(-1, dot(u, v))));
    if (turn < 1e-9) continue; // collinear: no corner to fill
    if (Math.PI - turn < 1e-9) {
      throw new Error(`the pipe path doubles back on itself at point ${i}`);
    }
    if (bend === 0) {
      corner[i] = sphere(r).at(legs[i][0], legs[i][1], legs[i][2]);
      continue;
    }

    const tangent = bend * Math.tan(turn / 2);
    const before = norm(sub(legs[i], legs[i - 1]));
    const after = norm(sub(legs[i + 1], legs[i]));
    if (tangent > before - 1e-9 || tangent > after - 1e-9) {
      // The largest radius the shorter of the two runs can carry, named rather
      // than left to the reader.
      const most = (Math.min(before, after) / Math.tan(turn / 2)).toFixed(2);
      throw new Error(
        `a bend radius of ${bend} does not fit at path point ${i}: it needs ${tangent.toFixed(2)} mm of straight either side. The most this corner takes is about ${most} mm`,
      );
    }

    to[i - 1] = sub(legs[i], scale3(u, tangent));
    from[i] = add(legs[i], scale3(v, tangent));

    const axis = unit(cross(u, v));
    const centre = add(legs[i], scale3(unit(sub(v, u)), bend / Math.cos(turn / 2)));
    const start = unit(sub(to[i - 1], centre));
    // The arc starts at the aligned +X, so the torus is spun about its own axis
    // first to put that where the run leaves off.
    const x0 = alignedX(axis);
    const spin = Math.atan2(dot(cross(x0, start), axis), dot(x0, start));
    corner[i] = alignZ(
      torus(bend, r, { sweep: degrees(turn) }).rotate("z", degrees(spin)),
      axis,
    ).at(centre[0], centre[1], centre[2]);
  }

  // Run, corner, run, corner — in path order, so every piece being fused
  // touches what is already there. Fusing the corners first builds a compound
  // of solids that do not meet, and OCCT hangs or dies on the boolean that
  // finally bridges them; three bends was enough to segfault the worker.
  const parts: Shape[] = [];
  for (let i = 0; i < legs.length - 1; i++) {
    const a = from[i];
    const b = to[i];
    const d = sub(b, a);
    const len = norm(d);
    if (len > 1e-9) {
      const mid = scale3(add(a, b), 0.5);
      parts.push(alignZ(cylinder(r, len), unit(d)).at(mid[0], mid[1], mid[2]));
    }
    const joint = corner[i + 1];
    if (joint) parts.push(joint);
  }

  return union(...parts);
}

/**
 * One loft section, lying flat at height `z`: an `outline` (a list of
 * `SectionEntry` — corners, arcs, curves), or, for the first or last section
 * only, a single `point: [x, y]` the wall closes onto — the tip of a vase or
 * a spire.
 */
export interface LoftSection {
  /** Height of the plane this section lies in. */
  z: number;
  /** Corners and curve entries, anticlockwise, first corner not repeated. */
  outline?: SectionEntry[];
  /** An apex in place of an outline, first or last section only. */
  point?: [number, number];
}

/**
 * Skin a solid through two or more `LoftSection`s at rising `z`. Walls are
 * ruled (straight between sections) unless `smooth: true`.
 *
 * - Walls pair section edges by index, so every outline needs the same edge
 *   count: a straight edge, arc or curve is one, a rounded corner adds one.
 *   A circle lofted to a square is four arcs between four corners.
 * - Listing an outline rotated twists the wall; the kernel never untwists it.
 * - `wall: t` makes a shell `t` mm thick inward from `{ fit }` sections: a
 *   vase, not a loft minus a loft. `wall: { thickness, bottom: "closed" }`
 *   gives it a floor, `top: "closed"` a lid.
 * - List each `{ fit }` section's points from the same start, same way round.
 *
 * @example loft([{ z: 0, outline: [[-10, -10], [10, -10], [10, 10], [-10, 10]] }, { z: 30, point: [0, 0] }])  // a pyramid
 * @example
 *     // a vase 80 tall with a 1.6 mm wall and a floor
 *     const ring = (r) => Array.from({ length: 120 }, (_, i) => [r * Math.cos(i * Math.PI / 60), r * Math.sin(i * Math.PI / 60)]);
 *     return loft([0, 40, 80].map((z) => ({ z, outline: [{ fit: ring(30 + z / 4), tolerance: 0.01 }] })), { smooth: true, wall: { thickness: 1.6, bottom: "closed" } });
 *
 * @remarks
 * A two-section ruled loft of an outline and its inset is the solid a drafted
 * extrude builds. A ruled loft through three or more sections reports
 * `facet_sag_mm`, how far its flat facets lie from the smooth loft: banding
 * in a render; add sections where it is large, or use `smooth: true`. A
 * walled loft reports `loft_wall_mm: { min, max }`. A smooth loft is measured against the sections' bounding
 * box and refused if it bulges past. A square lofted to itself a quarter turn
 * on is a bar twisting 90° (examples/fusion360/untriangle-v3.js).
 *
 * Facet sag is measured both ways and falls with the square of the section
 * spacing: a 180 mm shade through 41 sections measured 0.14 mm and showed
 * faint lines at 768 px.
 *
 * Fitted sections over the same number of points are fitted on one shared
 * knot vector, point `i` at the same parameter in every section, so a smooth
 * loft is one low-pole surface and a ruled one a face per stretch.
 *
 * A wall is the built outside stepped inward along its own normal (a
 * sideways inset of a sloped wall is only `t · cos(slope)` thick), at any
 * lean, with the inside skinned on the outside's parameters so the two stay
 * `t` apart between sections too. A wall more than 5 % off `t` anywhere is
 * refused, naming where, as is an outline turning tighter than the wall. An
 * open end on a wall that nearly lies flat is a knife edge, because the ring
 * is cut level: close that end, or end the loft where the wall is steeper.
 */
export function loft(
  sections: LoftSection[],
  options: {
    smooth?: boolean;
    wall?: WallSpec;
  } = {},
): Shape {
  if (!Array.isArray(sections) || sections.length < 2) {
    throw new Error("a loft needs at least 2 sections, each { z, outline }");
  }
  const allCorners = sections.every(
    (s) => Array.isArray(s?.outline) && s.outline.every((entry) => Array.isArray(entry)),
  );
  const drawn: (SectionEntry[] | undefined)[] = [];
  for (const [i, section] of sections.entries()) {
    if (!section || !Number.isFinite(section.z)) {
      throw new Error(`loft section ${i} must be { z: number, outline: [[x, y], ...] } or { z: number, point: [x, y] }`);
    }
    if ((section.outline === undefined) === (section.point === undefined)) {
      throw new Error(`loft section ${i} takes an outline or a point, exactly one: { z, outline: [[x, y], ...] } or { z, point: [x, y] }`);
    }
    if (section.point !== undefined) {
      if (!isPair(section.point)) throw new Error(`loft section ${i}'s point is [x, y]`);
      if (i !== 0 && i !== sections.length - 1) {
        throw new Error(`loft section ${i} is a point, but only the first or last section may be one`);
      }
    } else {
      drawn[i] = checkSection(section.outline as SectionEntry[], `loft section ${i}'s outline`, "[[-5, -5], [5, -5], [5, 5], [-5, 5]]");
    }
    if (i > 0 && section.z <= sections[i - 1].z) {
      throw new Error(
        `loft sections must rise strictly: section ${i} is at z = ${section.z}, below or level with section ${i - 1} at z = ${sections[i - 1].z}`,
      );
    }
    if (allCorners && section.outline!.length !== sections[0].outline!.length) {
      throw new Error(
        `loft sections must all have the same number of outline points, because walls pair vertices by index: section ${i} has ${section.outline!.length}, section 0 has ${sections[0].outline!.length}. Repeat a vertex (a collinear point is allowed) to make the counts match`,
      );
    }
  }
  const smooth = options.smooth ?? false;
  const wall = loftWall(options.wall);
  return new Shape(() => ({
    op: "loft",
    sections: sections.map(({ z, point }, i) => (point !== undefined ? { z, point } : { outline: drawn[i], z })),
    ...(smooth ? { smooth } : {}),
    ...(wall ? { wall } : {}),
  }), []);
}

function loftWall(wall: WallSpec | undefined): { thickness: number; bottom?: "closed"; top?: "closed" } | undefined {
  const spec = wallSpec(wall, "a loft's wall");
  if (!spec) return undefined;
  return {
    thickness: spec.thickness,
    ...(spec.bottom ? {} : { bottom: "closed" as const }),
    ...(spec.top ? {} : { top: "closed" as const }),
  };
}

/** A wall for `loft` and `revolve`: a thickness, or one with each end open (the default) or closed. */
export type WallSpec = number | { thickness: number; bottom?: "open" | "closed"; top?: "open" | "closed" };

/** `wall` checked, with `bottom` and `top` true where that end is open. */
function wallSpec(wall: WallSpec | undefined, whose: string): { thickness: number; bottom: boolean; top: boolean } | undefined {
  if (wall === undefined) return undefined;
  const spec = typeof wall === "number" ? { thickness: wall } : wall;
  if (!spec || typeof spec !== "object" || !(Number.isFinite(spec.thickness) && spec.thickness > 0)) {
    throw new Error(`${whose} is a thickness in mm, or { thickness, bottom: "open" | "closed", top: "open" | "closed" }; got ${JSON.stringify(wall)}`);
  }
  const extra = Object.keys(spec).filter((key) => !["thickness", "bottom", "top"].includes(key));
  if (extra.length > 0) {
    throw new Error(`${whose} takes thickness, bottom and top; ${extra.join(", ")} is not one of them`);
  }
  const out = { thickness: spec.thickness, bottom: true, top: true };
  for (const end of ["bottom", "top"] as const) {
    const value = spec[end];
    if (value === undefined || value === "open") continue;
    if (value !== "closed") {
      throw new Error(`${whose}'s ${end} is "open" (the default) or "closed" (a floor or lid as thick as the wall); got ${JSON.stringify(value)}`);
    }
    out[end] = false;
  }
  return out;
}

/**
 * Sweep a `SectionEntry` profile along a path of points, a `HelixPath` or a
 * `SplinePath`: `pipe` with any section. A round one stays a `pipe`.
 *
 * - The profile starts perpendicular to the path, its +Y as near global +Z as
 *   the path allows; on a helix its +X points away from the axis.
 * - A path of points that turns needs `bend`, which must fit the legs and
 *   clear the profile's own extent.
 *
 * @example sweep([[-2, -1], [2, -1], [2, 1], [-2, 1]], [[0, 0, 0], [0, 0, 20], [30, 0, 20]], { bend: 8 })
 *
 * @remarks
 * A path of points is what a bender or router follows: runs joined by tangent
 * arcs. An authored section has no ball to fill a square corner, hence the
 * required `bend`. On a helix the profile keeps its attitude to the axis all
 * the way up: a square wire coil, a thread-like ridge.
 */
export function sweep(
  profile: SectionEntry[],
  path: PathPoint[] | HelixPath | SplinePath,
  options: SweepOptions = {},
): Shape {
  const drawnProfile = checkSection(profile, "a sweep profile", "[[-2, -1], [2, -1], [2, 1], [-2, 1]]");
  const bend = options.bend ?? 0;
  if (bend < 0) throw new Error("sweep bend radius must be positive");
  const taper = checkTaper(options.taper ?? 1, "sweep");
  const tapered = taper !== 1 ? { taper } : {};
  if (!Array.isArray(path)) {
    if ("spline" in path) {
      if (bend > 0) throw new Error("a spline sweep has no corners to bend; drop the bend option");
      const spline = splineSpine(path, "sweep");
      return new Shape(() => ({ op: "sweep", profile: drawnProfile, spline, ...tapered }), []);
    }
    if (bend > 0) throw new Error("a helical sweep has no corners to bend; drop the bend option");
    const helix = helixSpine(path, "sweep");
    return new Shape(() => ({ op: "sweep", profile: drawnProfile, helix, ...tapered }), []);
  }
  if (path.length < 2) {
    throw new Error("a sweep path needs at least 2 points, or { helix: { radius, pitch, turns } }, or { spline: [[x, y, z], ...] }");
  }
  return new Shape(() => ({
    op: "sweep",
    profile: drawnProfile,
    path: path.map(([x, y, z]) => ({ x, y, z })),
    ...(bend > 0 ? { bend } : {}),
    ...tapered,
  }), []);
}

export { helixSpine, splineSpine, wallSpec };
