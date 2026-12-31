import { isObject, spelled, unknownKeys } from "../selectors";
import { Frame, boxFaces, capFaces, capHull, extrudeFaces, frame, outlineOf, type Arc, type HullPart, type LocalFace } from "./frames";
import { Group, refuseGroupAsSolid } from "./group";
import { askHole, drawnAsHole, roundPrimitive, sizeHole } from "./holes";
import { checkSection, revolve, type SectionEntry, type SectionPoint } from "./section";
import { EdgeSelection, VertexSelection, describeArgument } from "./selections";
import { Shape } from "./shape";
import { DEG, type V3 } from "./text-layout";
import { type BoolOptions } from "./types";

function split(args: (Shape | BoolOptions)[]): {
  shapes: Shape[];
  opts: BoolOptions;
} {
  const shapes: Shape[] = [];
  let opts: BoolOptions = {};
  for (const a of args as unknown[]) {
    if (a instanceof Shape) shapes.push(a);
    else if (a instanceof Group) {
      throw refuseGroupAsSolid(a, "union, cut and intersect");
    } else if (a instanceof EdgeSelection || a instanceof VertexSelection) {
      const what = a instanceof EdgeSelection ? "an edge selection" : "a corner selection";
      const treat = a instanceof EdgeSelection ? ".edges(…).fillet(r) or .chamfer(d)" : ".vertices(…).fillet(r) or .chamfer(d)";
      throw new Error(
        `union, cut and intersect take shapes and an optional { blend: r }; this argument is ${what}, ` +
          `not a shape. To round or bevel those edges, treat the selection itself: ${treat}. ` +
          `To combine the part, pass the shape (base), not its selection (base.edges(…)).`,
      );
    } else if (typeof a !== "object" || a === null || Array.isArray(a)) {
      throw new Error(
        `union, cut and intersect take shapes and an optional { blend: r }; one argument is ${describeArgument(a)}.`,
      );
    } else opts = { ...opts, ...(a as BoolOptions) };
  }
  requireBlend(opts.blend);
  return { shapes, opts };
}

/** Refuses a blend that is no radius; the kernel took one below zero for none, and said nothing. */
function requireBlend(blend: unknown): void {
  if (blend === undefined || blend === null) return;
  const below = "a radius below zero rounds nothing, and a sharp seam is `blend` left out";
  const mistake = sizeMistake([blend], "any") ?? ((blend as number) < 0 ? below : undefined);
  if (mistake) {
    throw new Error(`blend takes the radius in mm the seam is rounded to: union(a, b, { blend: 3 }). Got { blend: ${describeArgument(blend)} }: ${mistake}.`);
  }
}

/** What is wrong with a call's sizes, in the words of the mistake that usually makes them so. */
function sizeMistake(sizes: unknown[], least: "above zero" | "not zero" | "any"): string | undefined {
  if (sizes.some((size) => size !== undefined && typeof size !== "number")) {
    return "each is one plain number, and an array or an object of sizes is the OpenSCAD form";
  }
  if (sizes.some((size) => size === undefined)) return "undefined is an argument left out, or a name that was never set";
  if (sizes.some((size) => Number.isNaN(size))) return "NaN is usually arithmetic on a name that is undefined";
  if (sizes.some((size) => !Number.isFinite(size))) return "a size is a finite number";
  if (least === "above zero" && sizes.some((size) => (size as number) <= 0)) return "a size of zero or less makes no solid";
  if (least === "not zero" && sizes.some((size) => size === 0)) {
    return "a size of zero makes no solid, and a plate is a box with a small thickness";
  }
  return undefined;
}

/** Refuses a call whose sizes are not numbers the kernel can build from, quoting the call back. */
function requireSizes(call: string, takes: string, sizes: unknown[], least: "above zero" | "not zero" | "any"): void {
  const mistake = sizeMistake(sizes, least);
  if (mistake) throw new Error(`${takes}. Got ${call}(${sizes.map(describeArgument).join(", ")}): ${mistake}.`);
}

// ---------------------------------------------------------------------------
// Primitives. Every one is centred on the origin — place it with `.at()`.
// ---------------------------------------------------------------------------

