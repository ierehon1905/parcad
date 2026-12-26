import { isObject } from "../selectors";
import { aimFrame } from "./frame-ergonomics";
import { type FrameRefAst, frameToAst, hasFaceProvenance, symbolicRefusal } from "./frame-ref";
import { editDistance } from "./modules";
import { isPair, type SectionEntry } from "./section";
import { describeArgument } from "./selections";
import { Shape } from "./shape";
import { DEG, cross3, type V3, unit3 } from "./text-layout";
import { type AimOptions, type AxisDirection } from "./types";

// ---------------------------------------------------------------------------
// Frames: a place and three directions, read off the shapes the script made.
// ---------------------------------------------------------------------------

/** One of a frame's own directions in its plane. */
export type FrameAxis = "+x" | "-x" | "+y" | "-y";

/** Which way a face points now: an axis, its word (`"top"` is `"+z"`, `"front"` is `"-y"`), or a vector. */
export type FaceDirection = AxisDirection | "top" | "bottom" | "front" | "back" | "left" | "right" | [number, number, number];

/** One of a frame's own axes, for `frame.reach`: the whole line, so no sign. */
export type FrameLine = "x" | "y" | "z";

/** Another frame read in a frame's own coordinates, from `frame.toLocal(other)`: numbers to read, never a place for `.in()`. */
export interface LocalFrame {
  /** Always `true`: these numbers are in another frame's coordinates, which is what tells them from a `Frame`. */
  readonly local: true;
  /** The other frame's origin along this frame's x, y and z, in mm. */
  readonly origin: [number, number, number];
  /** Its x, y and z as unit vectors in this frame's axes. */
  readonly x: [number, number, number];
  readonly y: [number, number, number];
  readonly z: [number, number, number];
}

type M3 = [V3, V3, V3];

/** An arc of a face's boundary, `centre + cos a · u + sin a · v` for `a` from `from` over `sweep` radians. */
type Arc = { centre: V3; u: V3; v: V3; from: number; sweep: number };

/** A face's boundary: its corners and its arcs. */
type Outline = { points: V3[]; arcs: Arc[] };

/** A flat face of a primitive, in the primitive's own coordinates. */
type LocalFace = { origin: V3; normal: V3; outline?: Outline };

/**
 * A piece of a shape's convex hull, enough to read its exact size along any
 * direction: corners, arcs, an ellipsoid (a sphere scaled), or the Minkowski
 * sum of pieces (a torus is its centre circle summed with its tube's ball).
 */
type HullPart = { points: V3[] } | { arc: Arc } | { ball: { centre: V3; axes: M3 } } | { sum: HullPart[] };

/** A frame a script named on a shape ({@link Shape.anchor}), in the shape's own coordinates; its axes are a stretch's images, made unit when read. */
type LocalAnchor = { origin: V3; x: V3; y: V3; z: V3 };

/** A shape's anchors by name, each with every copy a union met: one copy reads, several are refused when read. */
type Anchors = Record<string, LocalAnchor[]>;

/**
 * Where a shape's own coordinates have gone (world = m · p + t), the flat
 * faces and hull it was made with, if the script knows them, and the anchors
 * declared on it or carried to it.
 */
type Site = { m: M3; t: V3; faces?: LocalFace[]; hull?: HullPart[]; made?: string; anchors?: Anchors };

const WORLD_SITE: Site = {
  m: [
    [1, 0, 0],
    [0, 1, 0],
    [0, 0, 1],
  ],
  t: [0, 0, 0],
};

const FACE_WORDS: Record<string, AxisDirection> = { top: "+z", bottom: "-z", front: "-y", back: "+y", left: "-x", right: "+x" };

const AXES: Record<AxisDirection, V3> = { "+x": [1, 0, 0], "-x": [-1, 0, 0], "+y": [0, 1, 0], "-y": [0, -1, 0], "+z": [0, 0, 1], "-z": [0, 0, -1] };

const axisNamed = (name: string): V3 | undefined => (Object.prototype.hasOwnProperty.call(AXES, name) ? AXES[name as AxisDirection] : undefined);

const dot3 = (a: V3, b: V3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

const add3 = (a: V3, b: V3): V3 => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];

const sub3 = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];

const times3 = (a: V3, k: number): V3 => [a[0] * k, a[1] * k, a[2] * k];

const mulMV = (m: M3, v: V3): V3 => [dot3(m[0], v), dot3(m[1], v), dot3(m[2], v)];

const mulMM = (a: M3, b: M3): M3 =>
  [0, 1, 2].map((i) => [0, 1, 2].map((j) => a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j])) as M3;

const column = (m: M3, j: number): V3 => [m[0][j], m[1][j], m[2][j]];

/** `site` moved on by world = m · p + t. */
function moveSite(site: Site, m: M3, t: V3): Site {
  return { ...site, m: mulMM(m, site.m), t: add3(mulMV(m, site.t), t) };
}

/** A site's anchors where they stand in the world: what a shape whose own coordinates are the world's carries. */
function anchorsInWorld(site: Site): Anchors | undefined {
  if (!site.anchors) return undefined;
  const { m, t } = site;
  const placed = (a: LocalAnchor): LocalAnchor => ({ origin: add3(mulMV(m, a.origin), t), x: mulMV(m, a.x), y: mulMV(m, a.y), z: mulMV(m, a.z) });
  return Object.fromEntries(Object.entries(site.anchors).map(([name, copies]) => [name, copies.map(placed)]));
}

