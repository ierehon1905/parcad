import { drawnOn, refuseNamedPoints, strayKeys } from "./drawing-plane";
import { type Frame } from "./frames";
import { checkSection, type SectionEntry } from "./section";
import { Shape } from "./shape";
import { helixSpine, splineSpine, type HelixPath, type PathPoint, type SplinePath } from "./sweeps";

/** Which pieces a `trim` keeps; the tool decides which two words apply. */
export type TrimKeep =
  /** Inside a solid tool. */
  | "inside"
  /** Outside a solid tool. */
  | "outside"
  /** The side of a plane its normal points to. */
  | "above"
  /** The side of a plane its normal points away from. */
  | "below"
  /** A surface tool's normal side. */
  | "front"
  /** The other side of a surface tool. */
  | "back";

function trimBy(
  shape: Shape,
  tool: Shape | { plane: { point: PathPoint; normal: PathPoint } },
  keep: TrimKeep | "both",
): Shape {
  if (tool instanceof Shape) {
    return Shape.keepingAnchors(new Shape(([child, cutter]) => ({ op: "trim", child, tool: cutter, keep }), [shape, tool]), shape);
  }
  const plane = (tool as { plane?: { point?: unknown; normal?: unknown } })?.plane;
  const triple = (v: unknown) => Array.isArray(v) && v.length === 3 && v.every((c) => typeof c === "number" && Number.isFinite(c));
  if (!plane || !triple(plane.point) || !triple(plane.normal) || (plane.normal as number[]).every((c) => c === 0)) {
    throw new Error("a trim tool is a shape, or { plane: { point: [x, y, z], normal: [x, y, z] } } with a non-zero normal");
  }
  if (keep === "inside" || keep === "outside" || keep === "front" || keep === "back") {
    throw new Error(`a plane has two sides: keep "above" (where its normal points) or "below", not ${JSON.stringify(keep)}`);
  }
  const [px, py, pz] = plane.point as number[];
  const [nx, ny, nz] = plane.normal as number[];
  return Shape.keepingAnchors(
    new Shape(([child]) => ({ op: "trim", child, plane: { point: { x: px, y: py, z: pz }, normal: { x: nx, y: ny, z: nz } }, keep }), [shape]),
    shape,
  );
}

/**
 * Options every surface-making function takes. The curve is a list of
 * `SectionEntry`, open unless `closed: true`.
 *
 * - An open curve runs from its first entry to its last, and both are
 *   corners `[x, y]`: `[[0, 0], { through: [10, 5] }, [20, 0]]`.
 * - Or it is one `{ fit }` or `{ spline }` alone, which then runs open
 *   through its points from the first to the last.
 * - A closed curve is a section, as `extrude` takes, and makes a tube open at
 *   both ends. A full circle is two arcs between two corners.
 * - `inset` is refused in an open curve.
 */
export interface CurveOptions {
  /** `true`: the curve closes back to its start. Default `false`. */
  closed?: boolean;
}

function checkCurve(curve: SectionEntry[], closed: boolean, what: string): SectionEntry[] {
  if (typeof closed !== "boolean") throw new Error(`${what}: closed is true or false; got ${JSON.stringify(closed)}`);
  return closed
    ? checkSection(curve, what, "[[-5, -5], [5, -5], [5, 5], [-5, 5]]")
    : checkSection(curve, what, "[[0, 0], { through: [10, 5] }, [20, 0]]", true);
}

function curveOptions(options: object, allowed: string[], fn: string) {
  const extra = Object.keys(options ?? {}).filter((k) => !allowed.includes(k));
  if (extra.length) throw new Error(`${fn} takes ${allowed.join(", ")}; ${extra.join(", ")} is not an option`);
}

/**
 * A surface: a curve in the XY plane extruded `height` mm along Z, centred
 * on z = 0. Fusion's surface Extrude.
 *
 * - The curve is open unless `closed: true` (see `CurveOptions`).
 * - The normal is to the right of the curve's travel, seen from +Z.
 * - `on` is the plane the curve is drawn on, as in `extrude`.
 * - A surface has area and free edges, no volume; `.thicken(t)` makes it a
 *   solid.
 *
 * @example
 *     // an L-shaped sheet, 30 + 20 long and 40 tall: 2000 mm²
 *     return surfaceExtrude([[0, 0], [30, 0], [30, 20]], 40);
 * @example surfaceExtrude([[0, 0], { spline: [[10, 6], [20, -6]] }, [30, 0]], 40)  // a wavy sheet
 */
export function surfaceExtrude(
  curve: SectionEntry[],
  height: number,
  options: CurveOptions & { on?: "XY" | "XZ" | "YZ" | Frame } = {},
): Shape {
  const stray = strayKeys(options, ["on", "closed"], "surfaceExtrude");
  if (stray) throw new Error(stray);
  const closed = options.closed ?? false;
  refuseNamedPoints(curve, options.on, "a surfaceExtrude curve");
  const drawn = checkCurve(curve, closed, "surfaceExtrude curve");
  if (!(typeof height === "number" && Number.isFinite(height) && height > 0)) {
    throw new Error(`surfaceExtrude height is a positive length in mm; got ${JSON.stringify(height)}`);
  }
  const sheet = new Shape(() => ({ op: "surface_extrude", curve: drawn, ...(closed ? { closed } : {}), height }), []);
  return drawnOn(sheet, options.on, "surfaceExtrude");
}