/** A rectangular block with the given full extents, centred on the origin. */
export function box(x: number, y: number, z: number): Shape {
  requireSizes("box", "box takes three full sizes in mm: box(x, y, z)", [x, y, z], "not zero");
  const corners: V3[] = [-1, 1].flatMap((i) => [-1, 1].flatMap((j) => [-1, 1].map((k) => [(i * x) / 2, (j * y) / 2, (k * z) / 2] as V3)));
  return Shape.withFaces(new Shape(() => ({ op: "cuboid", size: { x, y, z } }), []), "box", boxFaces(x, y, z), [{ points: corners }]);
}

/** A ball of radius `r` — a radius, like every other primitive here. */
export function sphere(r: number): Shape {
  requireSizes("sphere", "sphere takes one radius in mm, above zero: sphere(r)", [r], "above zero");
  return Shape.withFaces(new Shape(() => ({ op: "sphere", r }), []), "sphere", [], [{ ball: { centre: [0, 0, 0], axes: [[r, 0, 0], [0, r, 0], [0, 0, r]] } }]);
}

/**
 * A cylinder along Z with the given radius and full height.
 *
 * Centred like every primitive, in Z as well: `cylinder(3, 20)` runs from
 * z = -10 to z = +10, so a hole through a part that stands on z = 0 is placed
 * at the middle of its own length, not at the face it enters. `holeFor()` does
 * that arithmetic, and overshoots both ends.
 */
export function cylinder(r: number, h: number): Shape {
  requireSizes("cylinder", "cylinder takes a radius and a full height in mm, both above zero: cylinder(r, h)", [r, h], "above zero");
  return roundPrimitive(Shape.withFaces(new Shape(() => ({ op: "cylinder", r, h }), []), "cylinder", capFaces(r, r, h), capHull(r, r, h)), r);
}

/**
 * A ring: a circle of radius `minor` swept round Z at radius `major`, with
 * `minor < major`. Both are radii: a 2 mm cord O-ring on a 20 mm ID is
 * `torus(20 / 2 + 2 / 2, 2 / 2)`. `sweep` in degrees, from +X anticlockwise,
 * makes part of a ring.
 */
export function torus(
  major: number,
  minor: number,
  options: { sweep?: number } = {},
): Shape {
  if (!(major > 0) || !(minor > 0)) throw new Error("torus radii must be positive");
  if (minor >= major) {
    throw new Error(
      `a torus with minor radius ${minor} and major radius ${major} passes through its own axis; keep minor < major`,
    );
  }
  const sweep = options.sweep ?? 360;
  if (!(sweep > 0) || sweep > 360) {
    throw new Error(`a torus sweep of ${sweep} degrees is not an arc; give more than 0 and at most 360`);
  }
  // The arc starts at +X and turns anticlockwise, like every other angle here.
  const ends: LocalFace[] = [];
  if (sweep < 360) {
    const at = sweep * DEG;
    const rim = (c: V3, u: V3): Arc => ({ centre: c, u, v: [0, 0, minor], from: 0, sweep: 2 * Math.PI });
    ends.push({ origin: [major, 0, 0], normal: [0, -1, 0], outline: outlineOf([], [rim([major, 0, 0], [minor, 0, 0])]) });
    const c: V3 = [major * Math.cos(at), major * Math.sin(at), 0];
    ends.push({ origin: c, normal: [-Math.sin(at), Math.cos(at), 0], outline: outlineOf([], [rim(c, [minor * Math.cos(at), minor * Math.sin(at), 0])]) });
  }
  const tube: HullPart = { ball: { centre: [0, 0, 0], axes: [[minor, 0, 0], [0, minor, 0], [0, 0, minor]] } };
  const centreLine: HullPart = { arc: { centre: [0, 0, 0], u: [major, 0, 0], v: [0, major, 0], from: 0, sweep: sweep * DEG } };
  return Shape.withFaces(new Shape(() => ({ op: "torus", major, minor, sweep }), []), "torus", ends, [{ sum: [centreLine, tube] }]);
}

/**
 * A cone or truncated cone along Z, centred on the origin like every other
 * primitive: `r1` at the bottom, `r2` at the top.
 *
 * A cone *is* a revolved triangle, which is why this is four lines rather than
 * a kernel primitive. `cone(r, 0, h)` is a point; `cone(r, r, h)` is a cylinder
 * built the long way round, and `cylinder()` is the one to use for that.
 */