/** Anchors merged by name, every copy kept; one frame met twice (a shape in a union twice) is one copy. */
function mergedAnchors(sets: (Anchors | undefined)[]): Anchors | undefined {
  const same = (a: V3, b: V3) => Math.abs(a[0] - b[0]) < 1e-9 && Math.abs(a[1] - b[1]) < 1e-9 && Math.abs(a[2] - b[2]) < 1e-9;
  const merged: Anchors = {};
  for (const set of sets) {
    for (const [name, copies] of Object.entries(set ?? {})) {
      const kept = Object.prototype.hasOwnProperty.call(merged, name) ? merged[name] : (merged[name] = []);
      for (const copy of copies) {
        if (!kept.some((k) => same(k.origin, copy.origin) && same(k.x, copy.x) && same(k.z, copy.z))) kept.push(copy);
      }
    }
  }
  return Object.keys(merged).length ? merged : undefined;
}

/** Anchors standing in the world, in `site`'s own coordinates: the inverse of {@link anchorsInWorld}. */
function anchorsOwnTo(site: Site, world: Anchors | undefined): Anchors | undefined {
  if (!world) return undefined;
  const back = inverse3(site.m);
  const own = (a: LocalAnchor): LocalAnchor => ({ origin: mulMV(back, sub3(a.origin, site.t)), x: mulMV(back, a.x), y: mulMV(back, a.y), z: mulMV(back, a.z) });
  return Object.fromEntries(Object.entries(world).map(([name, copies]) => [name, copies.map(own)]));
}

/** What an anchor may be called: a word, so the reply and a refusal can quote it plainly. */
const ANCHOR_NAME = /^[A-Za-z][A-Za-z0-9_-]*$/;

/** The graph ops that carry their base's anchors, or every operand's: the allow-list {@link Shape.anchor} names. */
const CARRYING_OPS = [
  "translate", "rotate", "mirror", "scale", "place", "define_anchor", "union", "intersection", "difference", "fillet", "chamfer",
  "shell", "trim", "bridge_holes", "teardrop_holes",
];

/** The script's word for a graph op that makes a new shape from others and so carries no anchors. */
const DROPPING_OPS: Record<string, string> = {
  split_at: "splitAt",
  pin: "splitAt",
  mark: "splitAt",
  step_in: "dropIn",
  pocket_for: "dropIn",
  piece: "pieces",
  select_body: "piece",
  patch: "patch",
  stitch: "stitchSurfaces",
  offset_surface: "offsetSurface",
  offset: "offset",
  thicken: "thicken",
};

/** Why an op that moves the surfaces themselves carries no anchors: a frame on a face would be left off it. */
const MOVES_SURFACES: Record<string, string> = {
  offset: "it moves every surface by its distance, so a frame on a face would be left that far off it",
  thicken: "it grows the surface into a solid, so a frame on the surface would be left inside it",
};

/** `names`, the nearest to `wanted` first. */
function byNearness(wanted: string, names: string[]): string[] {
  return names
    .map((name) => ({ name, d: editDistance(wanted.toLowerCase(), name.toLowerCase()) }))
    .sort((a, b) => a.d - b.d || a.name.localeCompare(b.name))
    .map(({ name }) => name);
}

/** `m` inverted, for the own coordinates of a world point: p = m⁻¹ · (world − t). */
function inverse3(m: M3): M3 {
  const rows: M3 = [cross3(m[1], m[2]), cross3(m[2], m[0]), cross3(m[0], m[1])];
  const det = dot3(m[0], rows[0]);
  return [0, 1, 2].map((i) => [0, 1, 2].map((j) => rows[j][i] / det)) as M3;
}

/** Rotation about a unit axis through the origin, right-handed (Rodrigues). */
function rotationMatrix(axis: V3, degrees: number): M3 {
  const [x, y, z] = unit3(axis);
  const c = Math.cos(degrees * DEG);
  const s = Math.sin(degrees * DEG);
  const k = 1 - c;
  return [
    [c + x * x * k, x * y * k - z * s, x * z * k + y * s],
    [y * x * k + z * s, c + y * y * k, y * z * k - x * s],
    [z * x * k - y * s, z * y * k + x * s, c + z * z * k],
  ];
}

/** Reflection in the plane through the origin with normal `n`. */
function reflectionMatrix(n: V3): M3 {
  const u = unit3(n);
  return [0, 1, 2].map((i) => [0, 1, 2].map((j) => (i === j ? 1 : 0) - 2 * u[i] * u[j])) as M3;
}