/**
 * A surface: a curve in the (radius, z) plane revolved about Z. Fusion's
 * surface Revolve: a dome from a quarter arc, a shade from a line.
 *
 * - Points are `[radius, z]`, radius >= 0. The curve is open unless
 *   `closed: true` (see `CurveOptions`).
 * - `degrees` (default 360) revolves part of a turn, anticlockwise from +X.
 * - The normal is to the right of the curve's travel: a curve drawn upward
 *   faces outward.
 *
 * @example
 *     // a radius-40 dome, open at its rim: 2π · 40² = 10,053 mm²
 *     return surfaceRevolve([[40, 0], { through: [40 * Math.SQRT1_2, 40 * Math.SQRT1_2] }, [0, 40]]);
 */
export function surfaceRevolve(curve: SectionEntry[], options: CurveOptions & { degrees?: number } = {}): Shape {
  curveOptions(options, ["closed", "degrees"], "surfaceRevolve");
  const closed = options.closed ?? false;
  const degrees = options.degrees ?? 360;
  if (!(typeof degrees === "number" && degrees > 0 && degrees <= 360)) {
    throw new Error(`surfaceRevolve degrees is more than 0 and at most 360; got ${JSON.stringify(degrees)}`);
  }
  const drawn = checkCurve(curve, closed, "surfaceRevolve curve");
  if (drawn.some((entry) => Array.isArray(entry) && entry[0] < 0)) {
    throw new Error("surfaceRevolve curve radii must be >= 0; a curve that crosses the axis sweeps through itself");
  }
  return new Shape(
    () => ({ op: "surface_revolve", curve: drawn, ...(closed ? { closed } : {}), ...(degrees !== 360 ? { degrees } : {}) }),
    [],
  );
}

/** One curve of a `surfaceLoft`, lying flat at height `z`. */
export interface LoftCurve {
  /** Height of the plane the curve lies in. */
  z: number;
  /** The curve, open unless the loft is `closed` (see `CurveOptions`). */
  curve: SectionEntry[];
}

/**
 * A surface through two or more `LoftCurve`s at rising `z`: Fusion's surface
 * Loft, for a sheet, blade or shade that stays open. Ruled between curves
 * unless `smooth: true`.
 *
 * - Curves are open unless `closed: true`, which makes a tube open at both
 *   ends (see `CurveOptions`).
 * - Pieces pair by index, as in `loft`: every curve needs the same count.
 * - For curves from points, give each curve one `{ fit }` over the same
 *   number of points, listed from the same end (or, closed, the same start
 *   and the same way round). Point `i` then lies on one line of the surface.
 * - A surface has no volume; `.thicken(t)` makes it a printable solid.
 *
 * @example
 *     // a 60° strip of a radius-40 cylinder, 40 tall: 40 · π/3 · 40 = 1676 mm²
 *     const arc = (r) => Array.from({ length: 12 }, (_, i) => {
 *       const a = (Math.PI / 3) * (i / 11) - Math.PI / 6;
 *       return [r * Math.cos(a), r * Math.sin(a)];
 *     });
 *     return surfaceLoft([
 *       { z: 0, curve: [{ fit: arc(40), tolerance: 0.01 }] },
 *       { z: 40, curve: [{ fit: arc(40), tolerance: 0.01 }] },
 *     ], { smooth: true });
 * @example surfaceLoft([{ z: 0, curve: [[-20, 0], [20, 0]] }, { z: 30, curve: [[-20, 0], [20, 0]] }]).thicken(2)  // 2400 mm³
 *
 * @remarks
 * Fitted curves over the same number of points are skinned on one shared
 * knot vector with one parameter per point, which keeps the surface light
 * enough to thicken; the fit's worst distance from its points is reported as
 * `deviation_mm`. A smooth loft is held to the curves' bounding box. This is
 * the path for generated sections, such as a reaction-diffusion profile
 * tweened and flared.
 */
export function surfaceLoft(sections: LoftCurve[], options: CurveOptions & { smooth?: boolean } = {}): Shape {
  curveOptions(options, ["closed", "smooth"], "surfaceLoft");
  if (!Array.isArray(sections) || sections.length < 2) {
    throw new Error("a surface loft needs at least 2 curves, each { z, curve }");
  }
  const closed = options.closed ?? false;
  const smooth = options.smooth ?? false;
  const drawn = sections.map((section, i) => {
    if (!section || !Number.isFinite(section.z) || !Array.isArray(section.curve)) {
      throw new Error(`surfaceLoft curve ${i} must be { z: number, curve: [...] }`);
    }
    const extra = Object.keys(section).filter((k) => k !== "z" && k !== "curve");
    if (extra.length) throw new Error(`surfaceLoft curve ${i} is { z, curve }; ${extra.join(", ")} is not part of it`);
    if (i > 0 && section.z <= sections[i - 1].z) {
      throw new Error(`surfaceLoft curves must rise strictly: curve ${i} is at z = ${section.z}, below or level with curve ${i - 1} at z = ${sections[i - 1].z}`);
    }
    return { curve: checkCurve(section.curve, closed, `surfaceLoft curve ${i}`), z: section.z };
  });
  return new Shape(
    () => ({ op: "surface_loft", sections: drawn, ...(closed ? { closed } : {}), ...(smooth ? { smooth } : {}) }),
    [],
  );
}