export function cone(r1: number, r2: number, h: number): Shape {
  requireSizes("cone", "cone takes its bottom radius, its top radius and its height in mm: cone(r1, r2, h)", [r1, r2, h], "any");
  if (r1 < 0 || r2 < 0) throw new Error("cone radii must be >= 0");
  if (r1 === 0 && r2 === 0) throw new Error("a cone needs at least one non-zero radius");
  if (h <= 0) throw new Error("cone height must be positive");
  // Anticlockwise in (radius, z), and the two zero-radius cases drop the
  // degenerate point rather than emitting a repeated one.
  const section: SectionPoint[] = [[0, -h / 2]];
  if (r1 > 0) section.push([r1, -h / 2]);
  if (r2 > 0) section.push([r2, h / 2]);
  section.push([0, h / 2]);
  return roundPrimitive(Shape.withFaces(revolve(section), "cone", capFaces(r1, r2, h), capHull(r1, r2, h)), ...[r1, r2].filter((r) => r > 0));
}

/**
 * A countersink cutter for a screw head: the frustum a drill leaves, sized by
 * the head diameter and the included angle.
 *
 * 90° is the ISO metric countersink and the default here; 82° is the imperial
 * one. The cutter is returned positioned so its wide end sits at z = 0 — cut it
 * where the hole breaks out, `.at(x, y, faceZ)`.
 */
export function countersink(head: number | string, includedAngle = 90): Shape {
  // A thread designation looks the size up rather than making the caller carry
  // it: `countersink("M5")` is the same call with the number it stands for.
  const sized = typeof head === "string" ? sizeHole(head, "countersink") : undefined;
  const headDia = sized ? sized.drawn : (head as number);
  if (headDia <= 0) throw new Error("countersink head diameter must be positive");
  if (includedAngle <= 0 || includedAngle >= 180) {
    throw new Error("countersink included angle must be between 0 and 180 degrees");
  }
  // The cone's half-angle is half the included angle, so the depth follows from
  // the head radius: depth = r / tan(half).
  const r = headDia / 2;
  const slope = Math.tan((includedAngle / 2) * (Math.PI / 180));
  const depth = r / slope;

  // Built 0.5 mm taller than the countersink actually is, and widened along its
  // own taper to match, so the tool crosses the face instead of ending exactly
  // on it. A cutter coplanar with the surface it cuts leaves a zero-thickness
  // sliver: here it cost the rim entirely — OCCT merged the cone's flat top
  // into the face and the rim stopped being an edge the cut had generated.
  // The section at z = 0 still has radius r, so the visible countersink is the
  // size the drawing calls for.
  const over = 0.5;
  const cutter = cone(0, r + over * slope, depth + over);
  if (sized) drawnAsHole(cutter, askHole(sized, { asNumber: false, check: { thread: head as string, kind: "countersink", sideways: false } }));
  return cutter.at(0, 0, over - (depth + over) / 2);
}

/** A point in an extruded outline: `[x, y]`, in the plane the shape is drawn on. */
export type OutlinePoint = [number, number];

/** A 2D region for {@link extrude}: one closed `outer` boundary and optional `holes` strictly inside it. */
export interface ExtrudeRegion {
  /** Closed outer boundary in XY (`SectionEntry[]`). */
  outer: SectionEntry[];
  /** Closed cutout loops strictly inside `outer` and disjoint from each other. */
  holes?: SectionEntry[][];
}

/**
 * A closed outline in XY, or `{ outer, holes }`, with a thickness along Z. It is
 * centred on the origin in Z; the outline places it in X and Y.
 *
 * - `on` is the plane the outline is drawn on, so nothing is turned afterwards:
 *   `"XZ"` is seen from the front, x to the right and z up, its thickness along y;
 *   `"YZ"` is seen from the right, y to the right and z up, its thickness along x;
 *   a frame is any other, a slope or a part's face: `{ on: lid.face("top") }`.
 *   The solid is centred on that plane, half each side.
 * - `holes` lie strictly inside `outer`, apart.
 * - `draft` leans the walls in by that many degrees going up, for a convex
 *   polygon with no `holes`; fillet after.
 *
 * @example
 *     // 60 × 40 plate with a central Ø10 circular hole cut in 2D before extruding
 *     const outer = [[-30, -20], [30, -20], [30, 20], [-30, 20]];
 *     const bore = [[5, 0], { through: [0, 5] }, [-5, 0], { through: [0, -5] }];
 *     return extrude({ outer, holes: [bore] }, 4);
 * @example extrude([[0, 0], [20, 0], [20, 4], [4, 4], [4, 30], [0, 30]], 15, { on: "XZ" })  // an L bracket, 15 mm wide along y
 *
 * @remarks
 * On an upright plane `draft` leans the walls in towards the viewer.
 *
 * The drawn counterpart of `revolve`: a plate outline, a cam blank, an
 * L-bracket. Cutting holes in 2D avoids coplanar boolean imprints and keeps
 * cylindrical hole walls selectable via `faces({ surface: "cylinder" })`.
 */