/** The furthest the outline reaches from `o` along the unit direction `d`. */
function outlineReach(outline: Outline, o: V3, d: V3): number {
  let best = -Infinity;
  for (const p of outline.points) best = Math.max(best, dot3(sub3(p, o), d));
  for (const arc of outline.arcs) {
    const a = dot3(arc.u, d);
    const b = dot3(arc.v, d);
    const base = dot3(sub3(arc.centre, o), d);
    const at = (t: number) => base + a * Math.cos(t) + b * Math.sin(t);
    best = Math.max(best, at(arc.from), at(arc.from + arc.sweep));
    // The arc's peak along d, if the arc passes it.
    const lo = Math.min(arc.from, arc.from + arc.sweep);
    const past = (((Math.atan2(b, a) - lo) % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI);
    if (past <= Math.abs(arc.sweep) + 1e-12) best = Math.max(best, base + Math.hypot(a, b));
  }
  return best;
}

/** How far a hull piece reaches along the unit direction `d`, from the origin. */
function hullReach(part: HullPart, d: V3): number {
  if ("points" in part) return Math.max(...part.points.map((p) => dot3(p, d)));
  if ("arc" in part) return outlineReach({ points: [], arcs: [part.arc] }, [0, 0, 0], d);
  if ("ball" in part) {
    const { centre, axes } = part.ball;
    return dot3(centre, d) + Math.hypot(dot3(column(axes, 0), d), dot3(column(axes, 1), d), dot3(column(axes, 2), d));
  }
  return part.sum.reduce((total, piece) => total + hullReach(piece, d), 0);
}

/** A hull piece moved on by world = m · p + t; a sum moves its first piece and turns the rest. */
function moveHull(part: HullPart, m: M3, t: V3): HullPart {
  const point = (p: V3) => add3(mulMV(m, p), t);
  if ("points" in part) return { points: part.points.map(point) };
  if ("arc" in part) return { arc: { ...part.arc, centre: point(part.arc.centre), u: mulMV(m, part.arc.u), v: mulMV(m, part.arc.v) } };
  if ("ball" in part) return { ball: { centre: point(part.ball.centre), axes: mulMM(m, part.ball.axes) } };
  return { sum: part.sum.map((piece, i) => moveHull(piece, m, i === 0 ? t : [0, 0, 0])) };
}

/** An anchor's sides along each axis: -1, +1, 0 for the shape's own origin, or NaN for its bounding box's middle ("center"). */
const ANCHOR_WORDS: Record<string, [number, number]> = {
  left: [0, -1], right: [0, 1], front: [1, -1], back: [1, 1], bottom: [2, -1], top: [2, 1],
  "-x": [0, -1], "+x": [0, 1], "-y": [1, -1], "+y": [1, 1], "-z": [2, -1], "+z": [2, 1],
};

/** An anchor's side along each axis: "bottom front" is [0, -1, -1], "bottom center" [NaN, NaN, -1]. */
function anchorSides(anchor: unknown): [number, number, number] | string {
  if (typeof anchor !== "string" || !anchor.trim()) return "an anchor is a string of sides, such as \"bottom\" or \"bottom front\"";
  const sides: [number, number, number] = [0, 0, 0];
  let centred = false;
  for (const word of anchor.trim().toLowerCase().split(/\s+/)) {
    if (word === "center" || word === "centre") {
      centred = true;
      continue;
    }
    const side = ANCHOR_WORDS[word];
    if (!side) return `"${word}" is not a side: use top, bottom, front, back, left, right, center, or +x, -z and the like`;
    if (sides[side[0]] !== 0) return `"${anchor}" names two sides along one axis`;
    sides[side[0]] = side[1];
  }
  return centred ? (sides.map((side) => (side === 0 ? Number.NaN : side)) as [number, number, number]) : sides;
}

/** A face's frame from its middle and outward normal: x level and to the right seen from outside, y up the face (CadQuery's rule). */
function faceFrame(origin: V3, z: V3, outline?: Outline): Frame {
  const across = cross3([0, 0, 1], z);
  const x: V3 = Math.hypot(across[0], across[1], across[2]) < 1e-9 ? [1, 0, 0] : unit3(across);
  return new Frame(origin, x, cross3(z, x), z, outline);
}

function isFrameAxis(side: unknown): side is FrameAxis {
  return side === "+x" || side === "-x" || side === "+y" || side === "-y";
}

function frameAxis(side: unknown, frame: Frame): V3 | undefined {
  if (side === "+x") return frame.x;
  if (side === "-x") return times3(frame.x, -1);
  if (side === "+y") return frame.y;
  if (side === "-y") return times3(frame.y, -1);
  return undefined;
}

/**
 * A point and three directions: where `shape.in(frame)` puts a shape. From
 * `shape.face(direction)`, `shape.frame()` or `frame(x, y, z)`.
 *
 * - `origin` is a point, `x`, `y` and `z` unit vectors, all `[x, y, z]` in
 *   world mm; on a face, `z` points out of it and `y` up it.
 * - Each method returns a new frame: `at` moves along the frame's own axes,
 *   `edge` slides to its face's edge, `tilt`, `turn` and `flip` turn it about
 *   its origin.
 * - `frame.at(x, y, z).origin` is that point of the frame in world mm;
 *   `frame.toLocal([x, y, z])` is the way back, a world point in the frame's
 *   own x, y and z, and `frame.reach("y", { z: 40 })` slides it to a world height.
 *
 * @example
 *     // a hole square to a wall leaning 15° back, 25 up its front face
 *     const base = box(60, 40, 5).in(frame(), "bottom");
 *     const wall = box(60, 5, 50).in(base.face("+z").at(0, 12).tilt(15, "+y"), "bottom front");
 *     return base.union(wall).cut(cylinder(2.75, 20).in(wall.face("-y")));
 */
const frameRefs = new WeakMap<Frame, FrameRefAst>();

function symbolicRefOf(f: Frame): FrameRefAst | undefined {
  return frameRefs.get(f);
}

function makeSymbolicFrame(ref: FrameRefAst): Frame {
  const f = new Frame([0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
  frameRefs.set(f, ref);
  return f;
}

export class Frame {
  private readonly _origin: [number, number, number];
  private readonly _x: [number, number, number];
  private readonly _y: [number, number, number];
  private readonly _z: [number, number, number];
  private readonly outline?: Outline;

  /** @internal */
  constructor(
    origin: [number, number, number],
    x: [number, number, number],
    y: [number, number, number],
    z: [number, number, number],
    outline?: Outline,
  ) {
    this._origin = origin;
    this._x = x;
    this._y = y;
    this._z = z;
    this.outline = outline;
  }

  /** The frame's origin `[x, y, z]` in world mm (numeric frames only). */
  get origin(): [number, number, number] {
    if (frameRefs.has(this)) throw symbolicRefusal("frame.origin");
    return this._origin;
  }

  /** The frame's unit X direction `[x, y, z]` in world mm (numeric frames only). */
  get x(): [number, number, number] {
    if (frameRefs.has(this)) throw symbolicRefusal("frame.x");
    return this._x;
  }

  /** The frame's unit Y direction `[x, y, z]` in world mm (numeric frames only). */
  get y(): [number, number, number] {
    if (frameRefs.has(this)) throw symbolicRefusal("frame.y");
    return this._y;
  }

  /** The frame's unit Z direction `[x, y, z]` in world mm (numeric frames only). */
  get z(): [number, number, number] {
    if (frameRefs.has(this)) throw symbolicRefusal("frame.z");
    return this._z;
  }

  /** Moved `x` and `y` along the frame's own x and y, and `z` out along its z. */
  at(x: number, y: number, z = 0): Frame {
    if (![x, y, z].every((n) => typeof n === "number" && Number.isFinite(n))) {
      throw new Error(`a frame's at takes three distances in mm along its own x, y and z: .at(0, 15) or .at(0, 0, 2). Got .at(${[x, y, z].map(describeArgument).join(", ")}).`);
    }
    const sym = frameRefs.get(this);
    if (sym) return makeSymbolicFrame({ kind: "transform", base: sym, at: [x, y, z] });
    const o = add3(add3(add3(this._origin, times3(this._x, x)), times3(this._y, y)), times3(this._z, z));
    return new Frame(o, this._x, this._y, this._z, this.outline);
  }

  /**
   * Slid along its own x or y to the edge of the face it came from, staying
   * in line with where it was: `top.edge("+y")` is the middle of the top's
   * back edge, `top.at(10, 0).edge("+y")` the point 10 mm right of it, and
   * `top.edge("+y").edge("-x")` its back left corner. Works on both primitive
   * face frames and kernel-resolved post-boolean face frames.
   */
  edge(side: FrameAxis): Frame {
    if (!isFrameAxis(side)) {
      throw new Error(`edge takes one of the frame's own sides: "+x", "-x", "+y" or "-y". Got .edge(${describeArgument(side)}).`);
    }
    const sym = frameRefs.get(this);
    if (sym) {
      if (!hasFaceProvenance(sym)) {
        throw new Error(
          `edge slides along the face a frame came from, and this frame has none to slide on: it was tilted, made by frame() or shape.frame(), read from an anchor, or turned with facing(). ` +
            `Take the edge first and tilt after: face("+z").edge("+y").tilt(25, "+y").`,
        );
      }
      return makeSymbolicFrame({ kind: "transform", base: sym, edge: side });
    }
    const d = frameAxis(side, this)!;
    if (!this.outline) {
      throw new Error(
        `edge slides along the face a frame came from, and this frame has none to slide on: it was tilted, made by frame() or shape.frame(), read from an anchor, or comes from a curved outline's extrude. ` +
          `Take the edge first and tilt after: face("+z").edge("+y").tilt(25, "+y").`,
      );
    }
    return new Frame(add3(this._origin, times3(d, outlineReach(this.outline, this._origin, d))), this._x, this._y, this._z, this.outline);
  }

  /**
   * Turned about the line through its origin that lies in its plane, so its
   * z leans `degrees` toward its own `toward`; a wall built up from
   * `top.tilt(25, "+y")` leans 25° toward +y, hinged on that line.
   */
  tilt(degrees: number, toward: FrameAxis): Frame {
    if (!Number.isFinite(degrees) || !isFrameAxis(toward)) {
      throw new Error(`tilt takes an angle in degrees and the side its z leans toward: .tilt(25, "+y"). Got .tilt(${[degrees, toward].map(describeArgument).join(", ")}).`);
    }
    const sym = frameRefs.get(this);
    if (sym) return makeSymbolicFrame({ kind: "transform", base: sym, tilt: { degrees, toward } });
    const d = frameAxis(toward, this)!;
    const c = Math.cos(degrees * DEG);
    const s = Math.sin(degrees * DEG);
    const z = add3(times3(this._z, c), times3(d, s));
    const leaned = sub3(times3(d, c), times3(this._z, s));
    const alongX = toward === "+x" || toward === "-x";
    const sign = toward[0] === "+" ? 1 : -1;
    return alongX
      ? new Frame(this._origin, times3(leaned, sign), this._y, z)
      : new Frame(this._origin, this._x, times3(leaned, sign), z);
  }

  /** Turned about its own z by `degrees`, anticlockwise seen from outside the face. */
  turn(degrees: number): Frame {
    if (!Number.isFinite(degrees)) throw new Error(`turn takes one angle in degrees, anticlockwise about the frame's z: .turn(30). Got .turn(${describeArgument(degrees)}).`);
    const sym = frameRefs.get(this);
    if (sym) return makeSymbolicFrame({ kind: "transform", base: sym, turn: degrees });
    const c = Math.cos(degrees * DEG);
    const s = Math.sin(degrees * DEG);
    return new Frame(this._origin, add3(times3(this._x, c), times3(this._y, s)), sub3(times3(this._y, c), times3(this._x, s)), this._z, this.outline);
  }

  /** Turned over about its x: z reversed, so a shape built up from it goes into the face. */
  flip(): Frame {
    const sym = frameRefs.get(this);
    if (sym) return makeSymbolicFrame({ kind: "transform", base: sym, flip: true });
    return new Frame(this._origin, this._x, times3(this._y, -1), times3(this._z, -1), this.outline);
  }

  /**
   * Slid in its own plane to over the world point `[x, y, z]` or another
   * frame's origin: that point dropped onto the plane along this frame's own z.
   * Useful for projecting coordinates from a drawing or another part's anchor
   * (`floor.over(pcb.anchor("usb"))`) onto a face whose axes run another way.
   */
  over(target: [number, number, number] | Frame): Frame {
    if (isLocalFrame(target)) {
      throw new Error(
        `over takes a world point [x, y, z] or a world frame, not a LocalFrame from toLocal(); convert it with frame.toWorld(local).`,
      );
    }
    const sym = frameRefs.get(this);
    if (target instanceof Frame) {
      if (sym || frameRefs.has(target)) {
        return makeSymbolicFrame({ kind: "transform", base: frameToAst(this), over: frameToAst(target) });
      }
      const point = target._origin;
      const above = dot3(sub3(point, this._origin), this._z);
      return new Frame(sub3(point, times3(this._z, above)), this._x, this._y, this._z, this.outline);
    }
    if (!isPoint(target)) {
      throw new Error(`over takes a world point [x, y, z] or a frame: face.over([12, -30, 5]) or floor.over(pcb.anchor("usb")). Got .over(${describeArgument(target)}).`);
    }
    if (sym) return makeSymbolicFrame({ kind: "transform", base: sym, over: [...target] });
    const above = dot3(sub3(target, this._origin), this._z);
    return new Frame(sub3(target, times3(this._z, above)), this._x, this._y, this._z, this.outline);
  }

  /**
   * Turned to look the way a face pointing `direction` looks, its origin kept:
   * `frame(0, 20, 30).facing("+x")` has z along +X, y up and x to the right
   * seen from +X (world +Y), as `box(…).face("+x")` would. A shape placed in
   * it lies along X: `cylinder(2, 40).in(frame(0, 20, 30).facing("+x"))` is an
   * axle, and a profile extruded in it is drawn on the YZ plane.
   */
  facing(direction: FaceDirection): Frame {
    const word = typeof direction === "string" ? (FACE_WORDS[direction] ?? direction) : undefined;
    const axis = word === undefined ? undefined : axisNamed(word);
    const vector = Array.isArray(direction) && direction.length === 3 && direction.every((n) => typeof n === "number" && Number.isFinite(n)) && direction.some((n) => n !== 0)
      ? unit3(direction as V3)
      : undefined;
    const z = axis ?? vector;
    if (!z) throw new Error(`facing takes a direction: "+x", "-y", "top" or a vector [x, y, z]. Got .facing(${describeArgument(direction)}).`);
    const sym = frameRefs.get(this);
    if (sym) {
      return makeSymbolicFrame({
        kind: "transform",
        base: sym,
        facing: axis !== undefined ? (word as AxisDirection) : vector!,
      });
    }
    return faceFrame(this._origin, z);
  }

  /**
   * Rotated in place (keeping `origin`) so `+z` points toward `target` (a world
   * point `[x, y, z]` or another `Frame`, numeric or kernel-resolved).
   *
   * - Uses `face()`'s canonical tangent orientation by default, or locks roll
   *   with `{ up }` (refused if `up` is parallel to the aim axis or zero).
   * - Refused if `target` coincides with this frame's origin.
   *
   * @example
   *     // a strut aimed from one post's top face to another post's top face
   *     const a = box(10, 10, 10).at(-20, 0, 5);
   *     const b = box(10, 10, 20).at(20, 0, 10);
   *     return union(a, b, cylinder(2, 41).in(a.face("+z").toward(b.face("+z")), "bottom"));
   */
  toward(target: [number, number, number] | Frame, options?: AimOptions): Frame {
    return aimFrame(this, target, options, false);
  }

  /**
   * Rotated in place (keeping `origin`) so `+z` points away from `target` (a
   * world point `[x, y, z]` or another `Frame`, numeric or kernel-resolved).
   *
   * - Uses `face()`'s canonical tangent orientation by default, or locks roll
   *   with `{ up }` (refused if `up` is parallel to the aim axis or zero).
   * - Refused if `target` coincides with this frame's origin.
   *
   * @example
   *     // a mounting boss pointing radially outward away from the origin
   *     const hub = cylinder(15, 10);
   *     const mount = frame(15, 0, 0).awayFrom([0, 0, 0]);
   *     return hub.union(cylinder(4, 12).in(mount, "bottom"));
   */
  awayFrom(target: [number, number, number] | Frame, options?: AimOptions): Frame {
    return aimFrame(this, target, options, true);
  }

  /**
   * A world point in this frame's own coordinates: how far along its x, y
   * and z from its origin. Given a frame, that frame's origin and axes read
   * the same way.
   *
   * - The way back from `frame.toWorld(p)` and `frame.at(x, y, z).origin`.
   * - A frame comes back as a plain `{ local: true, origin, x, y, z }` of local
   *   numbers, to read or print: `.in()` refuses it; `frame.toWorld(local)` is a frame again.
   * - One point or frame per call, never changed.
   *
   * @example
   *     // a standoff square to a 12° deck, from its top up to a sensor at world [10, -5, 33]
   *     const deck = frame(0, 0, 20).tilt(12, "-y");
   *     const [u, v, w] = deck.toLocal([10, -5, 33]);
   *     const plate = box(60, 80, 3).in(deck, "bottom");
   *     return plate.union(cylinder(3, w - 3).in(deck.at(u, v, 3), "bottom"));
   */
  toLocal(point: [number, number, number]): [number, number, number];
  toLocal(frame: Frame): LocalFrame;
  toLocal(target: [number, number, number] | Frame, ...rest: unknown[]): [number, number, number] | LocalFrame {
    if (frameRefs.has(this)) throw symbolicRefusal("frame.toLocal()");
    if (target instanceof Frame && frameRefs.has(target)) throw symbolicRefusal("frame.toLocal(frame)");
    const local = (p: V3): V3 => {
      const d = sub3(p, this._origin);
      return [dot3(d, this._x), dot3(d, this._y), dot3(d, this._z)];
    };
    const turned = (v: V3): V3 => [dot3(v, this._x), dot3(v, this._y), dot3(v, this._z)];
    if (rest.length === 0 && target instanceof Frame) {
      return { local: true, origin: local(target._origin), x: turned(target._x), y: turned(target._y), z: turned(target._z) };
    }
    if (rest.length === 0 && isPoint(target)) return local(target);
    const shape = (target as unknown) instanceof Shape ? ` A shape's own frame is shape.frame(): deck.toLocal(key.frame()).` : "";
    throw new Error(
      `toLocal takes one world point [x, y, z] or one frame: deck.toLocal([10, -5, 33]) or deck.toLocal(key.frame()).${shape}${oneArray(target, rest)}${several(target, rest, "toLocal")} Got .toLocal(${[target, ...rest].map(describeArgument).join(", ")}).`,
    );
  }

  /**
   * A point given in this frame's own coordinates, in world mm: the same as
   * `frame.at(x, y, z).origin`. Given what `toLocal` returned for a frame,
   * that frame again.
   *
   * - `frame.toLocal(frame.toWorld(p))` is `p`.
   *
   * @example
   *     // a post from the bed up to the point 25 mm up a 12° deck's slope
   *     const deck = frame(0, 0, 20).tilt(12, "-y");
   *     const [x, y, z] = deck.toWorld([0, 25, 0]);
   *     return box(10, 10, z).at(x, y, z / 2);
   */
  toWorld(point: [number, number, number]): [number, number, number];
  toWorld(local: LocalFrame): Frame;
  toWorld(target: [number, number, number] | LocalFrame, ...rest: unknown[]): [number, number, number] | Frame {
    if (frameRefs.has(this)) throw symbolicRefusal("frame.toWorld()");
    const world = (p: V3): V3 => add3(this._origin, alongAxes(this, p));
    if (rest.length > 0) {
      throw new Error(
        `toWorld takes one point in this frame's own coordinates, [x, y, z], or what toLocal returned for a frame: deck.toWorld([0, 25, 3]).${oneArray(target, rest)}${several(target, rest, "toWorld")} Got .toWorld(${[target, ...rest].map(describeArgument).join(", ")}).`,
      );
    }
    if (isPoint(target)) return world(target);
    if (target instanceof Frame) {
      throw new Error(`toWorld takes a point in this frame's own coordinates, [x, y, z]: a frame is in world mm already, so place in it with shape.in(frame). Got .toWorld(a frame).`);
    }
    if (isLocalFrame(target)) {
      const { origin, x, y, z } = target as LocalFrame;
      if (!rightHanded(x, y, z)) {
        throw new Error(
          `toWorld turns back what toLocal returned for a frame: x, y and z unit vectors square to each other, with y = z × x. These are not: ${describeArgument(target)}.`,
        );
      }
      return new Frame(world(origin), alongAxes(this, x), alongAxes(this, y), alongAxes(this, z));
    }
    throw new Error(
      `toWorld takes a point in this frame's own coordinates, [x, y, z], or what toLocal returned for a frame: deck.toWorld([0, 25, 3]).${oneArray(target, rest)} Got .toWorld(${[target, ...rest].map(describeArgument).join(", ")}).`,
    );
  }

  /**
   * Slid along its own `axis` until its origin is at one world coordinate:
   * `top.reach("y", { z: 25 })` is the line up a sloped top where it is
   * 25 mm above the bed.
   *
   * - `axis` is `"x"`, `"y"` or `"z"`; the target is one of `{ x }`, `{ y }` or `{ z }`.
   * - Refused when the axis never changes that coordinate; the refusal names the axis that does.
   * - How far it slid is `frame.toLocal(frame.reach(axis, target).origin)`.
   *
   * @example
   *     // a rib across a 12° deck, where its top is 25 mm above the bed
   *     const deck = frame(0, 0, 20).tilt(12, "-y");
   *     const plate = box(80, 60, 3).in(deck, "bottom");
   *     const line = plate.face("+z").reach("y", { z: 25 });
   *     return plate.union(box(80, 2, 4).in(line, "bottom"));
   */
  reach(axis: FrameLine, target: { x: number } | { y: number } | { z: number }, ...rest: unknown[]): Frame {
    const call = `.reach(${[axis, target, ...rest].map(describeArgument).join(", ")})`;
    if (rest.length > 0) {
      throw new Error(`reach takes an axis and one world coordinate, nothing more: deck.reach("y", { z: 40 }). Got ${call}.`);
    }
    const validAxis = axis === "x" || axis === "y" || axis === "z";
    if (!validAxis) {
      const signed = typeof axis === "string" && /^[+-][xyz]$/.test(axis);
      throw new Error(
        signed
          ? `reach slides along the whole line of an axis, so the axis has no sign: .reach("${axis[1]}", { z: 40 }). Got ${call}.`
          : `reach takes one of the frame's own axes, "x", "y" or "z", and the world coordinate to slide to: deck.reach("y", { z: 40 }). Got ${call}.`,
      );
    }
    const given = typeof target === "object" && target !== null && !Array.isArray(target) ? Object.keys(target) : [];
    const isCoordinate = (key: string): key is FrameLine => key === "x" || key === "y" || key === "z";
    const coordinates = given.filter(isCoordinate);
    const stray = given.filter((key) => !isCoordinate(key));
    if (stray.length > 0 || coordinates.length !== 1) {
      const why =
        stray.length > 0
          ? `reach's target is one world coordinate, named x, y or z, not ${stray.map((key) => JSON.stringify(key)).join(" or ")}`
          : coordinates.length === 0
            ? `reach needs the one world coordinate to slide to`
            : `a line meets one world coordinate at a time, not ${coordinates.join(" and ")}: reach for one, then read the others off .origin`;
      throw new Error(`${why}: .reach("y", { z: 40 }) slides along y until the origin is at world z = 40. Got ${call}.`);
    }
    const coordinate = coordinates[0];
    const k = { x: 0, y: 1, z: 2 }[coordinate];
    const value = (target as Record<string, unknown>)[coordinate];
    if (typeof value !== "number" || !Number.isFinite(value)) {
      throw new Error(`reach slides to a world ${coordinate} in mm: .reach(${JSON.stringify(axis)}, { ${coordinate}: 40 }). Got ${call}.`);
    }
    const sym = frameRefs.get(this);
    if (sym) {
      return makeSymbolicFrame({ kind: "transform", base: sym, reach: { axis, coordinate, value } });
    }
    const line = axis === "x" ? this._x : axis === "y" ? this._y : this._z;
    const lines: [FrameLine, V3][] = [["x", this._x], ["y", this._y], ["z", this._z]];
    const best = lines.reduce((a, b) => (Math.abs(b[1][k]) > Math.abs(a[1][k]) ? b : a))[0];
    const instead = `Its ${best} does: .reach("${best}", { ${coordinate}: ${value} }).`;
    if (Math.abs(line[k]) < 1e-9) {
      throw new Error(`the frame's ${axis} never changes world ${coordinate}: it lies square to it, so no slide along it reaches ${coordinate} = ${value}. ${instead}`);
    }
    const distance = (value - this._origin[k]) / line[k];
    if (Math.abs(distance) > REACH_MAX_MM) {
      const squareBy = Math.asin(Math.min(1, Math.abs(line[k]))) / DEG;
      throw new Error(
        `reaching ${coordinate} = ${value} would slide the frame ${Number(Math.abs(distance).toPrecision(3))} mm along its ${axis}, past the ${REACH_MAX_MM / 1000} m reach stops at: ` +
          (best === axis
            ? `the target is that far from the frame's origin. Check the coordinate.`
            : `its ${axis} runs within ${Number(squareBy.toPrecision(2))}° of square to world ${coordinate}. ${instead}`),
      );
    }
    return this.at(axis === "x" ? distance : 0, axis === "y" ? distance : 0, axis === "z" ? distance : 0);
  }
}

/** How far `reach` may slide a frame: past this, the axis runs all but square to the coordinate, and no part is that long. */
const REACH_MAX_MM = 10_000;

/** A vector given along a frame's own axes, in world directions. */
function alongAxes(frame: Frame, v: V3): V3 {
  return add3(add3(times3(frame.x, v[0]), times3(frame.y, v[1])), times3(frame.z, v[2]));
}

/** The hint for a point written as three arguments, the way `at` takes them. */
function oneArray(first: unknown, rest: unknown[]): string {
  return typeof first === "number" && rest.length > 0 ? " A point is one array in brackets, not three numbers." : "";
}

/** The hint for several points passed to one call. */
function several(first: unknown, rest: unknown[], method: string): string {
  return isPoint(first) && rest.length > 0 ? ` For several points, map them: points.map((p) => deck.${method}(p)).` : "";
}

/** Three finite numbers: a point a script wrote, `[x, y, z]`. */
function isPoint(value: unknown): value is V3 {
  return Array.isArray(value) && value.length === 3 && value.every((n) => typeof n === "number" && Number.isFinite(n));
}

/** What `frame.toLocal(other)` returns: an origin and three axes, not a `Frame`. */
function isLocalFrame(value: unknown): boolean {
  if (typeof value !== "object" || value === null || value instanceof Frame) return false;
  const { origin, x, y, z } = value as Record<string, unknown>;
  return [origin, x, y, z].every(isPoint);
}

/** Unit axes, square to each other, y = z × x: a frame's, within rounding. */
function rightHanded(x: V3, y: V3, z: V3): boolean {
  const unit = (v: V3) => Math.abs(dot3(v, v) - 1) < 1e-9;
  const square = (a: V3, b: V3) => Math.abs(dot3(a, b)) < 1e-9;
  const yAgain = cross3(z, x);
  return unit(x) && unit(y) && unit(z) && square(x, y) && square(y, z) && square(z, x) && dot3(yAgain, y) > 0;
}

/**
 * A frame at a point, its axes along X, Y and Z: the start of a frame of the
 * script's own, tilted and turned, to place shapes in with `shape.in(frame)`.
 *
 * - A world point in it is `deck.toLocal([x, y, z])`, and where it meets a
 *   world height is `deck.reach("y", { z: 40 })`: no trigonometry by hand.
 *
 * @example
 *     // a deck tilted 12° toward the front, 20 mm up, and a key lying on it
 *     const deck = frame(0, 0, 20).tilt(12, "-y");
 *     return box(22, 28, 3).in(deck, "bottom");
 */
export function frame(x = 0, y = 0, z = 0): Frame {
  if (![x, y, z].every((n) => typeof n === "number" && Number.isFinite(n))) {
    throw new Error(`frame takes a point in mm: frame(0, 0, 20). Got frame(${[x, y, z].map(describeArgument).join(", ")}).`);
  }
  return new Frame([x, y, z], [1, 0, 0], [0, 1, 0], [0, 0, 1]);
}

const outlineOf = (points: V3[], arcs: Arc[] = []): Outline => ({ points, arcs });

const circleAt = (z: number, r: number): Arc => ({ centre: [0, 0, z], u: [r, 0, 0], v: [0, r, 0], from: 0, sweep: 2 * Math.PI });

function boxFaces(x: number, y: number, z: number): LocalFace[] {
  const half = [Math.abs(x) / 2, Math.abs(y) / 2, Math.abs(z) / 2];
  const faces: LocalFace[] = [];
  for (const axis of [2, 1, 0]) {
    for (const sign of [1, -1]) {
      const [a, b] = [0, 1, 2].filter((k) => k !== axis);
      const corner = (i: number, j: number): V3 => {
        const p: V3 = [0, 0, 0];
        p[axis] = sign * half[axis];
        p[a] = i * half[a];
        p[b] = j * half[b];
        return p;
      };
      const normal: V3 = [0, 0, 0];
      normal[axis] = sign;
      faces.push({ origin: corner(0, 0), normal, outline: outlineOf([corner(-1, -1), corner(1, -1), corner(1, 1), corner(-1, 1)]) });
    }
  }
  return faces;
}

/** The ends of a cylinder or cone: radius `r1` at z = -h/2, `r2` at +h/2; a point has no face. */
function capFaces(r1: number, r2: number, h: number): LocalFace[] {
  const faces: LocalFace[] = [];
  if (r2 > 0) faces.push({ origin: [0, 0, h / 2], normal: [0, 0, 1], outline: outlineOf([], [circleAt(h / 2, r2)]) });
  if (r1 > 0) faces.push({ origin: [0, 0, -h / 2], normal: [0, 0, -1], outline: outlineOf([], [circleAt(-h / 2, r1)]) });
  return faces;
}

/** The rims of a cylinder or cone, and its point where a radius is zero: its convex hull. */
function capHull(r1: number, r2: number, h: number): HullPart[] {
  const rim = (r: number, z: number): HullPart => (r > 0 ? { arc: circleAt(z, r) } : { points: [[0, 0, z]] });
  return [rim(r1, -h / 2), rim(r2, h / 2)];
}

/**
 * An extrude's flat faces: its two ends, each with its outline's 0, 0 as
 * origin, and the wall along each straight edge between two corners, with the
 * middle of that edge (trimmed by its rounds) halfway up as origin. Only
 * corners and rounds give an end an outline to slide `edge` on; a drafted
 * extrude has its ends and no walls.
 */
function extrudeFaces(profile: SectionEntry[], height: number, draft: number): LocalFace[] {
  const h = height / 2;
  const n = profile.length;
  const cornerAt = (e: SectionEntry): [number, number] | undefined =>
    isPair(e) ? e : isObject(e) && isPair((e as { at?: unknown }).at) && typeof (e as { round?: unknown }).round === "number" ? (e as { at: [number, number] }).at : undefined;
  const corners = profile.map(cornerAt);
  const plain = corners.every((c) => c !== undefined);
  const round = (i: number) => (isPair(profile[i]) ? 0 : ((profile[i] as { round?: number }).round ?? 0));
  const sharp = corners.filter((c): c is [number, number] => c !== undefined);
  let area = 0;
  for (let i = 0; i < sharp.length; i++) {
    const [ax, ay] = sharp[i];
    const [bx, by] = sharp[(i + 1) % sharp.length];
    area += ax * by - bx * ay;
  }
  const outward = area >= 0 ? 1 : -1;
  // Where a round at corner i meets its incoming and outgoing edges, and its arc.
  const trim = (i: number) => {
    const v = corners[i]!;
    const r = round(i);
    const p = corners[(i - 1 + n) % n];
    const q = corners[(i + 1) % n];
    if (!(r > 0) || !p || !q) return { start: v, end: v, arc: undefined };
    const d1 = unit3([v[0] - p[0], v[1] - p[1], 0]);
    const d2 = unit3([q[0] - v[0], q[1] - v[1], 0]);
    const turned = Math.acos(Math.min(1, Math.max(-1, dot3(d1, d2))));
    const t = r * Math.tan(turned / 2);
    const start: [number, number] = [v[0] - t * d1[0], v[1] - t * d1[1]];
    const end: [number, number] = [v[0] + t * d2[0], v[1] + t * d2[1]];
    const left = d1[0] * d2[1] - d1[1] * d2[0] > 0;
    const side = left ? 1 : -1;
    const centre: [number, number] = [start[0] - side * r * d1[1], start[1] + side * r * d1[0]];
    const from = Math.atan2(start[1] - centre[1], start[0] - centre[0]);
    return { start, end, arc: { centre, r, from, sweep: side * turned } };
  };
  const trims = corners.map((c, i) => (c ? trim(i) : undefined));
  const faces: LocalFace[] = [];
  const capOutline = (z: number): Outline | undefined =>
    plain
      ? outlineOf(
          trims.flatMap((t) => (t!.arc ? [[t!.start[0], t!.start[1], z] as V3, [t!.end[0], t!.end[1], z] as V3] : [[t!.start[0], t!.start[1], z] as V3])),
          trims.flatMap((t) => (t!.arc ? [{ centre: [t!.arc.centre[0], t!.arc.centre[1], z] as V3, u: [t!.arc.r, 0, 0] as V3, v: [0, t!.arc.r, 0] as V3, from: t!.arc.from, sweep: t!.arc.sweep }] : [])),
        )
      : undefined;
  faces.push({ origin: [0, 0, h], normal: [0, 0, 1], outline: draft === 0 ? capOutline(h) : undefined });
  faces.push({ origin: [0, 0, -h], normal: [0, 0, -1], outline: capOutline(-h) });
  if (draft !== 0) return faces;
  for (let i = 0; i < n; i++) {
    const a = trims[i];
    const b = trims[(i + 1) % n];
    if (!a || !b) continue;
    const [x0, y0] = a.end;
    const [x1, y1] = b.start;
    const length = Math.hypot(x1 - x0, y1 - y0);
    if (!(length > 1e-9)) continue;
    const normal: V3 = [(outward * (y1 - y0)) / length, (-outward * (x1 - x0)) / length, 0];
    faces.push({
      origin: [(x0 + x1) / 2, (y0 + y1) / 2, 0],
      normal,
      outline: outlineOf([
        [x0, y0, -h],
        [x1, y1, -h],
        [x1, y1, h],
        [x0, y0, h],
      ]),
    });
  }
  return faces;
}

export { ANCHOR_NAME, type Arc, CARRYING_OPS, DROPPING_OPS, FACE_WORDS, type HullPart, type LocalAnchor, type LocalFace, type M3, MOVES_SURFACES, type Site, WORLD_SITE, add3, anchorSides, anchorsInWorld, anchorsOwnTo, axisNamed, boxFaces, byNearness, capFaces, capHull, column, dot3, extrudeFaces, faceFrame, hullReach, inverse3, isLocalFrame, isPoint, makeSymbolicFrame, mergedAnchors, moveHull, moveSite, mulMV, outlineOf, reflectionMatrix, rotationMatrix, sub3, symbolicRefOf, times3 };