/**
 * A surface: a curve swept along a path. Fusion's surface Sweep.
 *
 * - The path is what `sweep` takes: points (`bend` rounds every corner),
 *   `{ helix: { radius, pitch, turns } }` or `{ spline: [[x, y, z], ...] }`.
 * - The curve is drawn in the plane square to the path's start, as `sweep`
 *   draws its profile, and is open unless `closed: true`.
 * - The normal is to the right of the curve's travel in that plane.
 *
 * @example
 *     // a ribbon 10 wide along a path 30 + π/2 · 10 + 20 long: 657 mm²
 *     return surfaceSweep([[-5, 0], [5, 0]], [[0, 0, 0], [0, 0, 40], [30, 0, 40]], { bend: 10 });
 */
export function surfaceSweep(
  curve: SectionEntry[],
  path: PathPoint[] | HelixPath | SplinePath,
  options: CurveOptions & { bend?: number } = {},
): Shape {
  curveOptions(options, ["closed", "bend"], "surfaceSweep");
  const closed = options.closed ?? false;
  const drawn = checkCurve(curve, closed, "surfaceSweep curve");
  const bend = options.bend ?? 0;
  if (!(bend >= 0)) throw new Error("surfaceSweep bend radius must be positive");
  const head = { op: "surface_sweep", curve: drawn, ...(closed ? { closed } : {}) };
  if (!Array.isArray(path)) {
    if (bend > 0) throw new Error("a helical or spline sweep has no corners to bend; drop the bend option");
    if ("spline" in path) {
      const spline = splineSpine(path, "surfaceSweep");
      return new Shape(() => ({ ...head, spline }), []);
    }
    const helix = helixSpine(path, "surfaceSweep");
    return new Shape(() => ({ ...head, helix }), []);
  }
  if (path.length < 2) {
    throw new Error("a surfaceSweep path needs at least 2 points, or { helix: { radius, pitch, turns } }, or { spline: [[x, y, z], ...] }");
  }
  return new Shape(
    () => ({ ...head, path: path.map(([x, y, z]) => ({ x, y, z })), ...(bend > 0 ? { bend } : {}) }),
    [],
  );
}

/**
 * Surfaces sewn into one along the edges they share: Fusion's Stitch. A
 * result with no free edge left is a solid.
 *
 * - The report's `kind` says `solid` only when the shell measured closed;
 *   otherwise `kind: "surface"`, its opening in `surface.free_edge_length_mm`.
 * - Edges closer than `tolerance` (default 0.01 mm, at most 0.5) are joined.
 * - `solid: true` refuses a result that does not close, listing its free
 *   edges: the way to insist on a watertight part.
 *
 * @example
 *     // four sides and two patches: a closed 20 mm cube, 8000 mm³
 *     const sides = surfaceExtrude([[-10, -10], [10, -10], [10, 10], [-10, 10]], 20, { closed: true });
 *     const top = sides.edges({ role: "boundary", at: { z: "max" } }).patch();
 *     const bottom = sides.edges({ role: "boundary", at: { z: "min" } }).patch();
 *     return stitchSurfaces(sides, top, bottom, { solid: true });
 */
export function stitchSurfaces(...args: (Shape | { tolerance?: number; solid?: boolean })[]): Shape {
  const shapes: Shape[] = [];
  let options: { tolerance?: number; solid?: boolean } = {};
  for (const a of args) {
    if (a instanceof Shape) shapes.push(a);
    else if (a && typeof a === "object") options = { ...options, ...a };
    else throw new Error(`stitchSurfaces takes surfaces and one { tolerance, solid }; got ${JSON.stringify(a)}`);
  }
  curveOptions(options, ["tolerance", "solid"], "stitchSurfaces");
  if (shapes.length === 0) throw new Error("stitchSurfaces needs at least one surface");
  const tolerance = options.tolerance ?? 0.01;
  if (!(typeof tolerance === "number" && tolerance > 0 && tolerance <= 0.5)) {
    throw new Error(`stitchSurfaces tolerance is the widest gap sewn shut, more than 0 and at most 0.5 mm; got ${JSON.stringify(tolerance)}`);
  }
  const solid = options.solid ?? false;
  return new Shape((children) => ({ op: "stitch", children, tolerance, ...(solid ? { solid } : {}) }), shapes);
}

export { trimBy };