export function extrude(
  profile: SectionEntry[] | ExtrudeRegion,
  height: number,
  options: { on?: "XY" | "XZ" | "YZ" | Frame; draft?: number } = {},
): Shape {
  const unread = unknownKeys(options as Record<string, unknown>, ["draft", "on"], (key, value) =>
    ["plane", "from", "side", "view"].includes(key)
      ? spelled("on", planeMeant(value) ?? value)
      : ["axis", "along", "direction"].includes(key)
        ? spelled("on", planeAcross(value))
        : undefined,
  );
  if (unread) throw new Error(`extrude's options object ${unread}; its keys are \`on\`, the plane the outline is drawn on, and \`draft\`.`);
  const plane = options.on === undefined ? undefined : drawingPlane(options.on);
  let outer: SectionEntry[];
  let holes: SectionEntry[][] = [];
  if (isObject(profile) && !(profile instanceof Shape)) {
    const unknown = unknownKeys(profile as Record<string, unknown>, ["outer", "holes"], (key, value) =>
      ["profile", "outline", "boundary"].includes(key)
        ? spelled("outer", value)
        : ["hole", "cutouts", "cutout", "inner"].includes(key)
          ? spelled("holes", value)
          : undefined,
    );
    if (unknown) {
      throw new Error(`extrude({ outer, holes }, height) region ${unknown}; its keys are \`outer\` and \`holes\`.`);
    }
    const region = profile as { outer?: unknown; holes?: unknown };
    if (!Array.isArray(region.outer)) {
      throw new Error(
        `extrude({ outer, holes }, height) requires \`outer\` to be a section entry list; got ${describeArgument(region.outer)}.`,
      );
    }
    outer = region.outer as SectionEntry[];
    if (region.holes !== undefined) {
      if (!Array.isArray(region.holes)) {
        throw new Error(
          `extrude({ outer, holes }, height) requires \`holes\` to be a list of section profiles (e.g. [hole1, hole2]); got ${describeArgument(region.holes)}.`,
        );
      }
      holes = region.holes as SectionEntry[][];
    }
  } else {
    outer = profile as SectionEntry[];
  }
  for (const outline of [outer, ...holes]) refuseNamedPoints(outline, options.on);
  const drawn = checkSection(outer, "an extrude outline", "extrude([[-5, -5], [5, -5], [5, 5], [-5, 5]], 2)");
  const drawnHoles = holes.map((hole, i) => {
    if (Array.isArray(hole) && hole.length === 2 && hole.every((n) => typeof n === "number")) {
      throw new Error(
        `extrude({ outer, holes }, height): \`holes\` must be a list of section profiles (e.g. holes: [hole]); entry ${i} looks like a single point [${hole.join(", ")}].`,
      );
    }
    return checkSection(hole, `extrude hole ${i + 1}`, "extrude({ outer, holes: [[[-2, -2], [2, -2], [2, 2], [-2, 2]]] }, 2)");
  });
  if (!(height > 0)) throw new Error("extrude height must be positive");
  const draft = options.draft ?? 0;
  if (Math.abs(draft) >= 90) throw new Error("draft must be between -90 and 90 degrees");
  if (drawnHoles.length > 0 && draft !== 0) {
    throw new Error(
      `extrude with holes does not support draft (got draft ${draft}°); extrude without draft and cut tapered pockets separately, or omit draft.`,
    );
  }
  const faces = extrudeFaces(outer, height, draft);
  const ends = draft === 0 ? faces.slice(0, 2).map((f) => f.outline) : [];
  const hull = ends.length === 2 && ends.every((o) => o) ? ends.flatMap((o) => [{ points: o!.points }, ...o!.arcs.map((arc) => ({ arc }))]) : undefined;
  const solid = Shape.withFaces(
    new Shape(
      () => ({
        op: "extrude",
        profile: drawn,
        ...(drawnHoles.length > 0 ? { holes: drawnHoles } : {}),
        height,
        draft,
      }),
      [],
    ),
    "extrude",
    faces,
    hull,
  );
  return plane ? solid.in(plane) : solid;
}

const PLANE_FRAMES = {
  XY: () => frame(),
  XZ: () => frame().facing("front"),
  YZ: () => frame().facing("right"),
};
type PlaneName = keyof typeof PLANE_FRAMES;

/** Other spellings of a plane. CAD languages give the side words different planes, so they are answered, not read. */
const PLANES_MEANT = new Map<string, PlaneName>([
  ...["xy", "yx", "top", "bottom"].map((name) => [name, "XY"] as const),
  ...["xz", "zx", "front", "back"].map((name) => [name, "XZ"] as const),
  ...["yz", "zy", "left", "right"].map((name) => [name, "YZ"] as const),
]);

function planeMeant(value: unknown): PlaneName | undefined {
  return typeof value === "string" ? PLANES_MEANT.get(value.toLowerCase()) : undefined;
}

/** The plane square to an axis: an outline drawn on it is extruded along that axis. */
function planeAcross(axis: unknown): PlaneName | undefined {
  const across = new Map<string, PlaneName>([["x", "YZ"], ["y", "XZ"], ["z", "XY"]]);
  return typeof axis === "string" ? across.get(axis.toLowerCase().replace(/^[+-]/, "")) : undefined;
}

/** A point written `{ y: 0, z: 40 }` names the plane it is drawn on, so the refusal gives that plane back. */
function refuseNamedPoints(outline: unknown, on: "XY" | "XZ" | "YZ" | Frame | undefined): void {
  const found = new Set<string>();
  let writable = true;
  const paired = (value: unknown): unknown => {
    if (typeof value === "function") writable = false;
    if (Array.isArray(value)) return value.map(paired);
    if (!isObject(value)) return value;
    const axes = Object.keys(value).sort().join("");
    if (["xy", "xz", "yz"].includes(axes)) {
      found.add(axes);
      return [value[axes[0]], value[axes[1]]];
    }
    return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, paired(inner)]));
  };
  const rewritten = paired(outline);
  const [axes, another] = found;
  if (axes === undefined) return;
  const pair = `[${axes[0]}, ${axes[1]}]`;
  const plane = axes.toUpperCase();
  const write = writable && another === undefined ? `Write ${JSON.stringify(rewritten)}` : `Write each point as ${pair}`;
  const where =
    on instanceof Frame
      ? ", in the frame's own x and y"
      : plane === (on ?? "XY")
        ? ""
        : ` with { on: "${plane}" }, which draws the outline in ${axes[0]} and ${axes[1]}, so nothing is turned afterwards`;
  throw new Error(`an extrude outline's point is a pair, ${pair}. ${write}${where}.`);
}

function drawingPlane(on: "XY" | "XZ" | "YZ" | Frame): Frame {
  if (on instanceof Frame) return on;
  if (typeof on === "string" && Object.hasOwn(PLANE_FRAMES, on)) return PLANE_FRAMES[on]();
  const meant = planeMeant(on);
  throw new Error(
    `extrude's \`on\` is the plane the outline is drawn on: "XY", "XZ" (x right, z up), "YZ" (y right, z up), or a frame such as part.face("top"); got ${describeArgument(on)}.${meant ? ` Write { on: "${meant}" }.` : ""}`,
  );
}

/**
 * A regular polygon prism along Z, first corner on +X: hex stock, a square
 * drive. `size` is across the corners unless `{ across: "flats" }`, which is
 * how hex bar and spanners are sized.
 */
export function ngon(
  sides: number,
  size: number,
  height: number,
  options: { across?: "corners" | "flats"; draft?: number } = {},
): Shape {
  if (!Number.isInteger(sides) || sides < 3) {
    throw new Error(`ngon needs at least 3 whole sides; got ${sides}`);
  }
  if (!(size > 0)) throw new Error("ngon size must be positive");
  const across = options.across ?? "corners";
  // Across the flats, the polygon touches its inscribed circle: the corners
  // stand out by 1 / cos(pi / n).
  const radius =
    across === "flats" ? size / 2 / Math.cos(Math.PI / sides) : size / 2;
  // Anticlockwise, first corner on +X. A flat lands on -Y for even side counts,
  // which is how a hex nut sits on a drawing.
  const profile: OutlinePoint[] = Array.from({ length: sides }, (_, i) => {
    const a = (i / sides) * Math.PI * 2;
    return [Math.cos(a) * radius, Math.sin(a) * radius];
  });
  return extrude(profile, height, { draft: options.draft });
}

/**
 * Fuse every shape given into one solid.
 *
 * `union(a, b, { blend: 3 })` rounds the seam the join creates by 3 mm, which
 * is a fillet in the exact backend. Two solids that meet *exactly* on a face
 * abort the kernel when the union is blended, at any radius — overlap them
 * instead, and see the `gotchas` document before reaching for a blend.
 */
export function union(...args: (Shape | BoolOptions)[]): Shape {
  const { shapes, opts } = split(args);
  const joined = new Shape(
    (children) => ({ op: "union", children, blend: opts.blend ?? 0 }),
    shapes,
  );
  // A blend pushes the surface out near its seams, so a blended union's size is not its parts'.
  return opts.blend ? Shape.mergingAnchors(joined, shapes) : Shape.joined(joined, shapes);
}

/** Keep only the volume every one of these shapes occupies. */
export function intersect(...args: (Shape | BoolOptions)[]): Shape {
  const { shapes, opts } = split(args);
  return Shape.mergingAnchors(
    new Shape((children) => ({ op: "intersection", children, blend: opts.blend ?? 0 }), shapes),
    shapes,
  );
}

// ---------------------------------------------------------------------------
// Helpers that exist because everyone writes them anyway
// ---------------------------------------------------------------------------

/**
 * Copies of `shape` at every point, unioned together. Each copy's anchors
 * are numbered in the order of `points`: `"top"` is `"top-0"`, `"top-1"`, ….
 */
export function repeat(shape: Shape, points: [number, number, number?][]): Shape {
  return union(...points.map(([x, y, z], index) => Shape.numberingAnchors(shape.at(x, y, z ?? 0), index)));
}

/**
 * A centred `cols` x `rows` grid of points. `dx` and `dy` are the
 * centre-to-centre pitch, not the span: `grid(3, 1, 20, 0)` is x = -20, 0, 20.
 *
 * @remarks
 * In a 2 x 2 pattern pitch and span are the same number, which is how reading
 * it as span builds a watertight part of the wrong size.
 */
export function grid(
  cols: number,
  rows: number,
  dx: number,
  dy: number,
): [number, number][] {
  const out: [number, number][] = [];
  for (let i = 0; i < cols; i++) {
    for (let j = 0; j < rows; j++) {
      out.push([(i - (cols - 1) / 2) * dx, (j - (rows - 1) / 2) * dy]);
    }
  }
  return out;
}

/** How a bolt circle is placed relative to the centrelines. */
export interface PolarOptions {
  /** Angle of the first point, in degrees anticlockwise from +X. Default 0. */
  start?: number;
  /**
   * Turn the circle half a step so no point sits on a centreline, as flange
   * standards (ASME B16.5) place bolt holes.
   */
  straddle?: boolean;
}

/**
 * `count` points spaced evenly around a circle of `radius`, as `[x, y]` for
 * `repeat`: a bolt circle,
 * `repeat(holeFor("M6", 8, { through: true }), polar(6, 40))`.
 */
export function polar(
  count: number,
  radius: number,
  options: PolarOptions = {},
): [number, number][] {
  if (!Number.isInteger(count) || count <= 0) {
    throw new Error("polar count must be a positive integer, e.g. polar(4, 60)");
  }
  if (!Number.isFinite(radius)) {
    throw new Error("polar radius must be a number in millimetres");
  }
  const step = 360 / count;
  const start = (options.start ?? 0) + (options.straddle ? step / 2 : 0);
  return Array.from({ length: count }, (_, i) => {
    const radians = ((start + i * step) * Math.PI) / 180;
    return [Math.cos(radians) * radius, Math.sin(radians) * radius];
  });
}

/**
 * `count` copies of `shape` spun evenly about an axis through the origin and
 * unioned: for a feature that must turn with its position, like a flute round
 * a knob. Place the shape once at its radius, then `around(flute, 12)`.
 */
export function around(
  shape: Shape,
  count: number,
  axis: "x" | "y" | "z" = "z",
): Shape {
  if (!Number.isInteger(count) || count <= 0) {
    throw new Error("around count must be a positive integer, e.g. around(slot, 4)");
  }
  // The first copy is the shape itself, not a rotation by zero: an identity
  // transform in the graph is a node the kernel still has to evaluate, and it
  // makes the result differ from the same pattern written out by hand.
  return union(
    ...Array.from({ length: count }, (_, i) =>
      i === 0 ? shape : shape.rotate(axis, (i * 360) / count),
    ),
  );
}

export { requireSizes, split };
